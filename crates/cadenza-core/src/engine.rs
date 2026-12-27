//! What goes on between the person and the agent, and how it stands.

use std::collections::{HashMap, VecDeque};

use cadenza_osc7501::{Kind, Records};

use crate::agent::{
    AgentCommand, AgentHandle, Answer, Ask, Asked, Attachment, Can, Command, Doing, Earlier, Effect, Ending, Event,
    Permission, PermissionId, SessionId, SignIn, SignInCommand, SignInId, Terms, Update, Usage,
};
use crate::config::{McpServer, ServerAt};
use crate::form::{self, Content, Form, Row};
use crate::key::Key;
use crate::policy::To;
use crate::session::{Session, Wait};
use crate::settings::{self, About, Choice, Setting, SettingId, Value};
use crate::text;
use crate::transcript::Transcript;

mod driven;

pub use driven::{ByProtocol, Drive, Happening, HostLeft, MadeWith, Outcome, Request, Requested, Wants};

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
    /// The mode each session was in when the person left it.
    modes: HashMap<SessionId, String>,
    /// The person goes on with a session of before, and it is not certain yet that it is in the mode
    /// it was in. Nothing is asked of the agent until it is.
    back: Option<Back>,
    /// What was asked to be set and is not answered yet, by its number.
    sets: HashMap<u64, Set>,
    commands: Vec<AgentCommand>,
    transcript: Transcript,
    usage: Option<Usage>,
    /// What waits for an answer, in the order it was asked.
    prompts: VecDeque<Prompt>,
    sign_ins: Vec<SignIn>,
    /// What the person chose to sign in with, until it is run.
    sign_in: Option<SignInCommand>,
    notice: Option<String>,
    /// Why the agent is gone or opened no session, when it failed.
    failure: Option<String>,
    /// The turn under way, and who began it.
    turn: Option<(u64, By)>,
    /// How many times anything was begun that has a number.
    count: u64,
    /// What another program that drives the session wants of it, if one does.
    drive: Option<Drive>,
    agent: Box<dyn AgentHandle>,
}

/// Who did something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The person who has the terminal.
    Person,
    /// The program that drives the session.
    Host,
    Agent,
    /// This client, as the policy has it.
    Policy,
    /// This client, as nobody answered in the time there was for it.
    Timeout,
}

/// What is known of how a session was that is gone on with.
struct Back {
    /// The mode it was in, by the agent's own name for it.
    mode: Option<String>,
}

/// Something that is to be set.
struct Set {
    setting: SettingId,
    value: Value,
    by: By,
}

/// Why something cannot be done now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The agent is gone.
    Gone,
    SignIn,
    NotReady,
    Working,
    NoSession,
    /// The agent cannot go on with a session of before.
    NoResume,
    NoImages,
    /// It takes links to files, and not what is in them.
    NoEmbeds,
    /// The program that drives the session has not let anything be asked yet.
    Held,
    /// It is for the program that drives the session to do.
    Driven,
    Locked,
    /// The policy leaves this command out.
    Command,
}

/// The same, in words too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub reason: Reason,
    pub said: String,
}

/// How the program that drives the session answers a request.
#[derive(Debug, Clone, PartialEq)]
pub enum HostAnswer {
    /// To one for permission.
    Option(PermissionId),
    /// To a form: what is filled in, by the names of its fields.
    Content(serde_json::Map<String, serde_json::Value>),
    /// To one to sign in: the way to do it.
    Way(SignInId),
    /// It cancels the one for permission, declines the form, and does not sign in.
    Nothing,
}

/// Why a request was not answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unanswered {
    /// It is not open, or not any more.
    Closed,
    /// It is another's to answer.
    NotYours,
    /// It has no such answer, and why.
    Invalid(String),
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
    /// Whose it is to answer. One that is nobody's is never kept.
    to: To,
    panel: Panel,
}

