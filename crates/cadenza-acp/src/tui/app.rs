//! What the person does, and what they have before them.

use std::time::{Duration, Instant};

use cadenza_core::agent::{self, SessionId};
use cadenza_core::engine::{By, Engine, News, Refusal};
use cadenza_core::key::Key;
use cadenza_core::text;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::Style;

use super::conversation::Conversation;
use super::draft::{Draft, Written};
use super::footer::Footer;
use super::{keys, menus};
use crate::attached::Attached;
use crate::clipboard::{Clipboard, Copied};
use crate::files::{File, Files};
use crate::platform;

pub struct App {
    pub engine: Engine,
    pub conversation: Conversation,
    pub draft: Draft,
    pub footer: Footer,
    started: Instant,
    /// The keys go to the prompt that is shown, and not to the draft.
    on_prompt: bool,
    pub menu: Option<menus::Open>,
    pub(super) files: Files,
    pub(super) clipboard: Box<dyn Clipboard>,
    /// What was asked, the last at the end.
    asked: Vec<Written>,
    /// Which of these is in the draft.
    recalled: Option<usize>,
    pub leaving: bool,
}

const SCROLL: usize = 10;
/// How long the spinner stands still.
pub const SPIN: Duration = Duration::from_millis(100);

impl App {
    pub fn new(engine: Engine, footer: Footer, files: Files, clipboard: impl Clipboard + 'static, typed: &str) -> Self {
        let mut app = Self {
            engine,
            conversation: Conversation::new(platform::are_links_followed()),
            draft: Draft::new(typed),
            footer,
            started: Instant::now(),
            on_prompt: false,
            menu: None,
            files,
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
                    self.engine.cancel(By::Person);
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
            KeyCode::Char('j') if control => self.draft.area.insert_newline(),
            KeyCode::Enter if !key.modifiers.is_empty() => self.draft.area.insert_newline(),
            KeyCode::Enter => self.submit(),
            // Past the ends of the draft they go through the conversation. A wheel sends them too,
            // where the program does not ask for the mouse: that would take links from it.
            KeyCode::Up if self.draft.area.cursor().0 == 0 => self.conversation.scroll_up(1),
            KeyCode::Down if self.draft.area.cursor().0 + 1 == self.draft.area.lines().len() => {
                self.conversation.scroll_down(1)
            }
            KeyCode::Char('v') if control => self.attach_copied(),
            _ => {
                let was_naming = self.draft.named().is_some();
                self.draft.key(key);
                if !was_naming && self.draft.named().is_some() {
                    self.files.look();
                }
                self.look_up();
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
            self.draft.paste(pasted);
            self.look_up();
        }
    }

    /// Takes in the files there are.
    pub fn files(&mut self, files: Vec<File>) {
        self.files.found(files);
        // A menu the person is in stays as it is.
        if self.menu.is_none() && self.conversation.search.is_none() {
            self.look_up();
        }
    }

    /// Lets the image or the files that are in the clipboard go along.
    fn attach_copied(&mut self) {
        self.draft.leave_name();
        match self.clipboard.read() {
            Ok(Copied::Files(paths)) => {
                for path in paths {
                    self.draft.attach(Attached::file(self.files.at(path)));
                }
            }
            Ok(Copied::Image(png)) => self.draft.attach(Attached::image(self.draft.next_image(), png)),
            Err(why) => self.engine.notify(format!("Not attached: {}", text::line(&why))),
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
                    self.look_up();
                }
            }
            Some(News::TurnEnded) => self.footer.look_up_branch(),
            Some(News::NotTaken) if self.draft.is_empty() => {
                self.draft.put(self.asked.last().cloned().unwrap_or_default());
            }
            Some(News::NotTaken) | None => {}
        }
        self.settle();
    }

    /// Gives the keys back to the draft once nothing asks for them, and shows who has them.
    pub fn settle(&mut self) {
        self.on_prompt &= self.engine.is_asking();
        self.draft.area.set_cursor_style(if self.on_prompt { Style::new() } else { Style::new().reversed() });
    }

    /// Leaves the session, and goes on with another or with a new one.
    pub(super) fn open(&mut self, session: Option<SessionId>) {
        let opened = self.engine.open(session);
        if self.took(opened) {
            self.conversation.scroll_to_end();
        }
    }

    /// Whether the engine took what the person wanted of it, who is told why when it did not.
    pub(super) fn took<T>(&mut self, outcome: Result<T, Refusal>) -> bool {
        outcome.map_err(|refusal| self.engine.notify(refusal.said)).is_ok()
    }

    pub(super) fn submit(&mut self) {
        let written = self.draft.written();
        if written.text.trim().is_empty() {
            return;
        }
        let Some(text) = self.run_own(written.text.trim()) else { return };
        // All of it is there, or nothing is sent.
        let can = self.engine.can();
        let attached = match written.attached.iter().map(|attached| attached.read(can)).collect() {
            Ok(attached) => attached,
            Err::<_, String>(why) => return self.engine.notify(format!("Not sent: {}", text::line(&why))),
        };
        let said = self.engine.say(By::Person, &text, attached);
        if self.took(said) {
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
            self.asked.push(self.draft.written());
        }
        let at = match self.recalled {
            Some(at) if is_earlier => at.saturating_sub(1),
            Some(at) => at + 1,
            None if is_earlier => self.asked.len().saturating_sub(1),
            None => return,
        };
        self.draft.put(self.asked.get(at).cloned().unwrap_or_default());
        self.recalled = self.asked.get(at).map(|_| at);
    }

    fn interrupt(&mut self) {
        if self.engine.session().is_working() {
            self.engine.cancel(By::Person);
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

    use cadenza_core::agent::{AgentHandle, Build, Can, Command, Event, Speaker, Update};

    use super::*;

    struct Agent;

    impl AgentHandle for Agent {
        fn send(&self, _: Command) {}
    }

    /// One that takes text until it is told not to.
    #[derive(Clone, Default)]
    struct Copying(Rc<RefCell<Vec<String>>>, bool);

    impl Clipboard for Copying {
        fn write(&mut self, text: &str) -> Result<(), String> {
            if self.1 {
                return Err("no clipboard\nhere".to_owned());
            }
            self.0.borrow_mut().push(text.to_owned());
            Ok(())
        }

        fn read(&mut self) -> Result<Copied, String> {
            Ok(Copied::Image(vec![1]))
        }
    }

    /// With a session open in which the agent said `said`.
    fn app(clipboard: Copying, said: &[&str]) -> App {
        let engine = Engine::new("fake".to_owned(), Vec::new(), None, Agent);
        let mut app =
            App::new(engine, Footer::new("/no-such".into()), Files::new("/no-such".into(), drop), clipboard, "");
        app.agent(Event::Connected {
            sign_ins: Vec::new(),
            can: Can::default(),
            build: Build::default(),
            extensions: Vec::new(),
        });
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
        let copied = Copying::default();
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
        let mut app = app(Copying(Rc::default(), true), &[]);
        write(&mut app, "/copy\r");
        assert_eq!(app.engine.notice(), Some("There is no answer to copy yet."));
        app.agent(Event::Update(
            "s".into(),
            Update::Said { by: Speaker::Agent, message: None, text: "Yes".to_owned() },
        ));
        write(&mut app, "/copy\r\r");
        assert_eq!(app.engine.notice(), Some("Not copied: no clipboard here"));
    }

    #[test]
    fn a_copied_image_goes_along_and_one_that_cannot_leaves_the_draft() {
        let mut app = app(Copying::default(), &[]);
        write(&mut app, "see ");
        app.key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL));
        write(&mut app, "\r");
        assert_eq!(app.engine.notice(), Some("Not sent: fake takes no images. Erase [image 1] to send the rest."));
        assert_eq!((&*app.draft.written().text, app.draft.attached().len()), ("see [image 1] ", 1));
    }

    #[test]
    fn a_file_goes_along_when_it_is_chosen_and_not_when_it_is_pasted() {
        let mut app = app(Copying::default(), &[]);
        app.files(vec![app.files.at("/no-such/a.txt".into())]);
        app.paste("see @a");
        assert!(app.menu.is_none());
        write(&mut app, " and @a");
        assert!(app.menu.is_some());
        write(&mut app, "\r");
        assert_eq!(app.draft.written().text, "see @a and @a.txt ");
        write(&mut app, "\r");
        assert_eq!(app.engine.notice(), Some("Not sent: @a.txt is not there any more"));
    }
}
