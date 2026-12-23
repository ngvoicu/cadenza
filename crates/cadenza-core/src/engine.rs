//! What goes on between the person and the agent, and how it stands.

use std::collections::{HashMap, VecDeque};

use cadenza_osc7501::{Kind, Records};

use crate::agent::{
    AgentCommand, AgentHandle, Answer, Ask, Asked, Attachment, Can, Command, Doing, Earlier, Ending, Event, Permission,
    PermissionId, SessionId, SignIn, SignInCommand, Update, Usage,
};
use crate::config::{McpServer, ServerAt};
use crate::form::{Content, Form, Outcome, Row};
use crate::key::Key;
use crate::session::{Session, Wait};
use crate::settings::{Setting, SettingId, Value};
use crate::text;
use crate::transcript::Transcript;

pub struct Engine {
    /// What the agent is called here.
    name: String,
    is_connected: bool,
    can: Can,
    /// What the agent is given besides its own tools.
    servers: Vec<McpServer>,
    session: Session,
    /// The sessions the person has left, and all that was beneath them, each with the one they
    /// talked to there. The agent may go on in them, which has no part in what is open now.
    left: HashMap<SessionId, SessionId>,
    settings: Vec<Setting>,
    commands: Vec<AgentCommand>,
    transcript: Transcript,
    usage: Option<Usage>,
    /// What waits for the person, the one shown first.
    prompts: VecDeque<Prompt>,
    sign_ins: Vec<SignIn>,
    /// What the person chose to sign in with, until it is run.
    sign_in: Option<SignInCommand>,
    notice: Option<String>,
    /// Why the agent is gone or opened no session, when it failed.
    failure: Option<String>,
    agent: Box<dyn AgentHandle>,
}

/// What an event asks for besides being shown.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// The person has these to choose from.
    Sessions(Vec<Earlier>),
    /// The agent has other commands.
    Commands,
    TurnEnded,
    /// What the person asked for last was not taken in: they have to sign in first.
    NotTaken,
}

struct Prompt {
    wait: Wait,
    panel: Panel,
}

enum Panel {
    Permission {
        /// Where the tool call it is about is in the transcript.
        call: Option<usize>,
        options: Vec<Permission>,
        chosen: Option<usize>,
        answer: Answer<PermissionId>,
    },
    Question {
        message: String,
        form: Form,
        answer: Answer<Option<Content>>,
    },
    SignIn {
        why: String,
        chosen: Option<usize>,
        under_way: bool,
    },
}

/// The prompt as it is shown.
#[derive(Debug)]
pub struct Shown<'a> {
    pub heading: String,
    /// What the agent says about it.
    pub said: &'a str,
    /// Where the tool call it is about is in the transcript.
    pub call: Option<usize>,
    pub rows: Vec<Row>,
    pub problem: Option<&'a str>,
}