impl Prompt {
    fn is_to_sign_in(&self) -> bool {
        matches!(self.panel, Panel::SignIn { .. })
    }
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
    /// Which mode a session of before is to go on in. It is the client that asks.
    Mode {
        why: String,
        chosen: Option<usize>,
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
    /// What runs once the person confirms what is chosen.
    pub runs: Option<&'a SignInCommand>,
    pub problem: Option<&'a str>,
    /// The person can answer it here.
    pub is_yours: bool,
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
            back: session.as_ref().map(|_| Back { mode: None }),
            session: Session::new(session),
            left: HashMap::new(),
            settings: Vec::new(),
            modes: HashMap::new(),
            sets: HashMap::new(),
            commands: Vec::new(),
            transcript: Transcript::default(),
            usage: None,
            prompts: VecDeque::new(),
            sign_ins: Vec::new(),
            sign_in: None,
            notice: None,
            failure: None,
            turn: None,
            count: 0,
            drive: None,
            agent: Box::new(agent),
        };
        engine.begin();
        engine
    }

    /// The same for another program, that wants of it what `drive` has. How a session of before is
    /// set up is told to that program, and for it to see to.
    pub fn driven(self, drive: Drive) -> Self {
        Self { drive: Some(drive), back: None, ..self }
    }

    /// The same with the session of before in `mode`, as it was left.
    pub fn back_in(self, mode: String) -> Self {
        Self { back: self.back.map(|_| Back { mode: Some(mode) }), ..self }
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

    /// The turn under way, by its number.
    pub fn turn(&self) -> Option<u64> {
        self.turn.map(|(turn, _)| turn)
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

    /// Something waits for the person who has the terminal.
    pub fn is_asking(&self) -> bool {
        self.first().is_some()
    }

    /// Where the first one is that is the person's to answer in the terminal.
    fn first(&self) -> Option<usize> {
        self.prompts.iter().position(|prompt| prompt.to == To::Terminal)
    }

    /// What waits for the person first, or else for the program that drives the session.
    pub fn prompt(&self) -> Option<Shown<'_>> {
        let prompt = self.prompts.get(self.first().unwrap_or(0))?;
        let is_yours = prompt.to == To::Terminal;
        let of = prompt.wait.session.as_ref().and_then(|session| self.session.title_of(session));
        let who = of.map_or_else(|| self.name.clone(), |of| format!("{} › {of}", self.name));
        let more = match self.prompts.iter().filter(|other| other.to == prompt.to).count() - 1 {
            0 => String::new(),
            more => format!(" (+{more} more)"),
        };
        let row = |text: &str, at: usize, chosen: Option<usize>| Row {
            text: text::line(text),
            is_current: Some(at) == chosen,
            details: Vec::new(),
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
            Panel::Mode { why, chosen } => {
                let rows = self.modes_to_go_on_in().into_iter().enumerate();
                let rows = rows.map(|(at, (name, _))| row(&name, at, *chosen)).collect();
                ("goes on with an earlier session: in which mode?", &**why, None, rows, None)
            }
        };
        let runs = match &prompt.panel {
            Panel::SignIn { chosen, .. } => chosen.and_then(|at| self.sign_ins.get(at)?.command.as_ref()),
            _ => None,
        };
        if is_yours {
            return Some(Shown { heading: format!("{who} {asks}{more}"), said, call, rows, runs, problem, is_yours });
        }
        let heading = format!("{who} {asks}{more} · not here, but where it was started from");
        Some(Shown { heading, said, call, rows: Vec::new(), runs: None, problem: None, is_yours })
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
            Event::Connected { sign_ins, can, build, extensions } => {
                (self.is_connected, self.sign_ins, self.can) = (true, sign_ins, can);
                if !self.take_stock(build, &extensions) {
                    return None;
                }
                self.leave_out_servers();
                match self.cannot_open(self.session.id()) {
                    Some(why) => self.not_opened(why.said),
                    None => self.send_open(),
                }
            }
            Event::Opened(session, settings) => {
                self.signed_in(By::Agent);
                self.come_back_to(&session);
                self.session.opened(session);
                self.settings = settings;
                self.failure = None;
                self.set_up();
                self.go_back_to_mode();
            }
            Event::NotOpened(why) if self.goes_without_prompt(&why) => self.send_open(),
            Event::NotOpened(why) => self.not_opened(why),
            Event::Configured(id, session, outcome) => {
                let set = self.sets.remove(&id);
                if self.session.id() == Some(&session) {
                    self.configured(id, set, outcome);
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
                let turn = self.turn;
                self.notice = None;
                if self.session.is_working() {
                    self.session.turn_ended(Ending::Cancelled);
                    self.end_turn(Ending::Failed(why.clone()));
                }
                self.need_sign_in(&why);
                return turn.filter(|(_, by)| *by == By::Person).map(|_| News::NotTaken);
            }
            Event::SignedIn => {
                self.signed_in(By::Agent);
                if !self.session.is_open() {
                    self.send_open();
                }
            }
            Event::Update(session, update) => return self.update(&session, update),
            Event::Ask(ask) => self.ask(ask),
            Event::Withdrawn(id) => {
                self.close(By::Agent, Outcome::Cancelled, |prompt, _| prompt.wait.id == Some(id));
            }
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
                self.close(By::Agent, Outcome::Cancelled, |_, _| true);
                self.transcript.error(&said);
                self.session.lost(said.clone());
                self.failure = why;
                self.end_turn(Ending::Failed(said.clone()));
                self.not_begun(&said);
            }
        }
        None
    }

    /// Why `session` cannot be opened, when the agent has said that it cannot. No other one is
    /// opened in its place: that is for the person to do.
    fn cannot_open(&self, session: Option<&SessionId>) -> Option<Refusal> {
        session.filter(|_| !self.can.load).map(|_| self.refuse(Reason::NoResume))
    }

    fn send_open(&self) {
        let drive = self.drive.as_ref();
        let terms = Terms {
            servers: self.servers.clone(),
            system_prompt: drive.and_then(Drive::system_prompt),
            meta: drive.map(Drive::meta).unwrap_or_default(),
        };
        self.send(Command::Open(self.session.id().cloned(), terms));
    }

    fn not_opened(&mut self, why: String) {
        self.not_begun(&why);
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
        let turn = self.turn.map(|(turn, _)| turn);
        self.happened(|| Happening::Told { session: session.clone(), turn, update: update.clone() });
        // What is told of a session before it is open has happened long ago: it is shown, and
        // changes nothing of what is so now. Still note a subagent's title so its history shows it.
        if self.session.is_open() {
            self.session.apply(session, &update);
        } else if let Update::Subagent { session: child, title, .. } = &update {
            let known = Update::Subagent { session: child.clone(), title: title.clone(), doing: None };
            self.session.apply(session, &known);
        }
        self.transcript.apply(session, &self.session, &update);
        // What it asked before it was stopped or failed is answered as cancelled, by being dropped.
        if let Update::Subagent {
            session: child,
            doing: Some(Doing::Ended(Ending::Cancelled | Ending::Failed(_))),
            ..
        } = &update
        {
            self.close(By::Agent, Outcome::Cancelled, |prompt, _| prompt.wait.session.as_ref() == Some(child));
        }
        let main = self.session.id().is_none_or(|own| own == session);
        match update {
            Update::ServerFailed { server, why } => self.server_failed(server, why, main),
            _ if !main => return None,
            Update::Settings(settings) => {
                self.settings = settings;
                self.settings_changed();
            }
            Update::Usage(usage) => self.usage = Some(usage),
            Update::Commands(mut commands) => {
                commands.retain(|command| self.drive.as_ref().is_none_or(|drive| drive.allows(&command.name)));
                self.commands = commands;
                return Some(News::Commands);
            }
            _ => {}
        }
        None
    }

    /// Leaves the session, and goes on with another or with a new one.
    pub fn open(&mut self, session: Option<SessionId>) -> Result<(), Refusal> {
        let is_driven = self.drive.as_ref().map(|_| self.refuse(Reason::Driven));
        let refusal = is_driven.or_else(|| self.refusal()).or_else(|| self.cannot_open(session.as_ref()));
        refusal.map_or(Ok(()), Err)?;
        self.leave();
        self.go_on();
        if let Some(session) = &session {
            self.come_back_to(session);
        }
        self.back = session.as_ref().map(|session| Back { mode: self.modes.remove(session) });
        self.session = Session::new(session);
        (self.settings, self.commands, self.usage) = (Vec::new(), Vec::new(), None);
        self.begin();
        self.send_open();
        Ok(())
    }

    fn leave(&mut self) {
        let Some(session) = self.session.id() else { return };
        self.modes.extend(self.mode().map(|mode| (session.clone(), mode)));
        if self.session.is_open() && self.can.close {
            self.send(Command::Close(session.clone()));
        }
        let all = self.transcript.sessions().chain(self.session.subagents()).chain([session]);
        self.left.extend(all.map(|left| (left.clone(), session.clone())));
        // A subagent may have asked, and nobody sees it any more.
        self.close(By::Person, Outcome::Cancelled, |prompt, _| prompt.wait.id.is_some());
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

    /// Asks for a setting to be another. What it comes to is what the agent answers, with the number
    /// this gives.
    pub fn set(&mut self, by: By, setting: SettingId, value: Value) -> Result<u64, Refusal> {
        let session = self.open_session()?.clone();
        if by == By::Person && self.is_locked(&setting) {
            return Err(self.refuse(Reason::Locked));
        }
        let id = self.next();
        self.send(Command::Set(id, session, setting.clone(), value.clone()));
        self.sets.insert(id, Set { setting, value, by });
        self.notify("Changing it…");
        Ok(id)
    }

    /// Tells the agent what is wanted of it, all of it or nothing. Gives the number of the turn.
    pub fn say(&mut self, by: By, text: &str, attached: Vec<Attachment>) -> Result<u64, Refusal> {
        if let Some(refusal) = self.refusal() {
            return Err(refusal);
        }
        let session = self.open_session()?.clone();
        if self.back.is_some() {
            let said = format!("Not sent: it is not certain yet in which mode {} goes on.", self.name);
            return Err(Refusal { reason: Reason::NotReady, said });
        }
        if let Some(drive) = &self.drive {
            if !drive.is_released {
                return Err(self.refuse(Reason::Held));
            }
            if command_in(text).is_some_and(|command| !drive.allows(command)) {
                return Err(self.refuse(Reason::Command));
            }
        }
        for attached in &attached {
            let (reason, said) = match attached {
                Attachment::Image { name, .. } if !self.can.see => {
                    (Reason::NoImages, format!("takes no images. Erase {name} to send the rest."))
                }
                Attachment::Text { path, .. } if !self.can.embed => {
                    (Reason::NoEmbeds, format!("takes only links to files, and not what is in {}.", path.display()))
                }
                _ => continue,
            };
            return Err(Refusal { reason, said: format!("Not sent: {} {said}", self.name) });
        }
        self.send(Command::Prompt(session, text.to_owned(), attached));
        self.transcript.person(text, (by == By::Host).then_some("host"));
        self.session.turn_began();
        let turn = self.next();
        self.turn = Some((turn, by));
        self.happened(|| Happening::TurnBegan { turn, by, text: text.to_owned() });
        Ok(turn)
    }

    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    fn end_turn(&mut self, ending: Ending) {
        if let Some(session) = self.session.id() {
            self.transcript.end_calls(session);
        }
        if let Some((turn, _)) = self.turn.take() {
            self.happened(|| Happening::TurnEnded { turn, ending });
        }
    }

    /// Stops the work under way. What it asked is answered as cancelled, by being dropped. What a
    /// subagent asked stands: it may go on, and the agent says so when it does not.
    pub fn cancel(&mut self, by: By) {
        let asks = self.prompts.iter().any(|prompt| prompt.wait.id.is_some());
        if let Some(session) = self.session.id().filter(|_| self.session.is_working() || asks) {
            self.transcript.end_calls(session);
            self.send(Command::Cancel(session.clone()));
            self.notify("Stopping…");
        }
        self.close(by, Outcome::Cancelled, |prompt, session| {
            let is_of_subagent = prompt.wait.session.as_ref().is_some_and(|it| session.has(it));
            prompt.wait.id.is_some() && !is_of_subagent
        });
    }

    /// Closes what waits and is one of these, without an answer: dropping it cancels it.
    fn close(&mut self, by: By, outcome: Outcome, is_it: impl Fn(&Prompt, &Session) -> bool) {
        let all = std::mem::take(&mut self.prompts).into_iter();
        let (closed, kept): (VecDeque<_>, _) = all.partition(|prompt| is_it(prompt, &self.session));
        self.prompts = kept;
        for prompt in closed {
            self.happened(|| Happening::Closed { id: prompt.wait.id, by, outcome });
        }
    }

    /// Takes the one at `at` out, for `by` to answer it with what comes to `outcome`.
    fn take(&mut self, at: usize, by: By, outcome: Outcome) -> Option<Panel> {
        let prompt = self.prompts.remove(at)?;
        self.happened(|| Happening::Closed { id: prompt.wait.id, by, outcome });
        Some(prompt.panel)
    }

    /// Leaves the question that is shown without an answer, and the work to go on. False when none
    /// is shown.
    pub fn leave_question(&mut self) -> bool {
        let is_question = |at: &usize| matches!(self.prompts[*at].panel, Panel::Question { .. });
        self.first().filter(is_question).is_some_and(|at| self.take(at, By::Person, Outcome::Cancelled).is_some())
    }

    /// The session to go on with another time, when there is something in it to go on with. One of
    /// before is that until it is known not to open.
    pub fn resumable(&self) -> Option<&SessionId> {
        let is_begun = self.can.load && self.transcript.is_begun();
        self.session.id().filter(|_| is_begun || self.session.is_opening())
    }

    /// The mode the session is to be in when it is gone on with, by the agent's own name for it. One
    /// that the person has not agreed to is none.
    pub fn mode(&self) -> Option<String> {
        match &self.back {
            Some(back) => back.mode.clone(),
            None => settings::of(&self.settings, About::Mode)?.value(),
        }
    }

    /// Sees that a session of before is in the mode it was in. Some agents go on in another, that may
    /// let them do more, and do not say so.
    fn go_back_to_mode(&mut self) {
        let Some(back) = &self.back else { return };
        let setting = settings::of(&self.settings, About::Mode);
        let Some(mode) = &back.mode else {
            return match setting.is_some_and(|setting| setting.choices.len() > 1) {
                true => self.ask_for_mode("The agent does not say in which one it was.".to_owned()),
                false => self.go_on(),
            };
        };
        if setting.is_some_and(|setting| setting.is_at(mode)) {
            return self.go_on();
        }
        let to_set = setting.and_then(|setting| Some((setting.id.clone(), setting.choice(mode)?.value.clone())));
        let why = format!("It was in \"{mode}\", which the agent does not have now.");
        if to_set.is_none_or(|(setting, value)| self.set(By::Policy, setting, value).is_err()) {
            self.ask_for_mode(why);
        }
    }

    /// Takes in what became of the mode, set again as it was or as the person chose.
    fn mode_came_to(&mut self, value: &Value, is_set: Result<(), String>) {
        if self.back.is_none() {
            return;
        }
        let value = value.to_string();
        let setting = settings::of(&self.settings, About::Mode);
        let why = match is_set {
            Ok(()) if setting.is_some_and(|setting| setting.is_at(&value)) => return self.go_on(),
            Ok(()) => "the agent did not take it".to_owned(),
            Err(why) => text::line(&why),
        };
        let name = setting.and_then(|setting| setting.choice(&value)).map_or(&value, |choice| &choice.name);
        self.ask_for_mode(format!("It could not be set to \"{name}\": {why}"));
    }

    /// Asks the person which mode it is to be, and says why. When that is asked already, only the
    /// reason is another.
    fn ask_for_mode(&mut self, said: String) {
        self.notice = None;
        let asked = self.prompts.iter_mut().find_map(|prompt| match &mut prompt.panel {
            Panel::Mode { why, .. } => Some(why),
            _ => None,
        });
        if let Some(why) = asked {
            *why = said;
            return;
        }
        let line = format!("Choose the mode {} goes on in", self.name);
        let wait = Wait { id: None, session: self.session.id().cloned(), kind: Kind::Question, line };
        self.wait_for(Prompt { to: To::Terminal, wait, panel: Panel::Mode { why: said, chosen: None } });
    }

    /// Nothing is in the way of what the person asks any more.
    fn go_on(&mut self) {
        self.back = None;
        self.close(By::Person, Outcome::Answered, |prompt, _| matches!(prompt.panel, Panel::Mode { .. }));
    }

    /// The modes a session of before can go on in, each with what is to be set for it. For the one it
    /// is in that is nothing.
    fn modes_to_go_on_in(&self) -> Vec<(String, Option<(SettingId, Value)>)> {
        let Some(setting) = settings::of(&self.settings, About::Mode) else {
            return vec![("Go on: the agent says nothing of its mode now".to_owned(), None)];
        };
        let to_set = |choice: &Choice| match choice.is_current {
            true => (format!("{} · it is in this one now", choice.name), None),
            false => (choice.name.clone(), Some((setting.id.clone(), choice.value.clone()))),
        };
        setting.choices.iter().map(to_set).collect()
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
    fn open_session(&self) -> Result<&SessionId, Refusal> {
        match self.session.id().filter(|_| self.session.is_open()) {
            Some(session) => Ok(session),
            None if self.session.is_opening() => Err(self.refuse(Reason::NotReady)),
            None => Err(self.refuse(Reason::NoSession)),
        }
    }

    /// Why nothing new can be begun now.
    fn refusal(&self) -> Option<Refusal> {
        let reason = if self.session.is_lost() {
            Reason::Gone
        } else if self.prompts.iter().any(Prompt::is_to_sign_in) {
            Reason::SignIn
        } else if self.session.is_opening() {
            Reason::NotReady
        } else {
            self.session.is_working().then_some(Reason::Working)?
        };
        Some(self.refuse(reason))
    }

    fn refuse(&self, reason: Reason) -> Refusal {
        let name = &self.name;
        let said = match reason {
            Reason::Gone => format!("{name} is gone. Ctrl+C twice to leave."),
            Reason::SignIn => "Sign in first.".to_owned(),
            Reason::NotReady => format!("{name} is not ready yet."),
            Reason::Working => format!("{name} is working. Esc stops it."),
            Reason::NoSession => "No session is open: /new starts one.".to_owned(),
            Reason::NoResume => format!("{name} cannot go on with earlier sessions."),
            Reason::NoImages => format!("{name} takes no images."),
            Reason::NoEmbeds => format!("{name} takes only links to files."),
            Reason::Held => "Nothing can be asked yet: this session was started by another program.".to_owned(),
            Reason::Driven => {
                "This session was started by another program, and no other can be opened here.".to_owned()
            }
            Reason::Locked => "The program that started this session keeps it as it is.".to_owned(),
            Reason::Command => "The program that started this session leaves this command out.".to_owned(),
        };
        Refusal { reason, said }
    }

    fn turn_ended(&mut self, ending: Ending) {
        // The turn's own prompts end with it, and those that name no session. A subagent may go on, and its
        // prompts with it.
        self.close(By::Agent, Outcome::Cancelled, |prompt, session| {
            prompt.wait.id.is_some() && prompt.wait.session.as_ref().is_none_or(|of| Some(of) == session.id())
        });
        self.notice = None;
        if let Ending::Failed(why) = &ending {
            self.transcript.error(why);
        }
        self.session.turn_ended(ending.clone());
        self.end_turn(ending);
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
            Asked::Permission { session, call, change, mut options, answer } => {
                let line = self.transcript.ask(&session, &self.session, &call, *change);
                let call = self.transcript.place_of(&session, &call);
                let wait = Wait { id: Some(id), session: Some(session), kind: Kind::Permission, line };
                let known = self.drive.as_ref().zip(call.and_then(|at| self.transcript.call(at)));
                let to = match known {
                    Some((drive, call)) if drive.refuses(call) => To::Refuse,
                    Some((drive, call)) if drive.approves(call, &options) => To::Approve,
                    _ => self.whose(Kind::Permission),
                };
                if let Some(drive) = &self.drive {
                    options.retain(|option| drive.offers(option.effect, to));
                }
                Prompt { to, wait, panel: Panel::Permission { call, options, chosen: None, answer } }
            }
            Asked::Question { session, message, form: Some(form), answer } => {
                let wait = Wait { id: Some(id), session, kind: Kind::Question, line: text::line(&message) };
                let panel = Panel::Question { message: text::block(&message), form, answer };
                Prompt { to: self.whose(Kind::Question), wait, panel }
            }
            Asked::Question { form: None, .. } => {
                self.transcript.error(&format!("{} asked something this client has no form for.", self.name));
                return;
            }
        };
        self.wait_for(prompt);
    }

    /// Whose a request of this kind is to answer.
    fn whose(&self, kind: Kind) -> To {
        self.drive.as_ref().map_or(To::Terminal, |drive| drive.whose(kind))
    }

    fn wait_for(&mut self, prompt: Prompt) {
        if let Some(request) = self.drive.is_some().then(|| self.request(&prompt)).flatten() {
            self.happened(|| Happening::Asked(request));
        }
        let to = prompt.to;
        self.prompts.push_back(prompt);
        let at = self.prompts.len() - 1;
        match to {
            To::Refuse => self.say_no(at, By::Policy),
            To::Approve => self.say_yes(at),
            To::Terminal | To::Host => {}
        }
    }

    /// What the program that drives the session is told of a prompt, if it is of one.
    fn request(&self, Prompt { wait, to, panel }: &Prompt) -> Option<Request> {
        let transcript = &self.transcript;
        let what = match panel {
            Panel::Permission { call, options, .. } => Requested::Permission {
                call: call.and_then(|at| transcript.call(at)).cloned().map(Box::new),
                options: options.clone(),
            },
            Panel::Question { message, form, .. } => Requested::Form { message: message.clone(), form: form.clone() },
            Panel::SignIn { why, .. } => Requested::SignIn { why: why.clone(), ways: self.sign_ins.clone() },
            // It is asked only where the person goes on with a session of their own.
            Panel::Mode { .. } => return None,
        };
        Some(Request { id: wait.id, to: *to, session: wait.session.clone(), title: wait.line.clone(), what })
    }

    /// What waits for the program that drives the session.
    pub fn requests_for_host(&self) -> Vec<Request> {
        self.prompts.iter().filter(|prompt| prompt.to == To::Host).filter_map(|prompt| self.request(prompt)).collect()
    }

    /// Answers the one at `at` as nobody's to allow.
    fn say_no(&mut self, at: usize, by: By) {
        let outcome = match &self.prompts[at].panel {
            Panel::Permission { options, .. } if options.iter().any(|it| it.effect == Effect::RejectOnce) => {
                Outcome::Refused
            }
            Panel::Question { .. } | Panel::SignIn { .. } => Outcome::Declined,
            Panel::Permission { .. } | Panel::Mode { .. } => Outcome::Cancelled,
        };
        match self.take(at, by, outcome) {
            Some(Panel::Permission { options, answer, .. }) => {
                // Where there is no such answer it is dropped, which cancels it.
                if let Some(no) = options.iter().find(|option| option.effect == Effect::RejectOnce) {
                    answer.give(no.id.clone());
                }
            }
            Some(Panel::Question { answer, .. }) => answer.give(None),
            Some(Panel::SignIn { why, .. }) if !self.session.is_open() => self.not_opened(why),
            Some(Panel::SignIn { .. } | Panel::Mode { .. }) | None => {}
        }
    }

    /// Lets the tool that the one at `at` is about run this once.
    fn say_yes(&mut self, at: usize) {
        if let Some(Panel::Permission { options, answer, .. }) = self.take(at, By::Policy, Outcome::Allowed)
            && let Some(yes) = options.iter().find(|option| option.effect == Effect::AllowOnce)
        {
            answer.give(yes.id.clone());
        }
    }

    fn need_sign_in(&mut self, why: &str) {
        // The way that was tried came to nothing.
        self.close(By::Agent, Outcome::Failed, |prompt, _| prompt.is_to_sign_in());
        let wait = Wait { id: None, session: None, kind: Kind::Auth, line: format!("Sign in to {}", self.name) };
        let panel = Panel::SignIn { why: text::line(why), chosen: None, under_way: false };
        self.wait_for(Prompt { to: self.whose(Kind::Auth), wait, panel });
    }

    fn signed_in(&mut self, by: By) {
        self.close(by, Outcome::SignedIn, |prompt, _| prompt.is_to_sign_in());
    }

    /// Takes a key for the prompt that is shown.
    pub fn answer(&mut self, key: Key) {
        let Some(at) = self.first() else { return };
        let mut modes = self.modes_to_go_on_in();
        match &mut self.prompts[at].panel {
            Panel::Permission { options, chosen, .. } => match key {
                Key::Down | Key::Up => *chosen = moved(*chosen, options.len(), key == Key::Down),
                Key::Confirm => match chosen.and_then(|at| options.get(at)).cloned() {
                    Some(option) => self.permit(&option),
                    None => self.notify(CHOOSE_FIRST),
                },
                _ => {}
            },
            Panel::Question { form, .. } => match form.key(key) {
                form::Outcome::Editing => {}
                form::Outcome::Sent(content) => self.reply(Some(content)),
                form::Outcome::Declined => self.reply(None),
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
                        self.signed_in(By::Person);
                        self.hear(Event::SignedIn);
                    }
                    None => self.notify(CHOOSE_FIRST),
                },
                _ => {}
            },
            Panel::Mode { chosen, .. } => match key {
                Key::Down | Key::Up => *chosen = moved(*chosen, modes.len(), key == Key::Down),
                Key::Confirm => match chosen.filter(|at| *at < modes.len()).map(|at| modes.swap_remove(at).1) {
                    Some(None) => self.go_on(),
                    Some(Some((setting, value))) => drop(self.set(By::Person, setting, value)),
                    None => self.notify(CHOOSE_FIRST),
                },
                _ => {}
            },
        }
    }

    /// Answers the request `id` for the program that drives the session.
    pub fn answer_for_host(&mut self, id: Option<u64>, answer: HostAnswer) -> Result<(), Unanswered> {
        let invalid = |why: String| Err(Unanswered::Invalid(why));
        let at = self.prompts.iter().position(|prompt| prompt.wait.id == id).ok_or(Unanswered::Closed)?;
        if self.prompts[at].to != To::Host {
            return Err(Unanswered::NotYours);
        }
        match (&mut self.prompts[at].panel, answer) {
            (Panel::Permission { options, .. }, HostAnswer::Option(chosen)) => {
                let Some(option) = options.iter().find(|option| option.id == chosen) else {
                    return invalid(format!("{chosen}: there is no such option"));
                };
                let outcome = Outcome::of(option.effect);
                if let Some(Panel::Permission { answer, .. }) = self.take(at, By::Host, outcome) {
                    answer.give(chosen);
                }
            }
            (Panel::Permission { .. }, HostAnswer::Nothing) => {
                drop(self.take(at, By::Host, Outcome::Cancelled));
            }
            (Panel::Question { form, .. }, HostAnswer::Content(answers)) => {
                let content = form.filled(&answers).map_err(Unanswered::Invalid)?;
                if let Some(Panel::Question { answer, .. }) = self.take(at, By::Host, Outcome::Answered) {
                    answer.give(Some(content));
                }
            }
            (Panel::SignIn { under_way, .. }, HostAnswer::Way(way)) => {
                match self.sign_ins.iter().find(|known| known.id == way) {
                    None => return invalid(format!("{way}: there is no such way to sign in")),
                    Some(SignIn { command: Some(_), .. }) => return invalid(format!("{way}: it needs a terminal")),
                    Some(_) if *under_way => return invalid("it is under way already".to_owned()),
                    Some(_) => *under_way = true,
                }
                self.send(Command::SignIn(way));
            }
            (Panel::Question { .. } | Panel::SignIn { .. }, HostAnswer::Nothing) => self.say_no(at, By::Host),
            (Panel::Mode { .. }, _) | (_, HostAnswer::Option(_) | HostAnswer::Content(_) | HostAnswer::Way(_)) => {
                return invalid("that is no answer to a request of this kind".to_owned());
            }
        }
        Ok(())
    }

    /// Refuses all that waits for the program that drives the session: it is gone.
    fn refuse_for_host(&mut self) {
        while let Some(at) = self.prompts.iter().position(|prompt| prompt.to == To::Host) {
            self.say_no(at, By::Policy);
        }
    }

    /// Refuses the request `id`, which has waited long enough for the program that drives the session.
    pub fn time_out(&mut self, id: Option<u64>) {
        if let Some(at) = self.prompts.iter().position(|prompt| prompt.wait.id == id && prompt.to == To::Host) {
            self.say_no(at, By::Timeout);
        }
    }

    /// What the person has just chosen to sign in with, for whoever has the terminal to run. How it
    /// ended is then to be heard.
    pub fn sign_in(&mut self) -> Option<SignInCommand> {
        self.sign_in.take()
    }

    /// Takes what the person pasted for the prompt that is shown. False when it has no place for it.
    pub fn paste(&mut self, pasted: &str) -> bool {
        match self.first().map(|at| &mut self.prompts[at].panel) {
            Some(Panel::Question { form, .. }) => {
                form.paste(pasted);
                true
            }
            _ => false,
        }
    }

    // An agent that no longer waits for an answer has withdrawn, and says so.

    fn permit(&mut self, option: &Permission) {
        let outcome = Outcome::of(option.effect);
        if let Some(Panel::Permission { answer, .. }) = self.first().and_then(|at| self.take(at, By::Person, outcome)) {
            answer.give(option.id.clone());
        }
    }

    fn reply(&mut self, content: Option<Content>) {
        let outcome = if content.is_some() { Outcome::Answered } else { Outcome::Declined };
        if let Some(Panel::Question { answer, .. }) = self.first().and_then(|at| self.take(at, By::Person, outcome)) {
            answer.give(content);
        }
    }

    fn send(&self, command: Command) {
        self.agent.send(command);
    }
}

