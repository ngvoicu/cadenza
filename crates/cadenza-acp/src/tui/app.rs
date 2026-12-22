//! What the person does, and what they have before them.

use std::time::{Duration, Instant};

use cadenza_core::agent::{self, SessionId};
use cadenza_core::engine::{Engine, News};
use cadenza_core::text;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::Style;
use ratatui_textarea::TextArea;

use super::conversation::Conversation;
use super::footer::Footer;
use super::{keys, menus};
use crate::platform;

pub struct App {
    pub engine: Engine,
    pub conversation: Conversation,
    pub draft: TextArea<'static>,
    pub footer: Footer,
    started: Instant,
    /// The keys go to the prompt that is shown, and not to the draft.
    on_prompt: bool,
    pub menu: Option<menus::Open>,
    /// What was asked, the last at the end.
    asked: Vec<String>,
    /// Which of these is in the draft.
    recalled: Option<usize>,
    pub leaving: bool,
}

const SCROLL: usize = 10;
/// How long the spinner stands still.
pub const SPIN: Duration = Duration::from_millis(100);

impl App {
    pub fn new(engine: Engine, footer: Footer, typed: &str) -> Self {
        let mut draft = TextArea::default();
        draft.insert_str(typed);
        draft.set_cursor_line_style(Style::new());
        let mut app = Self {
            engine,
            conversation: Conversation::new(platform::are_links_followed()),
            draft,
            footer,
            started: Instant::now(),
            on_prompt: false,
            menu: None,
            asked: Vec::new(),
            recalled: None,
            leaving: false,
        };
        app.settle();
        app
    }

    pub fn spinner(&self) -> char {
        const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let frames = self.started.elapsed().as_millis() / SPIN.as_millis();
        FRAMES[usize::try_from(frames).unwrap_or_default() % FRAMES.len()]
    }

    pub fn is_on_prompt(&self) -> bool {
        self.on_prompt
    }

    pub fn key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Release {
            self.engine.acted();
            self.press(key);
            self.settle();
        }
    }

    fn press(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if !self.on_prompt && self.menu_key(key) {
            return;
        }
        match key.code {
            KeyCode::Char('c') if control => self.interrupt(),
            KeyCode::Char('d') if control && self.draft.is_empty() => self.leaving = true,
            KeyCode::Tab => self.on_prompt = !self.on_prompt,
            KeyCode::Char('o') if control => self.conversation.expand(),
            KeyCode::PageUp => self.conversation.scroll_up(SCROLL),
            KeyCode::PageDown => self.conversation.scroll_down(SCROLL),
            KeyCode::Esc => {
                if !(self.on_prompt && self.engine.leave_question()) {
                    self.engine.cancel();
                }
            }
            _ if self.on_prompt => {
                if let Some(key) = keys::meaning(key) {
                    self.engine.answer(key);
                }
            }
            KeyCode::BackTab => self.next_effort(),
            KeyCode::Char('t') if control => self.next_mode(),
            KeyCode::Char('l') if control => self.choose_model(),
            KeyCode::Char('p') if control => self.recall(true),
            KeyCode::Char('n') if control => self.recall(false),
            KeyCode::Char('j') if control => self.draft.insert_newline(),
            KeyCode::Enter if !key.modifiers.is_empty() => self.draft.insert_newline(),
            KeyCode::Enter => self.submit(),
            // Past the ends of the draft they go through the conversation. A wheel sends them too,
            // where the program does not ask for the mouse: that would take links from it.
            KeyCode::Up if self.draft.cursor().0 == 0 => self.conversation.scroll_up(1),
            KeyCode::Down if self.draft.cursor().0 + 1 == self.draft.lines().len() => self.conversation.scroll_down(1),
            _ => {
                self.draft.input(key);
                self.look_up_commands();
            }
        }
    }

    pub fn paste(&mut self, pasted: &str) {
        self.engine.seen();
        if self.on_prompt && self.engine.paste(pasted) {
            return;
        }
        if let Some(menus::Open { title: Some(_), menu }) = &mut self.menu {
            menu.search(format!("{}{}", menu.query(), text::line(pasted)));
        } else {
            self.draft.insert_str(text::block(&pasted.replace("\r\n", "\n").replace('\r', "\n")));
            self.look_up_commands();
        }
    }

    pub fn agent(&mut self, event: agent::Event) {
        let was_asked = self.engine.is_asking();
        let news = self.engine.hear(event);
        if !was_asked {
            // A prompt takes the keys only from a person who is not writing.
            self.on_prompt = self.draft.is_empty() && self.menu.is_none();
        }
        match news {
            Some(News::Sessions(sessions)) => self.choose_session(sessions),
            Some(News::Commands) => {
                if self.menu.as_ref().is_some_and(|open| open.title.is_none()) {
                    self.look_up_commands();
                }
            }
            Some(News::TurnEnded) => self.footer.look_up_branch(),
            Some(News::NotTaken) if self.draft.is_empty() => {
                self.draft.insert_str(self.asked.last().map(String::as_str).unwrap_or_default());
            }
            Some(News::NotTaken) | None => {}
        }
        self.settle();
    }

    /// Gives the keys back to the draft once nothing asks for them, and shows who has them.
    fn settle(&mut self) {
        self.on_prompt &= self.engine.is_asking();
        self.draft.set_cursor_style(if self.on_prompt { Style::new() } else { Style::new().reversed() });
    }

    /// Leaves the session, and goes on with another or with a new one.
    pub(super) fn open(&mut self, session: Option<SessionId>) {
        if self.engine.open(session) {
            self.conversation.scroll_to_end();
        }
    }

    pub(super) fn submit(&mut self) {
        let written = self.draft.lines().join("\n");
        if written.trim().is_empty() {
            return;
        }
        let Some(text) = self.run_own(written.trim()) else { return };
        if self.engine.say(&text) {
            self.draft.clear();
            self.asked.push(written);
            self.recalled = None;
            self.conversation.scroll_to_end();
        }
    }

    /// Puts what was asked before in the draft, one earlier than what is there or one later. What
    /// was written and not sent is kept among them.
    fn recall(&mut self, is_earlier: bool) {
        if self.recalled.is_none() && !self.draft.is_empty() {
            self.recalled = Some(self.asked.len());
            self.asked.push(self.draft.lines().join("\n"));
        }
        let at = match self.recalled {
            Some(at) if is_earlier => at.saturating_sub(1),
            Some(at) => at + 1,
            None if is_earlier => self.asked.len().saturating_sub(1),
            None => return,
        };
        self.draft.clear();
        self.recalled = self.asked.get(at).map(|asked| {
            self.draft.insert_str(asked);
            at
        });
    }

    fn interrupt(&mut self) {
        if self.engine.session().is_working() {
            self.engine.cancel();
        } else if self.draft.is_empty() {
            self.leaving = true;
        } else {
            self.draft.clear();
            (self.menu, self.recalled) = (None, None);
        }
    }
}