impl Engine {
    /// `session` is the one to go on with; with none a new one is started.
    pub fn new(
        name: String,
        servers: Vec<McpServer>,
        session: Option<SessionId>,
        agent: impl AgentHandle + 'static,
    ) -> Self {
        let mut engine = Self {
            name,
            is_connected: false,
            can: Can::default(),
            servers,
            session: Session::new(session),
            left: HashMap::new(),
            settings: Vec::new(),
            commands: Vec::new(),
            transcript: Transcript::default(),
            usage: None,
            prompts: VecDeque::new(),
            sign_ins: Vec::new(),
            sign_in: None,
            notice: None,
            failure: None,
            agent: Box::new(agent),
        };
        engine.begin();
        engine
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn can(&self) -> Can {
        self.can
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn settings(&self) -> &[Setting] {
        &self.settings
    }

    /// The agent's own commands.
    pub fn commands(&self) -> &[AgentCommand] {
        &self.commands
    }

    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    pub fn usage(&self) -> Option<&Usage> {
        self.usage.as_ref()
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// What the person is to know for now.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn notify(&mut self, notice: impl Into<String>) {
        self.notice = Some(notice.into());
    }

    pub fn records(&self) -> Records {
        self.session.records(&self.prompts.iter().map(|prompt| &prompt.wait).collect::<Vec<_>>())
    }

    /// Something waits for the person.
    pub fn is_asking(&self) -> bool {
        !self.prompts.is_empty()
    }

    /// What waits for the person first, if anything does.
    pub fn prompt(&self) -> Option<Shown<'_>> {
        let prompt = self.prompts.front()?;
        let of = prompt.wait.session.as_ref().and_then(|session| self.session.title_of(session));
        let who = of.map_or_else(|| self.name.clone(), |of| format!("{} › {of}", self.name));
        let more = match self.prompts.len() - 1 {
            0 => String::new(),
            more => format!(" (+{more} more)"),
        };
        let row = |text: &str, at: usize, chosen: Option<usize>| Row {
            text: text::line(text),
            is_current: Some(at) == chosen,
        };
        let (asks, said, call, rows, problem) = match &prompt.panel {
            Panel::Permission { call, options, chosen, .. } => {
                let rows = options.iter().enumerate().map(|(at, option)| row(&option.name, at, *chosen));
                ("asks for permission", "", *call, rows.collect(), None)
            }
            Panel::Question { message, form, .. } => ("asks", &**message, None, form.rows(), form.problem()),
            Panel::SignIn { why, chosen, .. } => {
                let methods = self.sign_ins.iter().map(|method| &*method.name);
                let rows = methods.chain(["I have signed in: try again"]).enumerate();
                let rows = rows.map(|(at, name)| row(name, at, *chosen)).collect();
                ("needs you to sign in", &**why, None, rows, None)
            }
        };
        Some(Shown { heading: format!("{who} {asks}{more}"), said, call, rows, problem })
    }

    /// The person is here, and has seen what there was to see.
    pub fn seen(&mut self) {
        self.session.seen();
    }

    /// The person did something: what they were told is no longer news.
    pub fn acted(&mut self) {
        self.seen();
        self.notice = None;
    }

    pub fn hear(&mut self, event: Event) -> Option<News> {
        match event {
            Event::Connected { sign_ins, can } => {
                (self.is_connected, self.sign_ins, self.can) = (true, sign_ins, can);
                self.leave_out_servers();
                match self.cannot_open(self.session.id()) {
                    Some(why) => self.not_opened(why),
                    None => self.send(Command::Open(self.session.id().cloned(), self.servers.clone())),
                }
            }
            Event::Opened(session, settings) => {
                self.signed_in();
                self.come_back_to(&session);
                self.session.opened(session);
                self.settings = settings;
                self.failure = None;
            }
            Event::NotOpened(why) => self.not_opened(why),
            Event::Configured(session, settings) => {
                if self.session.id() == Some(&session) {
                    self.settings = settings;
                    self.notice = None;
                }
            }
            Event::Sessions(mut sessions) => {
                // Some agents list the one that is open too, and there is nothing to go back to in it.
                sessions.retain(|session| !self.session.is_open() || self.session.id() != Some(&session.id));
                self.notice = None;
                return Some(News::Sessions(sessions));
            }
            Event::Refused(why) => self.notice = Some(text::line(&why)),
            Event::SignInNeeded(why) => {
                let was_asked = self.session.is_working();
                self.notice = None;
                if was_asked {
                    self.session.turn_ended(Ending::Cancelled);
                }
                self.need_sign_in(&why);
                return was_asked.then_some(News::NotTaken);
            }
            Event::SignedIn => {
                self.signed_in();
                if !self.session.is_open() {
                    self.send(Command::Open(self.session.id().cloned(), self.servers.clone()));
                }
            }
            Event::Update(session, update) => return self.update(&session, update),
            Event::Ask(ask) => self.ask(ask),
            Event::Withdrawn(id) => self.prompts.retain(|prompt| prompt.wait.id != Some(id)),
            Event::TurnEnded(ending) => {
                self.turn_ended(ending);
                return Some(News::TurnEnded);
            }
            Event::Exited(why) => {
                let said = match &why {
                    None => format!("{} has exited", self.name),
                    Some(why) if self.is_connected => format!("{} has stopped: {why}", self.name),
                    Some(why) => format!("{} did not start: {why}", self.name),
                };
                self.prompts.clear();
                self.transcript.error(&said);
                self.session.lost(said);
                self.failure = why;
            }
        }
        None
    }

    /// Why `session` cannot be opened, when the agent has said that it cannot. No other one is
    /// opened in its place: that is for the person to do.
    fn cannot_open(&self, session: Option<&SessionId>) -> Option<String> {
        session.filter(|_| !self.can.load).map(|_| format!("{} cannot go on with earlier sessions.", self.name))
    }

    fn not_opened(&mut self, why: String) {
        let again = match self.session.id() {
            Some(session) if self.can.load => {
                format!("/resume {} tries again, /new starts another session.", text::line(&session.to_string()))
            }
            Some(_) => "/new starts another session.".to_owned(),
            None => "/new tries again.".to_owned(),
        };
        self.transcript.error(&format!("The session did not open: {why}\n{again}"));
        self.session.not_opened(why.clone());
        self.failure = Some(why);
    }

    fn update(&mut self, session: &SessionId, update: Update) -> Option<News> {
        if let Some(within) = self.left.get(session).cloned() {
            if let Update::Subagent { session: child, .. } = update {
                self.left.insert(child, within);
            }
            return None;
        }
        // What is told of a session before it is open has happened long ago: it is shown, and
        // changes nothing of what is so now.
        if self.session.is_open() {
            self.session.apply(session, &update);
        }
        self.transcript.apply(session, &self.session, &update);
        // What it asked before it was stopped is answered as cancelled, by being dropped.
        if let Update::Subagent { session: child, doing: Some(Doing::Ended(Ending::Cancelled)), .. } = &update {
            self.prompts.retain(|prompt| prompt.wait.session.as_ref() != Some(child));
        }
        if self.session.id().is_some_and(|own| own != session) {
            return None;
        }
        match update {
            Update::Settings(settings) => self.settings = settings,
            Update::Usage(usage) => self.usage = Some(usage),
            Update::Commands(commands) => {
                self.commands = commands;
                return Some(News::Commands);
            }
            _ => {}
        }
        None
    }

    /// Leaves the session, and goes on with another or with a new one. False when it cannot be now.
    pub fn open(&mut self, session: Option<SessionId>) -> bool {
        if let Some(why) = self.refusal().or_else(|| self.cannot_open(session.as_ref())) {
            self.notice = Some(why);
            return false;
        }
        self.prompts.clear();
        self.leave();
        if let Some(session) = &session {
            self.come_back_to(session);
        }
        self.session = Session::new(session.clone());
        (self.settings, self.commands, self.usage) = (Vec::new(), Vec::new(), None);
        self.begin();
        self.send(Command::Open(session, self.servers.clone()));
        true
    }

    fn leave(&mut self) {
        let Some(session) = self.session.id() else { return };
        if self.session.is_open() && self.can.close {
            self.send(Command::Close(session.clone()));
        }
        let all = self.transcript.sessions().chain(self.session.subagents()).chain([session]);
        self.left.extend(all.map(|left| (left.clone(), session.clone())));
    }

    /// What `session` says counts again, and what all beneath it says. It may have been beneath
    /// another itself.
    fn come_back_to(&mut self, session: &SessionId) {
        self.left.retain(|left, within| left != session && within != session);
    }

    /// Asks for the sessions there were before.
    pub fn look_up_sessions(&mut self) {
        self.send(Command::List);
        self.notify("Looking for sessions…");
    }

    /// Asks for a setting to be another. What it comes to is what the agent answers.
    pub fn set(&mut self, setting: SettingId, value: Value) {
        let notice = match self.open_session() {
            Ok(session) => {
                self.send(Command::Set(session.clone(), setting, value));
                "Changing it…".to_owned()
            }
            Err(why) => why,
        };
        self.notice = Some(notice);
    }

    /// Tells the agent what the person wants of it, all of it or nothing. False when it cannot be
    /// now.
    pub fn say(&mut self, text: &str, attached: Vec<Attachment>) -> bool {
        let session = match self.refusal().map_or_else(|| self.open_session(), Err) {
            Ok(session) => session.clone(),
            Err(why) => {
                self.notice = Some(why);
                return false;
            }
        };
        let image = attached.iter().find_map(|attached| match attached {
            Attachment::Image { name, .. } => Some(name),
            Attachment::File(_) => None,
        });
        if let Some(name) = image.filter(|_| !self.can.see) {
            self.notice = Some(format!("Not sent: {} takes no images. Erase {name} to send the rest.", self.name));
            return false;
        }
        self.send(Command::Prompt(session, text.to_owned(), attached));
        self.transcript.person(text);
        self.session.turn_began();
        true
    }

    /// Stops the work under way. What it asked is answered as cancelled, by being dropped. What a
    /// subagent asked stands: it may go on, and the agent says so when it does not.
    pub fn cancel(&mut self) {
        let asks = self.prompts.iter().any(|prompt| prompt.wait.id.is_some());
        if let Some(session) = self.session.id().filter(|_| self.session.is_working() || asks) {
            self.send(Command::Cancel(session.clone()));
            self.notify("Stopping…");
        }
        let is_of_subagent = |prompt: &Prompt| prompt.wait.session.as_ref().is_some_and(|it| self.session.has(it));
        self.prompts.retain(|prompt| prompt.wait.id.is_none() || is_of_subagent(prompt));
    }

    /// Leaves the question that is shown without an answer, and the work to go on. False when none
    /// is shown.
    pub fn leave_question(&mut self) -> bool {
        let is_question = matches!(self.prompts.front(), Some(Prompt { panel: Panel::Question { .. }, .. }));
        is_question && self.prompts.pop_front().is_some()
    }

    /// The session to go on with another time, when there is something in it to go on with.
    pub fn resumable(&self) -> Option<&SessionId> {
        self.session.id().filter(|_| self.can.load && self.transcript.is_begun())
    }

    fn begin(&mut self) {
        self.transcript.begin(&self.name, names(&self.servers));
    }

    /// Keeps only the servers this agent can use, and says so.
    fn leave_out_servers(&mut self) {
        let is_far = |server: &McpServer| matches!(server.at, ServerAt::Address { .. });
        let (left_out, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.servers).into_iter().partition(|server| is_far(server) && !self.can.reach);
        self.servers = kept;
        if !left_out.is_empty() {
            self.begin();
            self.notice = Some(format!("{} cannot use {}.", self.name, names(&left_out).join(", ")));
        }
    }

    /// The session, or why there is none to do anything in. An agent may tell of one before it is
    /// open.
    fn open_session(&self) -> Result<&SessionId, String> {
        match self.session.id().filter(|_| self.session.is_open()) {
            Some(session) => Ok(session),
            None if self.session.is_opening() => Err(format!("{} is not ready yet.", self.name)),
            None => Err("No session is open: /new starts one.".to_owned()),
        }
    }

    /// Why nothing new can be begun now.
    fn refusal(&self) -> Option<String> {
        if self.session.is_lost() {
            Some(format!("{} is gone. Ctrl+C twice to leave.", self.name))
        } else if self.prompts.iter().any(|prompt| prompt.wait.id.is_none()) {
            Some("Sign in first.".to_owned())
        } else if self.session.is_opening() {
            Some(format!("{} is not ready yet.", self.name))
        } else {
            self.session.is_working().then(|| format!("{} is working. Esc stops it.", self.name))
        }
    }

    fn turn_ended(&mut self, ending: Ending) {
        // The turn's own prompts end with it. A subagent may go on, and its prompts with it.
        let session = self.session.id();
        self.prompts.retain(|prompt| prompt.wait.id.is_none() || prompt.wait.session.as_ref() != session);
        self.notice = None;
        if let Ending::Failed(why) = &ending {
            self.transcript.error(why);
        }
        self.session.turn_ended(ending);
    }

    fn ask(&mut self, Ask { id, what }: Ask) {
        let asker = match &what {
            Asked::Permission { session, .. } => Some(session),
            Asked::Question { session, .. } => session.as_ref(),
        };
        // Dropping the answer cancels it.
        if asker.is_some_and(|asker| self.left.contains_key(asker)) {
            return;
        }
        let prompt = match what {
            Asked::Permission { session, call, change, options, answer } => {
                let line = self.transcript.ask(&session, &self.session, &call, change);
                let call = self.transcript.place_of(&session, &call);
                let wait = Wait { id: Some(id), session: Some(session), kind: Kind::Permission, line };
                Prompt { wait, panel: Panel::Permission { call, options, chosen: None, answer } }
            }
            Asked::Question { session, message, form: Some(form), answer } => {
                let wait = Wait { id: Some(id), session, kind: Kind::Question, line: text::line(&message) };
                Prompt { wait, panel: Panel::Question { message: text::block(&message), form, answer } }
            }
            Asked::Question { form: None, .. } => {
                self.transcript.error(&format!("{} asked something this client has no form for.", self.name));
                return;
            }
        };
        self.prompts.push_back(prompt);
    }

    fn need_sign_in(&mut self, why: &str) {
        self.signed_in();
        let wait = Wait { id: None, session: None, kind: Kind::Auth, line: format!("Sign in to {}", self.name) };
        let panel = Panel::SignIn { why: text::line(why), chosen: None, under_way: false };
        self.prompts.push_back(Prompt { wait, panel });
    }

    fn signed_in(&mut self) {
        self.prompts.retain(|prompt| prompt.wait.id.is_some());
    }

    /// Takes a key for the prompt that is shown.
    pub fn answer(&mut self, key: Key) {
        let Some(prompt) = self.prompts.front_mut() else { return };
        match &mut prompt.panel {
            Panel::Permission { options, chosen, .. } => match key {
                Key::Down | Key::Up => *chosen = moved(*chosen, options.len(), key == Key::Down),
                Key::Confirm => match chosen.and_then(|at| options.get(at)).cloned() {
                    Some(option) => self.permit(option.id),
                    None => self.notify(CHOOSE_FIRST),
                },
                _ => {}
            },
            Panel::Question { form, .. } => match form.key(key) {
                Outcome::Editing => {}
                Outcome::Sent(content) => self.reply(Some(content)),
                Outcome::Declined => self.reply(None),
            },
            Panel::SignIn { chosen, under_way, .. } => match key {
                // Besides the ways there are, the person may have signed in elsewhere.
                Key::Down | Key::Up => *chosen = moved(*chosen, self.sign_ins.len() + 1, key == Key::Down),
                Key::Confirm if *under_way => self.notify("Finish signing in first."),
                Key::Confirm => match chosen.map(|at| self.sign_ins.get(at)) {
                    Some(Some(SignIn { command: Some(command), .. })) => self.sign_in = Some(command.clone()),
                    Some(Some(SignIn { id, .. })) => {
                        *under_way = true;
                        self.agent.send(Command::SignIn(id.clone()));
                        self.notify("Signing in…");
                    }
                    Some(None) => {
                        self.hear(Event::SignedIn);
                    }
                    None => self.notify(CHOOSE_FIRST),
                },
                _ => {}
            },
        }
    }

    /// What the person has just chosen to sign in with, for whoever has the terminal to run. How it
    /// ended is then to be heard.
    pub fn sign_in(&mut self) -> Option<SignInCommand> {
        self.sign_in.take()
    }

    /// Takes what the person pasted for the prompt that is shown. False when it has no place for it.
    pub fn paste(&mut self, pasted: &str) -> bool {
        match self.prompts.front_mut() {
            Some(Prompt { panel: Panel::Question { form, .. }, .. }) => {
                form.paste(pasted);
                true
            }
            _ => false,
        }
    }

    // An agent that no longer waits for an answer has withdrawn, and says so.

    fn permit(&mut self, option: PermissionId) {
        if let Some(Prompt { panel: Panel::Permission { answer, .. }, .. }) = self.prompts.pop_front() {
            answer.give(option);
        }
    }

    fn reply(&mut self, content: Option<Content>) {
        if let Some(Prompt { panel: Panel::Question { answer, .. }, .. }) = self.prompts.pop_front() {
            answer.give(content);
        }
    }

    fn send(&self, command: Command) {
        self.agent.send(command);
    }
}

/// None is chosen for the person: an Enter meant for something else is no answer.
const CHOOSE_FIRST: &str = "Choose with ↑ and ↓ first.";

/// The next one that is chosen of `count`, down the list or up.
fn moved(chosen: Option<usize>, count: usize, is_down: bool) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match chosen {
        Some(at) if is_down => (at + 1).min(last),
        Some(at) => at.saturating_sub(1),
        None if is_down => 0,
        None => last,
    })
}