/// The command that `text` is for the agent, if it is one: a path is none.
fn command_in(text: &str) -> Option<&str> {
    let name = text.trim_start().strip_prefix('/')?.split(char::is_whitespace).next()?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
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
    use crate::agent::{Build, Speaker};
    use crate::form::{Field, Holds, Input};
    use crate::settings::About;
    use crate::tool::ToolChange;

    /// An agent that does nothing, and what it was told.
    #[derive(Default, Clone)]
    pub struct Told(Rc<RefCell<Vec<Command>>>);

    impl AgentHandle for Told {
        fn send(&self, command: Command) {
            self.0.borrow_mut().push(command);
        }
    }

    impl Told {
        pub fn take(&self) -> Vec<Command> {
            self.0.take()
        }
    }

    pub const ALL: Can = Can {
        load: true,
        list: true,
        close: true,
        reach: true,
        see: true,
        embed: true,
        loses_links: false,
        be_told: true,
        be_told_anew: true,
    };

    /// With the session "s" open.
    fn opened() -> (Engine, Told) {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), None, told.clone());
        let sign_ins = vec![SignIn { id: "browser".into(), name: "A browser".to_owned(), command: None }];
        engine.hear(Event::Connected { sign_ins, can: ALL, build: Build::default(), extensions: Vec::new() });
        engine.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!(told.take(), [Command::Open(None, Terms::default())]);
        (engine, told)
    }

    /// The modes "tight" and "wide", in the one that is `current`.
    fn modes(current: &str) -> Vec<Setting> {
        let choice = |name: &str| Choice {
            value: Value::Named(name.to_owned()),
            name: name.to_uppercase(),
            detail: String::new(),
            is_current: name == current,
        };
        let choices = ["tight", "wide"].map(choice).to_vec();
        vec![Setting { id: "m".into(), name: "Mode".to_owned(), about: About::Mode, choices }]
    }

    /// The session "s" of before, that was in `mode` and is now in "wide".
    fn back(mode: Option<&str>) -> (Engine, Told) {
        let told = Told::default();
        let engine = Engine::new("fake".to_owned(), Vec::new(), Some("s".into()), told.clone());
        let mut engine = match mode {
            Some(mode) => engine.back_in(mode.to_owned()),
            None => engine,
        };
        engine.hear(Event::Connected {
            sign_ins: Vec::new(),
            can: ALL,
            build: Build::default(),
            extensions: Vec::new(),
        });
        engine.hear(Event::Opened("s".into(), modes("wide")));
        assert!(matches!(told.0.borrow_mut().remove(0), Command::Open(Some(_), _)));
        (engine, told)
    }

    /// Whether what the person says goes to the agent.
    fn is_sent(engine: &mut Engine, told: &Told) -> bool {
        let is_taken = engine.say(By::Person, "Go", Vec::new()).is_ok();
        assert_eq!(told.take().iter().any(|command| matches!(command, Command::Prompt(..))), is_taken);
        is_taken
    }

    fn mode_set(told: &Told) -> u64 {
        match &told.take()[..] {
            [Command::Set(id, _, _, value)] if value.to_string() == "tight" => *id,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_session_that_comes_back_in_another_mode_is_put_back_before_anything_is_asked() {
        let (mut engine, told) = back(Some("tight"));
        let id = mode_set(&told);
        assert!(!is_sent(&mut engine, &told), "it is not so yet");
        assert_eq!((engine.is_asking(), engine.mode().as_deref()), (false, Some("tight")));
        engine.hear(Event::Configured(id, "s".into(), Ok(modes("tight"))));
        assert!(!engine.is_asking() && is_sent(&mut engine, &told));

        let (mut same, told) = back(Some("wide"));
        assert_eq!(told.take(), [], "there is nothing to set");
        assert!(is_sent(&mut same, &told));
    }

    #[test]
    fn nothing_is_asked_in_a_mode_that_the_person_has_not_agreed_to() {
        for (before, outcome) in [
            (None, None),
            (Some("gone"), None),
            (Some("tight"), Some(Err("Not in your plan".to_owned()))),
            (Some("tight"), Some(Ok(modes("wide")))),
            (Some("tight"), Some(Ok(Vec::new()))),
        ] {
            let (mut engine, told) = back(before);
            if let Some(outcome) = &outcome {
                let id = mode_set(&told);
                engine.hear(Event::Configured(id, "s".into(), outcome.clone()));
            }
            let case = format!("{before:?} {outcome:?}");
            assert!(engine.is_asking() && !is_sent(&mut engine, &told), "{case}");
            assert_eq!(engine.mode().as_deref(), before, "what was not agreed to is not kept: {case}");
            engine.answer(Key::Confirm);
            assert!(engine.is_asking(), "an Enter alone is no answer: {case}");
            // The last one is the one it is in, or that it says nothing of it.
            engine.answer(Key::Up);
            engine.answer(Key::Confirm);
            assert!(!engine.is_asking() && is_sent(&mut engine, &told), "{case}");
        }
    }

    #[test]
    fn the_person_may_choose_another_mode_to_go_on_in() {
        let (mut engine, told) = back(None);
        [Key::Down, Key::Confirm].into_iter().for_each(|key| engine.answer(key));
        let id = mode_set(&told);
        engine.hear(Event::Configured(id, "s".into(), Err("Not in your plan".to_owned())));
        assert!(engine.is_asking() && !is_sent(&mut engine, &told));
        engine.answer(Key::Confirm);
        let id = mode_set(&told);
        engine.hear(Event::Configured(id, "s".into(), Ok(modes("tight"))));
        assert!(!engine.is_asking() && is_sent(&mut engine, &told));
    }

    #[test]
    fn a_session_left_here_is_gone_back_to_in_the_mode_it_was_left_in() {
        let (mut engine, told) = opened();
        engine.hear(Event::Update("s".into(), Update::Settings(modes("tight"))));
        engine.open(None).unwrap();
        engine.hear(Event::Opened("t".into(), modes("wide")));
        assert!(is_sent(&mut engine, &told), "a new one is in no mode of before");
        engine.hear(Event::TurnEnded(Ending::Finished));
        engine.open(Some("s".into())).unwrap();
        told.take();
        engine.hear(Event::Opened("s".into(), modes("wide")));
        let id = mode_set(&told);
        engine.hear(Event::Configured(id, "s".into(), Ok(modes("tight"))));
        assert!(is_sent(&mut engine, &told));
        engine.hear(Event::TurnEnded(Ending::Finished));

        // One that is not known here is asked about, and may be left for another.
        engine.open(Some("u".into())).unwrap();
        engine.hear(Event::Opened("u".into(), modes("wide")));
        assert!(engine.is_asking());
        engine.open(None).unwrap();
        engine.hear(Event::Opened("v".into(), modes("wide")));
        assert!(!engine.is_asking());
    }

    #[test]
    fn an_image_or_a_text_goes_only_to_an_agent_that_takes_them() {
        let text = || Attachment::Text { path: "/b.txt".into(), text: "b".to_owned() };
        let attached = || {
            let image = Attachment::Image { name: "[image 1]".to_owned(), media_type: "image/png", data: vec![1] };
            vec![Attachment::File("/a.txt".into()), text(), image]
        };
        let (mut engine, told) = opened();
        engine.say(By::Person, "Look", attached()).unwrap();
        assert_eq!(told.take(), [Command::Prompt("s".into(), "Look".to_owned(), attached())]);
        engine.hear(Event::TurnEnded(Ending::Finished));
        engine.can.see = false;
        let why = why(engine.say(By::Person, "Look", attached()));
        assert_eq!(why, "Not sent: fake takes no images. Erase [image 1] to send the rest.");
        engine.can.embed = false;
        let refusal = engine.say(By::Host, "Look", vec![text()]).unwrap_err();
        let said = "Not sent: fake takes only links to files, and not what is in /b.txt.";
        assert_eq!((refusal.reason, &*refusal.said), (Reason::NoEmbeds, said));
        assert_eq!(told.take(), []);
        engine.say(By::Person, "Look", vec![Attachment::File("/a.txt".into())]).unwrap();
    }

    /// What is said of something that could not be done.
    pub fn why<T>(outcome: Result<T, Refusal>) -> String {
        outcome.err().map(|refusal| refusal.said).unwrap_or_default()
    }

    pub fn permission(id: u64, session: &str) -> (Event, Receiver<PermissionId>) {
        permission_or(("no", "Reject", Effect::RejectOnce), id, session)
    }

    /// One where `no` is the only way to say no.
    pub fn permission_or(no: (&str, &str, Effect), id: u64, session: &str) -> (Event, Receiver<PermissionId>) {
        let (sender, answered) = mpsc::channel();
        let options = [("yes", "Allow", Effect::AllowOnce), no];
        let what = Asked::Permission {
            session: session.into(),
            call: "t".into(),
            change: Box::new(ToolChange { title: Some("rm a".to_owned()), ..ToolChange::default() }),
            options: options
                .map(|(id, name, effect)| Permission { id: id.into(), name: name.to_owned(), effect })
                .into(),
            answer: Answer::new(move |answer| drop(sender.send(answer))),
        };
        (Event::Ask(Ask { id, what }), answered)
    }

    pub fn root(engine: &Engine) -> String {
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
        engine.say(By::Person, "Mend it", Vec::new()).unwrap();
        assert_eq!(told.take(), [Command::Prompt("s".into(), "Mend it".to_owned(), Vec::new())]);
        let second = engine.say(By::Person, "And that", Vec::new());
        assert_eq!(why(second), "fake is working. Esc stops it.", "one thing at a time");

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
        engine.say(By::Person, "Go", Vec::new()).unwrap();
        let ((first, first_answer), (second, second_answer)) = (permission(1, "s"), permission(2, "s"));
        engine.hear(first);
        engine.hear(second);
        assert!(engine.prompt().unwrap().heading.ends_with("asks for permission (+1 more)"));
        engine.hear(Event::Withdrawn(1));
        assert_eq!(first_answer.try_recv(), Err(TryRecvError::Disconnected));
        engine.cancel(By::Person);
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
        engine.say(By::Person, "Go", Vec::new()).unwrap();
        engine.hear(subagent("s", "a", Doing::Working));
        engine.hear(subagent("a", "b", Doing::Working));
        let [own, a, b] = [(1, "s"), (2, "a"), (3, "b")].map(|(id, session)| {
            let (ask, answered) = permission(id, session);
            engine.hear(ask);
            answered
        });
        engine.cancel(By::Person);
        assert_eq!(told.take()[1..], [Command::Cancel("s".into())]);
        assert_eq!(own.try_recv(), Err(TryRecvError::Disconnected));
        engine.hear(Event::TurnEnded(Ending::Cancelled));
        // That it rests does not say that what it asked is done with.
        engine.hear(subagent("s", "a", Doing::Ended(Ending::Finished)));
        assert_eq!((a.try_recv(), b.try_recv()), (Err(TryRecvError::Empty), Err(TryRecvError::Empty)));

        engine.hear(subagent("a", "b", Doing::Ended(Ending::Cancelled)));
        assert_eq!((a.try_recv(), b.try_recv()), (Err(TryRecvError::Empty), Err(TryRecvError::Disconnected)));
        engine.hear(subagent("a", "c", Doing::Working));
        let (ask, c) = permission(4, "c");
        engine.hear(ask);
        engine.hear(subagent("a", "c", Doing::Ended(Ending::Failed("No".to_owned()))));
        assert_eq!((a.try_recv(), c.try_recv()), (Err(TryRecvError::Empty), Err(TryRecvError::Disconnected)));
        engine.hear(subagent("a", "c", Doing::Ended(Ending::Cancelled)));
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
        engine.open(None).unwrap();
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

        engine.open(Some("s".into())).unwrap();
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
        engine.open(Some("b".into())).unwrap();
        engine.hear(Event::Update("b".into(), said(Speaker::Agent, "Before")));
        engine.hear(Event::Opened("b".into(), Vec::new()));
        assert_eq!(words(&engine), ["Before"]);
    }

    #[test]
    fn a_replayed_subagent_keeps_its_title_in_history_and_does_not_stay_active() {
        let (mut engine, _) = opened();
        engine.open(Some("earlier".into())).unwrap();
        let started =
            Update::Subagent { session: "child".into(), title: Some("Helper".to_owned()), doing: Some(Doing::Working) };
        engine.hear(Event::Update("earlier".into(), started));
        engine.hear(Event::Update("child".into(), said(Speaker::Agent, "Past words")));
        engine.hear(Event::Opened("earlier".into(), Vec::new()));

        let entries = engine.transcript().entries();
        let entry = entries.iter().find(|entry| entry.text == "Past words").unwrap();
        assert_eq!(entry.of.as_deref(), Some("Helper"));
        assert_eq!(engine.records().len(), 1, "only root is in records; replayed child is not active");
        assert_eq!(root(&engine), "idle");
    }

    #[test]
    fn an_agent_that_cannot_load_is_asked_only_for_new_sessions() {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), Some("s".into()), told.clone());
        engine.hear(Event::Connected {
            sign_ins: Vec::new(),
            can: Can { load: false, ..ALL },
            build: Build::default(),
            extensions: Vec::new(),
        });
        assert_eq!((told.take(), root(&engine)), (vec![], "error fake cannot go on with earlier sessions.".to_owned()));
        assert_eq!(why(engine.open(Some("s".into()))), "fake cannot go on with earlier sessions.");
        assert_eq!(told.take(), []);
        engine.open(None).unwrap();
        assert_eq!(told.take(), [Command::Open(None, Terms::default())]);
    }

    #[test]
    fn a_question_is_answered_or_left() {
        let (mut engine, _) = opened();
        let ask_of = |engine: &mut Engine, session: Option<&str>, has_form: bool| {
            let (sender, answered) = mpsc::channel();
            let field = Field::new("a", "A", true, Input::text(None, Holds::Text { least: 0, most: 9 }));
            let what = Asked::Question {
                session: session.map(Into::into),
                message: "Which?".to_owned(),
                form: has_form.then(|| Form::new(vec![field])),
                answer: Answer::new(move |answer| drop(sender.send(answer))),
            };
            engine.hear(Event::Ask(Ask { id: 7, what }));
            answered
        };
        let ask = |engine: &mut Engine, has_form: bool| ask_of(engine, Some("s"), has_form);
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

        // One that names no session ends with the turn. One of a subagent does not, but ends when the session is left.
        engine.say(By::Person, "Go", Vec::new()).unwrap();
        engine.hear(subagent("s", "a", Doing::Working));
        let [of_none, of_subagent] = [None, Some("a")].map(|session| ask_of(&mut engine, session, true));
        engine.hear(Event::TurnEnded(Ending::Finished));
        assert_eq!(of_none.try_recv(), Err(TryRecvError::Disconnected));
        assert_eq!(of_subagent.try_recv(), Err(TryRecvError::Empty));
        engine.open(None).unwrap();
        assert_eq!(of_subagent.try_recv(), Err(TryRecvError::Disconnected));
        assert!(!engine.is_asking());
    }

    #[test]
    fn a_turn_that_needs_a_sign_in_was_not_taken() {
        let (mut engine, told) = opened();
        engine.say(By::Person, "Go", Vec::new()).unwrap();
        assert_eq!(engine.hear(Event::SignInNeeded("Expired".to_owned())), Some(News::NotTaken));
        assert_eq!(root(&engine), "blocked Sign in to fake");
        assert_eq!(why(engine.say(By::Person, "Go", Vec::new())), "Sign in first.");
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
        engine.hear(Event::Connected {
            sign_ins: vec![sign_in],
            can: ALL,
            build: Build::default(),
            extensions: Vec::new(),
        });
        engine.hear(Event::SignInNeeded("Who?".to_owned()));
        told.take();
        assert_eq!(engine.prompt().unwrap().runs, None);
        engine.answer(Key::Down);
        assert_eq!(engine.prompt().unwrap().runs, Some(&command), "it is shown before it runs");
        assert_eq!(engine.sign_in(), None);
        engine.answer(Key::Confirm);
        assert_eq!((engine.sign_in(), engine.sign_in()), (Some(command), None), "once");
        assert_eq!(told.take(), [], "it is not the agent's to do");
        engine.hear(Event::SignedIn);
        assert_eq!(told.take(), [Command::Open(None, Terms::default())]);
    }

    #[test]
    fn what_a_session_had_in_it_changes_nothing_of_what_is_so_now() {
        let told = Told::default();
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), Some("s".into()), told.clone());
        engine.hear(Event::Connected {
            sign_ins: Vec::new(),
            can: ALL,
            build: Build::default(),
            extensions: Vec::new(),
        });
        engine.hear(Event::Update("s".into(), said(Speaker::Person, "Mend it")));
        engine.hear(Event::Update(
            "s".into(),
            Update::Subagent { session: "c".into(), title: Some("Reviewer".to_owned()), doing: Some(Doing::Working) },
        ));
        engine.hear(Event::Update("c".into(), said(Speaker::Agent, "Checked")));
        engine.hear(Event::Update("s".into(), said(Speaker::Agent, "Done")));
        assert_eq!(root(&engine), "none");
        assert_eq!(why(engine.say(By::Person, "Go", Vec::new())), "fake is not ready yet.");
        engine.hear(Event::Opened("s".into(), Vec::new()));
        assert_eq!((root(&engine), engine.transcript().entries().len()), ("idle".to_owned(), 4));
        assert_eq!(engine.transcript().entries()[2].of.as_deref(), Some("Reviewer"));
        assert_eq!(engine.records().len(), 1, "replayed subagents are not active now");

        engine.open(None).unwrap();
        assert_eq!(told.take()[1..], [Command::Close("s".into()), Command::Open(None, Terms::default())]);
        assert_eq!((root(&engine), engine.transcript().entries().len()), ("none".to_owned(), 1));
    }

    #[test]
    fn a_session_is_set_up_as_the_agent_says_of_it_and_not_of_another() {
        let (mut engine, told) = opened();
        let mode = Setting { id: "mode".into(), name: "Mode".to_owned(), about: About::Mode, choices: Vec::new() };
        let id = engine.set(By::Person, "mode".into(), Value::Named("plan".to_owned())).unwrap();
        assert_eq!(told.take(), [Command::Set(id, "s".into(), "mode".into(), Value::Named("plan".to_owned()))]);
        assert!(engine.settings().is_empty(), "it is so once the agent says it");
        engine.hear(Event::Configured(id, "other".into(), Ok(vec![mode.clone()])));
        engine.hear(Event::Update("other".into(), Update::Settings(vec![mode.clone()])));
        assert_eq!((engine.settings().len(), engine.notice()), (0, Some("Changing it…")));
        engine.hear(Event::Configured(id, "s".into(), Ok(vec![mode])));
        assert_eq!((engine.settings().len(), engine.notice()), (1, None));
        engine.hear(Event::Configured(id, "s".into(), Err("not\nnow".to_owned())));
        assert_eq!((engine.settings().len(), engine.notice()), (1, Some("not now")));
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
            engine.hear(Event::Connected {
                sign_ins: Vec::new(),
                can: Can { reach, ..ALL },
                build: Build::default(),
                extensions: Vec::new(),
            });
            assert_eq!(
                told.take(),
                [Command::Open(None, Terms { servers: servers[..given].to_vec(), ..Terms::default() })]
            );
            assert_eq!(engine.notice(), (!reach).then_some("fake cannot use far."));
        }
    }

    #[test]
    fn an_agent_that_is_gone_says_why_and_takes_nothing_more() {
        let (mut engine, _) = opened();
        engine.hear(Event::Exited(Some("out of luck".to_owned())));
        assert_eq!(root(&engine), "error fake has stopped: out of luck");
        assert_eq!(engine.failure(), Some("out of luck"));
        assert_eq!(why(engine.say(By::Person, "Go", Vec::new())), "fake is gone. Ctrl+C twice to leave.");
    }
}
