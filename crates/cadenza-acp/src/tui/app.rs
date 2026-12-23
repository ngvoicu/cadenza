//! What the person does, and what they have before them.

use std::time::{Duration, Instant};

use cadenza_core::agent::{self, SessionId};
use cadenza_core::engine::{Engine, News};
use cadenza_core::key::Key;
use cadenza_core::text;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::Style;
use ratatui_textarea::TextArea;

use super::conversation::Conversation;
use super::footer::Footer;
use super::{keys, menus};
use crate::clipboard::Clipboard;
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
    pub(super) clipboard: Box<dyn Clipboard>,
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
    pub fn new(engine: Engine, footer: Footer, clipboard: impl Clipboard + 'static, typed: &str) -> Self {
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
            clipboard: Box::new(clipboard),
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
        if !self.on_prompt && (self.menu_key(key) || self.search_key(key)) {
            return;
        }
        match key.code {
            KeyCode::Char('c') if control => self.interrupt(),
            KeyCode::Char('d') if control && self.draft.is_empty() => self.leaving = true,
            KeyCode::Tab => self.on_prompt = !self.on_prompt,
            KeyCode::Char('o') if control => self.conversation.expand(),
            KeyCode::Char('f') if control => self.begin_search(),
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

    fn begin_search(&mut self) {
        (self.menu, self.on_prompt) = (None, false);
        self.conversation.begin_search();
    }

    /// Whether the key was one for the search that is under way. It takes all that would be written
    /// in the draft, which is out of sight.
    fn search_key(&mut self, key: KeyEvent) -> bool {
        let Some(search) = &mut self.conversation.search else { return false };
        let is_for_all = matches!(key.code, KeyCode::PageUp | KeyCode::PageDown | KeyCode::Tab)
            || key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('o');
        if is_for_all {
            return false;
        }
        match keys::meaning(key) {
            Some(Key::Up | Key::Confirm) => search.go(true),
            Some(Key::Down) => search.go(false),
            Some(Key::Erase) => {
                let mut query = search.query().to_owned();
                query.pop();
                search.set_query(query);
            }
            Some(Key::Typed(typed)) => search.set_query(format!("{}{typed}", search.query())),
            Some(Key::Leave) => self.conversation.search = None,
            Some(Key::Left | Key::Right) | None => {}
        }
        true
    }

    pub fn paste(&mut self, pasted: &str) {
        self.engine.seen();
        if self.on_prompt && self.engine.paste(pasted) {
            return;
        }
        if let Some(menus::Open { title: Some(_), menu }) = &mut self.menu {
            menu.search(format!("{}{}", menu.query(), text::line(pasted)));
        } else if let Some(search) = &mut self.conversation.search {
            search.set_query(format!("{}{}", search.query(), text::line(pasted)));
        } else {
            self.draft.insert_str(text::block(&pasted.replace("\r\n", "\n").replace('\r', "\n")));
            self.look_up_commands();
        }
    }

    pub fn agent(&mut self, event: agent::Event) {
        let was_asked = self.engine.is_asking();
        let news = self.engine.hear(event);
        if !was_asked {
            // A prompt takes the keys only from a person who is at nothing else.
            self.on_prompt = self.draft.is_empty() && self.menu.is_none() && self.conversation.search.is_none();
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use cadenza_core::agent::{AgentHandle, Can, Command, Event, Speaker, Update};

    use super::*;

    struct Agent;

    impl AgentHandle for Agent {
        fn send(&self, _: Command) {}
    }

    /// One that takes text until it is told not to.
    #[derive(Clone, Default)]
    struct Copied(Rc<RefCell<Vec<String>>>, bool);

    impl Clipboard for Copied {
        fn write(&mut self, text: &str) -> Result<(), String> {
            if self.1 {
                return Err("no clipboard\nhere".to_owned());
            }
            self.0.borrow_mut().push(text.to_owned());
            Ok(())
        }
    }

    /// With a session open in which the agent said `said`.
    fn app(clipboard: Copied, said: &[&str]) -> App {
        let engine = Engine::new("fake".to_owned(), Vec::new(), None, Agent);
        let mut app = App::new(engine, Footer::new("/no-such".into()), clipboard, "");
        app.agent(Event::Connected { sign_ins: Vec::new(), can: Can::default() });
        app.agent(Event::Opened("s".into(), Vec::new()));
        for (at, text) in said.iter().enumerate() {
            let message = Some(at.to_string().as_str().into());
            app.agent(Event::Update(
                "s".into(),
                Update::Said { by: Speaker::Agent, message, text: (*text).to_owned() },
            ));
        }
        app
    }

    fn write(app: &mut App, keys: &str) {
        for key in keys.chars() {
            let code = match key {
                '\r' => KeyCode::Enter,
                '↓' => KeyCode::Down,
                key => KeyCode::Char(key),
            };
            app.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }

    #[test]
    fn an_answer_and_its_code_are_copied_as_they_were_written() {
        let copied = Copied::default();
        let code = format!("all:\n\tcc -o a a.c  \n\n\t# {}\n", "long ".repeat(60));
        let answer = format!("Use \x1b[31m**this**:\n\n- so\n\n  ```make\n  all:\n  ```\n\n```make\n{code}```");
        let mut app = app(copied.clone(), &["Before", &answer]);
        write(&mut app, "/copy\r\r");
        assert_eq!(app.engine.notice(), Some("Copied."));
        write(&mut app, "/copy make\r↓\r");
        write(&mut app, "/copy before\r\r");
        let expected = [answer.replace('\x1b', ""), code.trim_end_matches('\n').to_owned(), "Before".to_owned()];
        assert_eq!(*copied.0.borrow(), expected);
    }

    #[test]
    fn why_nothing_was_copied_is_said() {
        let mut app = app(Copied(Rc::default(), true), &[]);
        write(&mut app, "/copy\r");
        assert_eq!(app.engine.notice(), Some("There is no answer to copy yet."));
        app.agent(Event::Update(
            "s".into(),
            Update::Said { by: Speaker::Agent, message: None, text: "Yes".to_owned() },
        ));
        write(&mut app, "/copy\r\r");
        assert_eq!(app.engine.notice(), Some("Not copied: no clipboard here"));
    }
}