fn names(servers: &[McpServer]) -> Vec<String> {
    servers.iter().map(|server| text::line(&server.name)).collect()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver, TryRecvError};

    use cadenza_osc7501::State;

    use super::*;
    use crate::agent::Speaker;
    use crate::form::{Field, Holds, Input};
    use crate::settings::About;
    use crate::tool::ToolChange;

    /// An agent that does nothing, and what it was told.
    #[derive(Default, Clone)]
    struct Told(Rc<RefCell<Vec<Command>>>);

    impl AgentHandle for Told {
        fn send(&self, command: Command) {
            self.0.borrow_mut().push(command);
        }
    }

    impl Told {
        fn take(&self) -> Vec<Command> {
            self.0.take()
        }
    }

    const ALL: Can = Can { load: true, list: true, close: true, reach: true, see: true };

    /// With the session "s" open.
    fn opened() -> (Engine, Told) {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), None, told.clone());
        let sign_ins = vec![SignIn { id: "browser".into(), name: "A browser".to_owned(), command: None }];
        engine.hear(Event::Connected { sign_ins, can: ALL });
        engine.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!(told.take(), [Command::Open(None, Vec::new())]);
        (engine, told)
    }

    #[test]
    fn an_image_goes_only_to_an_agent_that_takes_them() {
        let attached = || {
            let image = Attachment::Image { name: "[image 1]".to_owned(), media_type: "image/png", data: vec![1] };
            vec![Attachment::File("/a.txt".into()), image]
        };
        let (mut engine, told) = opened();
        assert!(engine.say("Look", attached()));
        assert_eq!(told.take(), [Command::Prompt("s".into(), "Look".to_owned(), attached())]);
        engine.hear(Event::TurnEnded(Ending::Finished));
        engine.can.see = false;
        assert!(!engine.say("Look", attached()));
        assert_eq!(engine.notice(), Some("Not sent: fake takes no images. Erase [image 1] to send the rest."));
        assert_eq!(told.take(), []);
        assert!(engine.say("Look", vec![Attachment::File("/a.txt".into())]));
    }

    fn permission(id: u64, session: &str) -> (Event, Receiver<PermissionId>) {
        let (sender, answered) = mpsc::channel();
        let options = [("yes", "Allow"), ("no", "Reject")];
        let what = Asked::Permission {
            session: session.into(),
            call: "t".into(),
            change: ToolChange { title: Some("rm a".to_owned()), ..ToolChange::default() },
            options: options.map(|(id, name)| Permission { id: id.into(), name: name.to_owned() }).into(),
            answer: Answer::new(move |answer| drop(sender.send(answer))),
        };
        (Event::Ask(Ask { id, what }), answered)
    }

    fn root(engine: &Engine) -> String {
        let records = engine.records();
        let Some(record) = records.get(&None) else { return "none".to_owned() };
        let state = match record.report.state {
            State::Idle => "idle",
            State::Working { .. } => "working",
            State::Done => "done",
            State::Blocked { .. } => "blocked",
            State::Error => "error",
        };
        let msg = record.report.msg.as_ref().map(|msg| format!(" {}", msg.as_str())).unwrap_or_default();
        format!("{state}{msg}")
    }

    fn said(by: Speaker, text: &str) -> Update {
        Update::Said { by, message: None, text: text.to_owned() }
    }

    #[test]
    fn a_turn_goes_from_what_the_person_says_to_its_end() {
        let (mut engine, told) = opened();
        assert_eq!(root(&engine), "idle");
        assert!(engine.say("Mend it", Vec::new()));
        assert_eq!(told.take(), [Command::Prompt("s".into(), "Mend it".to_owned(), Vec::new())]);
        assert!(!engine.say("And that", Vec::new()), "one thing at a time");
        assert_eq!(engine.notice(), Some("fake is working. Esc stops it."));

        let (ask, answered) = permission(1, "s");
        engine.hear(ask);
        assert_eq!(root(&engine), "blocked rm a");
        engine.answer(Key::Confirm);
        assert_eq!(answered.try_recv(), Err(TryRecvError::Empty), "none is chosen for the person");
        engine.answer(Key::Down);
        engine.answer(Key::Confirm);
        assert_eq!(answered.try_recv(), Ok("yes".into()));
        assert_eq!((engine.is_asking(), root(&engine)), (false, "working".to_owned()));

        engine.hear(Event::Update("s".into(), said(Speaker::Agent, "It is *mended*.\nSo it is.")));
        assert_eq!(engine.hear(Event::TurnEnded(Ending::Finished)), Some(News::TurnEnded));
        assert_eq!(root(&engine), "done It is mended.");
        engine.seen();
        assert_eq!(root(&engine), "idle");
        assert_eq!(engine.resumable(), Some(&"s".into()));
    }

    #[test]
    fn what_is_asked_is_cancelled_with_the_turn_and_told_of_once() {
        let (mut engine, told) = opened();
        engine.say("Go", Vec::new());
        let ((first, first_answer), (second, second_answer)) = (permission(1, "s"), permission(2, "s"));
        engine.hear(first);
        engine.hear(second);
        assert!(engine.prompt().unwrap().heading.ends_with("asks for permission (+1 more)"));
        engine.hear(Event::Withdrawn(1));
        assert_eq!(first_answer.try_recv(), Err(TryRecvError::Disconnected));
        engine.cancel();
        assert_eq!(second_answer.try_recv(), Err(TryRecvError::Disconnected));
        assert_eq!(told.take()[1..], [Command::Cancel("s".into())]);
        engine.hear(Event::TurnEnded(Ending::Cancelled));
        assert_eq!((root(&engine), engine.notice()), ("idle".to_owned(), None));
    }

    fn subagent(of: &str, session: &str, doing: Doing) -> Event {
        Event::Update(of.into(), Update::Subagent { session: session.into(), title: None, doing: Some(doing) })
    }

    #[test]
    fn what_a_subagent_asks_goes_with_the_subagent_and_not_with_the_turn() {
        let (mut engine, told) = opened();
        engine.say("Go", Vec::new());
        engine.hear(subagent("s", "a", Doing::Working));
        engine.hear(subagent("a", "b", Doing::Working));
        let [own, a, b] = [(1, "s"), (2, "a"), (3, "b")].map(|(id, session)| {
            let (ask, answered) = permission(id, session);
            engine.hear(ask);
            answered
        });
        engine.cancel();
        assert_eq!(told.take()[1..], [Command::Cancel("s".into())]);
        assert_eq!(own.try_recv(), Err(TryRecvError::Disconnected));
        engine.hear(Event::TurnEnded(Ending::Cancelled));
        // That it rests does not say that what it asked is done with.
        engine.hear(subagent("s", "a", Doing::Ended(Ending::Finished)));
        assert_eq!((a.try_recv(), b.try_recv()), (Err(TryRecvError::Empty), Err(TryRecvError::Empty)));

        engine.hear(subagent("a", "b", Doing::Ended(Ending::Cancelled)));
        assert_eq!((a.try_recv(), b.try_recv()), (Err(TryRecvError::Empty), Err(TryRecvError::Disconnected)));
        assert_eq!(engine.records().len(), 2, "the session's and that of the one that still asks");
        engine.answer(Key::Down);
        engine.answer(Key::Confirm);
        assert_eq!((a.try_recv(), engine.is_asking()), (Ok("yes".into()), false));
    }

    #[test]
    fn a_session_that_was_left_is_heard_again_only_when_it_is_gone_back_to() {
        let (mut engine, _) = opened();
        let words = |engine: &Engine| {
            let said = engine
                .transcript()
                .entries()
                .iter()
                .filter(|entry| matches!(entry.kind, crate::transcript::Kind::Said(..)));
            said.map(|entry| entry.text.clone()).collect::<Vec<_>>()
        };
        // One that is announced, and one that is not.
        engine.hear(subagent("s", "a", Doing::Working));
        engine.hear(Event::Update("b".into(), said(Speaker::Agent, "Before")));
        assert!(engine.open(None));
        let late = |engine: &mut Engine| {
            engine.hear(subagent("a", "c", Doing::Working));
            for session in ["s", "a", "b", "c"] {
                engine.hear(Event::Update(session.into(), said(Speaker::Agent, "Late")));
                let command = AgentCommand { name: "late".to_owned(), about: String::new(), takes: None };
                assert_eq!(engine.hear(Event::Update(session.into(), Update::Commands(vec![command]))), None);
                let (ask, answered) = permission(1, session);
                engine.hear(ask);
                assert_eq!(answered.try_recv(), Err(TryRecvError::Disconnected), "{session}");
            }
        };
        // Neither before the next one has an id nor after.
        late(&mut engine);
        engine.hear(Event::Opened("t".into(), Vec::new()));
        late(&mut engine);
        engine.hear(Event::Update("t".into(), said(Speaker::Agent, "Mine")));
        engine.hear(subagent("t", "d", Doing::Working));
        engine.hear(Event::Update("d".into(), said(Speaker::Agent, "Helping")));
        assert_eq!((words(&engine), engine.commands().len()), (vec!["Mine".to_owned(), "Helping".to_owned()], 0));
        assert_eq!((root(&engine), engine.records().len()), ("idle".to_owned(), 2));

        assert!(engine.open(Some("s".into())));
        engine.hear(Event::Update("s".into(), said(Speaker::Person, "Mend it")));
        engine.hear(Event::Update("b".into(), said(Speaker::Agent, "Before")));
        engine.hear(Event::Update("t".into(), said(Speaker::Agent, "Late")));
        engine.hear(Event::Opened("s".into(), Vec::new()));
        let (ask, answered) = permission(2, "s");
        engine.hear(ask);
        assert_eq!((words(&engine), engine.is_asking()), (vec!["Mend it".to_owned(), "Before".to_owned()], true));
        assert_eq!(answered.try_recv(), Err(TryRecvError::Empty));

        // One that was a subagent's can be gone on with by itself.
        engine.hear(Event::Withdrawn(2));
        assert!(engine.open(Some("b".into())));
        engine.hear(Event::Update("b".into(), said(Speaker::Agent, "Before")));
        engine.hear(Event::Opened("b".into(), Vec::new()));
        assert_eq!(words(&engine), ["Before"]);
    }

    #[test]
    fn an_agent_that_cannot_load_is_asked_only_for_new_sessions() {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), Some("s".into()), told.clone());
        engine.hear(Event::Connected { sign_ins: Vec::new(), can: Can { load: false, ..ALL } });
        assert_eq!((told.take(), root(&engine)), (vec![], "error fake cannot go on with earlier sessions.".to_owned()));
        assert!(!engine.open(Some("s".into())));
        assert_eq!((told.take(), engine.notice()), (vec![], Some("fake cannot go on with earlier sessions.")));
        assert!(engine.open(None));
        assert_eq!(told.take(), [Command::Open(None, Vec::new())]);
    }

    #[test]
    fn a_question_is_answered_or_left() {
        let (mut engine, _) = opened();
        let ask = |engine: &mut Engine, has_form: bool| {
            let (sender, answered) = mpsc::channel();
            let field = Field::new("a", "A", true, Input::text(None, Holds::Text { least: 0, most: 9 }));
            let what = Asked::Question {
                session: Some("s".into()),
                message: "Which?".to_owned(),
                form: has_form.then(|| Form::new(vec![field])),
                answer: Answer::new(move |answer| drop(sender.send(answer))),
            };
            engine.hear(Event::Ask(Ask { id: 7, what }));
            answered
        };
        let answered = ask(&mut engine, true);
        assert!(engine.paste("b"));
        [Key::Confirm, Key::Confirm].into_iter().for_each(|key| engine.answer(key));
        let content = Content::from([("a".to_owned(), crate::form::Value::Text("b".to_owned()))]);
        assert_eq!(answered.try_recv(), Ok(Some(content)));

        let answered = ask(&mut engine, true);
        assert!(engine.leave_question());
        assert_eq!(answered.try_recv(), Err(TryRecvError::Disconnected));
        assert!(!engine.leave_question());

        let answered = ask(&mut engine, false);
        assert_eq!(answered.try_recv(), Err(TryRecvError::Disconnected), "it is not shown as another");
        assert!(!engine.is_asking());
    }

    #[test]
    fn a_turn_that_needs_a_sign_in_was_not_taken() {
        let (mut engine, told) = opened();
        engine.say("Go", Vec::new());
        assert_eq!(engine.hear(Event::SignInNeeded("Expired".to_owned())), Some(News::NotTaken));
        assert_eq!(root(&engine), "blocked Sign in to fake");
        assert!(!engine.say("Go", Vec::new()), "not before that");
        engine.answer(Key::Confirm);
        assert_eq!((told.take().len(), engine.notice()), (1, Some(CHOOSE_FIRST)), "none is chosen for them");
        [Key::Down, Key::Confirm].into_iter().for_each(|key| engine.answer(key));
        assert_eq!(told.take(), [Command::SignIn("browser".into())]);
        assert_eq!(engine.hear(Event::SignInNeeded("Wrong".to_owned())), None, "nothing was asked meanwhile");
        assert_eq!(engine.notice(), None, "it is not signing in any more");
        engine.hear(Event::SignedIn);
        assert_eq!((engine.is_asking(), root(&engine)), (false, "idle".to_owned()));
        assert_eq!(told.take(), [], "the session is open still");
    }

    #[test]
    fn a_command_to_sign_in_with_is_for_whoever_has_the_terminal() {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), None, told.clone());
        let command = SignInCommand { args: vec!["--login".to_owned()], env: Default::default() };
        let sign_in = SignIn { id: "code".into(), name: "A code".to_owned(), command: Some(command.clone()) };
        engine.hear(Event::Connected { sign_ins: vec![sign_in], can: ALL });
        engine.hear(Event::SignInNeeded("Who?".to_owned()));
        told.take();
        [Key::Down, Key::Confirm].into_iter().for_each(|key| engine.answer(key));
        assert_eq!((engine.sign_in(), engine.sign_in()), (Some(command), None), "once");
        assert_eq!(told.take(), [], "it is not the agent's to do");
        engine.hear(Event::SignedIn);
        assert_eq!(told.take(), [Command::Open(None, Vec::new())]);
    }

    #[test]
    fn what_a_session_had_in_it_changes_nothing_of_what_is_so_now() {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), Some("s".into()), told.clone());
        engine.hear(Event::Connected { sign_ins: Vec::new(), can: ALL });
        engine.hear(Event::Update("s".into(), said(Speaker::Person, "Mend it")));
        engine.hear(Event::Update("s".into(), said(Speaker::Agent, "Done")));
        assert_eq!(root(&engine), "none");
        assert!(!engine.say("Go", Vec::new()), "it is not open yet");
        engine.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!((root(&engine), engine.transcript().entries().len()), ("idle".to_owned(), 3));

        assert!(engine.open(None));
        assert_eq!(told.take()[1..], [Command::Close("s".into()), Command::Open(None, Vec::new())]);
        assert_eq!((root(&engine), engine.transcript().entries().len()), ("none".to_owned(), 1));
    }

    #[test]
    fn a_session_is_set_up_as_the_agent_says_of_it_and_not_of_another() {
        let (mut engine, told) = opened();
        let mode = Setting { id: "mode".into(), name: "Mode".to_owned(), about: About::Mode, choices: Vec::new() };
        engine.set("mode".into(), Value::Named("plan".to_owned()));
        assert_eq!(told.take(), [Command::Set("s".into(), "mode".into(), Value::Named("plan".to_owned()))]);
        assert!(engine.settings().is_empty(), "it is so once the agent says it");
        engine.hear(Event::Configured("other".into(), vec![mode.clone()]));
        engine.hear(Event::Update("other".into(), Update::Settings(vec![mode.clone()])));
        assert_eq!((engine.settings().len(), engine.notice()), (0, Some("Changing it…")));
        engine.hear(Event::Configured("s".into(), vec![mode]));
        assert_eq!((engine.settings().len(), engine.notice()), (1, None));
    }

    #[test]
    fn a_server_the_agent_cannot_reach_is_left_out_and_named() {
        let server = |name: &str, at| McpServer { name: name.to_owned(), at };
        let near = ServerAt::Program { program: PathBuf::from("/bin/sh"), args: Vec::new(), env: [].into() };
        let far = ServerAt::Address { url: "https://a.ro".to_owned(), headers: [].into() };
        let servers = vec![server("near", near), server("far", far)];
        for (reach, given) in [(false, 1), (true, 2)] {
            let told = Told::default();
            let mut engine = Engine::new("fake".to_owned(), servers.clone(), None, told.clone());
            engine.hear(Event::Connected { sign_ins: Vec::new(), can: Can { reach, ..ALL } });
            assert_eq!(told.take(), [Command::Open(None, servers[..given].to_vec())]);
            assert_eq!(engine.notice(), (!reach).then_some("fake cannot use far."));
        }
    }

    #[test]
    fn an_agent_that_is_gone_says_why_and_takes_nothing_more() {
        let (mut engine, _) = opened();
        engine.hear(Event::Exited(Some("out of luck".to_owned())));
        assert_eq!(root(&engine), "error fake has stopped: out of luck");
        assert_eq!(engine.failure(), Some("out of luck"));
        assert!(!engine.say("Go", Vec::new()));
        assert_eq!(engine.notice(), Some("fake is gone. Ctrl+C twice to leave."));
    }
}
