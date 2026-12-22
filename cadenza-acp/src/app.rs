//! What the person sees and does, and what comes of it.

mod menus;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema::{
    AuthMethod, AvailableCommand, ElicitationAcceptAction, ElicitationAction, McpServer, PermissionOption,
    PermissionOptionId, SessionId, SessionUpdate, StopReason, ToolCallId,
};
use agent_client_protocol::{Error, ErrorCode};
use futures::channel::oneshot;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::Stylize as _;
use ratatui::text::Line;
use ratatui_textarea::TextArea;

use crate::agent::{self, Ask, Asked, Can, Command, Commands};
use crate::footer::Footer;
use crate::form::{Form, Outcome, Row};
use crate::session::{Session, Wait};
use crate::settings::Settings;
use crate::status::reporter::Records;
use crate::status::{Kind, State};
use crate::transcript::Transcript;
use crate::{link, servers, text};

pub struct App {
    /// What the agent is called here.
    pub name: String,
    is_connected: bool,
    can: Can,
    /// What the agent is given besides its own tools.
    servers: Vec<McpServer>,
    pub session: Session,
    pub settings: Settings,
    agent_commands: Vec<AvailableCommand>,
    pub transcript: Transcript,
    pub draft: TextArea<'static>,
    pub footer: Footer,
    started: Instant,
    /// What waits for the person, the one shown first.
    prompts: VecDeque<Prompt>,
    /// The keys go to the prompt that is shown, and not to the draft.
    on_prompt: bool,
    pub menu: Option<menus::Open>,
    pub notice: Option<String>,
    /// How many lines above the end of the transcript the view is.
    pub scrolled: usize,
    sign_ins: Vec<AuthMethod>,
    /// What was asked, the last at the end.
    asked: Vec<String>,
    /// Which of these is in the draft.
    recalled: Option<usize>,
    commands: Commands,
    pub leaving: bool,
    /// Why the agent is gone, when it failed.
    pub failure: Option<String>,
}

struct Prompt {
    wait: Wait,
    panel: Panel,
}

enum Panel {
    Permission {
        call: (SessionId, ToolCallId),
        options: Vec<PermissionOption>,
        chosen: Option<usize>,
        answer: oneshot::Sender<PermissionOptionId>,
    },
    Question {
        message: String,
        form: Form,
        answer: oneshot::Sender<ElicitationAction>,
    },
    SignIn {
        why: String,
        chosen: usize,
        under_way: bool,
    },
}

/// The prompt as it is shown.
pub struct Shown<'a> {
    pub heading: String,
    pub detail: Vec<Line<'static>>,
    /// The tool call it is about.
    pub call: Option<&'a (SessionId, ToolCallId)>,
    pub rows: Vec<Row>,
    pub problem: Option<&'a str>,
    pub has_keys: bool,
}

const SCROLL: usize = 10;
/// How long the spinner stands still.
pub const SPIN: Duration = Duration::from_millis(100);

fn names(servers: &[McpServer]) -> Vec<String> {
    servers.iter().map(|server| text::line(servers::name(server))).collect()
}

/// What a session begins with on the screen.
fn opening(name: &str, servers: &[McpServer]) -> Transcript {
    Transcript::new(name, names(servers), link::are_followed())
}

impl App {
    /// `session` is the one to go on with; with none a new one is started.
    pub fn new(
        name: String,
        cwd: PathBuf,
        servers: Vec<McpServer>,
        commands: Commands,
        session: Option<SessionId>,
        typed: &str,
    ) -> Self {
        let mut draft = TextArea::default();
        draft.insert_str(typed);
        draft.set_cursor_line_style(ratatui::style::Style::new());
        Self {
            transcript: opening(&name, &servers),
            footer: Footer::new(cwd),
            started: Instant::now(),
            name,
            is_connected: false,
            can: Can::default(),
            servers,
            session: Session::new(session),
            settings: Settings::default(),
            agent_commands: Vec::new(),
            draft,
            prompts: VecDeque::new(),
            on_prompt: false,
            menu: None,
            notice: None,
            scrolled: 0,
            sign_ins: Vec::new(),
            asked: Vec::new(),
            recalled: None,
            commands,
            leaving: false,
            failure: None,
        }
    }

    pub fn records(&self) -> Records {
        self.session.records(&self.prompts.iter().map(|prompt| &prompt.wait).collect::<Vec<_>>())
    }

    /// Something is under way that the person watches.
    pub fn is_busy(&self) -> bool {
        let root = self.records().remove(&None);
        root.is_none_or(|report| matches!(report.state, State::Working { .. }))
    }

    pub fn spinner(&self) -> char {
        const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let frames = self.started.elapsed().as_millis() / SPIN.as_millis();
        FRAMES[usize::try_from(frames).unwrap_or_default() % FRAMES.len()]
    }

    pub fn shown(&self) -> Option<Shown<'_>> {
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
        let said = |text: &str| text::block(text).lines().map(|line| line.to_owned().bold().into()).collect();
        let (asks, detail, rows, problem) = match &prompt.panel {
            Panel::Permission { call: (session, id), options, chosen, .. } => {
                let rows = options.iter().enumerate().map(|(at, option)| row(&option.name, at, *chosen));
                ("asks for permission", self.transcript.asked(session, id), rows.collect(), None)
            }
            Panel::Question { message, form, .. } => ("asks", said(message), form.rows(), form.problem()),
            Panel::SignIn { why, chosen, .. } => {
                let methods = self.sign_ins.iter().map(AuthMethod::name).chain(["I have signed in: try again"]);
                let rows = methods.enumerate().map(|(at, name)| row(name, at, Some(*chosen)));
                ("needs you to sign in", said(why), rows.collect(), None)
            }
        };
        let call = match &prompt.panel {
            Panel::Permission { call, .. } => Some(call),
            _ => None,
        };
        let heading = format!("{who} {asks}{more}");
        Some(Shown { heading, detail, call, rows, problem, has_keys: self.on_prompt })
    }

    pub fn key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        self.session.seen();
        self.notice = None;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if !self.on_prompt && self.menu_key(key) {
            return;
        }
        match key.code {
            KeyCode::Char('c') if control => self.interrupt(),
            KeyCode::Char('d') if control && self.draft.is_empty() => self.leaving = true,
            KeyCode::Tab => self.on_prompt = !self.on_prompt && !self.prompts.is_empty(),
            KeyCode::Char('o') if control => self.transcript.expand(),
            KeyCode::PageUp => self.scrolled += SCROLL,
            KeyCode::PageDown => self.scrolled = self.scrolled.saturating_sub(SCROLL),
            KeyCode::Esc => self.escape(),
            _ if self.on_prompt => self.prompt_key(key),
            KeyCode::BackTab => self.next_effort(),
            KeyCode::Char('p') if control => self.recall(true),
            KeyCode::Char('n') if control => self.recall(false),
            KeyCode::Char('j') if control => self.draft.insert_newline(),
            KeyCode::Enter if !key.modifiers.is_empty() => self.draft.insert_newline(),
            KeyCode::Enter => self.submit(),
            // Past the ends of the draft they go through the conversation. A wheel sends them too,
            // where the program does not ask for the mouse: that would take links from it.
            KeyCode::Up if self.draft.cursor().0 == 0 => self.scrolled += 1,
            KeyCode::Down if self.draft.cursor().0 + 1 == self.draft.lines().len() => {
                self.scrolled = self.scrolled.saturating_sub(1);
            }
            _ => {
                self.draft.input(key);
                self.look_up_commands();
            }
        }
    }

    pub fn paste(&mut self, pasted: &str) {
        self.session.seen();
        match (self.prompts.front_mut(), &mut self.menu) {
            (Some(Prompt { panel: Panel::Question { form, .. }, .. }), _) if self.on_prompt => form.paste(pasted),
            (_, Some(menus::Open { title: Some(_), menu })) => {
                menu.search(format!("{}{}", menu.query(), text::line(pasted)));
            }
            _ => {
                self.draft.insert_str(text::block(&pasted.replace("\r\n", "\n").replace('\r', "\n")));
                self.look_up_commands();
            }
        }
    }

    pub fn agent(&mut self, event: agent::Event) {
        match event {
            agent::Event::Connected { sign_ins, can } => {
                (self.is_connected, self.sign_ins, self.can) = (true, sign_ins, can);
                self.leave_out_servers();
                self.send(Command::Open(self.session.id().cloned(), self.servers.clone()));
            }
            agent::Event::Opened { session, options, modes } => {
                self.signed_in();
                self.session.opened(session);
                self.settings = Settings::new(options, modes);
                self.failure = None;
            }
            agent::Event::NotOpened(why) => {
                let again = match self.session.id() {
                    Some(session) => format!(
                        "/resume {} tries again, /new starts another session.",
                        text::line(&session.to_string())
                    ),
                    None => "/new tries again.".to_owned(),
                };
                self.transcript.error(&format!("The session did not open: {why}\n{again}"));
                self.session.not_opened(why.clone());
                self.failure = Some(why);
            }
            agent::Event::Configured(session, options) => {
                if self.session.id() == Some(&session) {
                    self.settings.configured(options);
                    self.notice = None;
                }
            }
            agent::Event::ModeSet(session, mode) => {
                if self.session.id() == Some(&session) {
                    self.settings.mode_changed(&mode);
                    self.notice = None;
                }
            }
            agent::Event::Sessions(sessions) => {
                self.notice = None;
                self.choose_session(sessions);
            }
            agent::Event::Refused(why) => self.notice = Some(text::line(&why)),
            agent::Event::SignInNeeded(why) => self.need_sign_in(&why),
            agent::Event::SignedIn => {
                self.signed_in();
                if !self.session.is_open() {
                    self.send(Command::Open(self.session.id().cloned(), self.servers.clone()));
                }
            }
            agent::Event::Update(session, update) => self.update(&session, update),
            agent::Event::Ask(ask) => self.ask(ask),
            agent::Event::Withdrawn(id) => self.drop_prompts(|prompt| prompt.wait.id == Some(id)),
            agent::Event::TurnEnded(Err(error)) if error.code == ErrorCode::AUTH_REQUIRED => {
                self.session.turn_refused();
                self.need_sign_in(&agent::describe(&error));
                if self.draft.is_empty() {
                    self.draft.insert_str(self.asked.last().map(String::as_str).unwrap_or_default());
                }
            }
            agent::Event::TurnEnded(ended) => self.turn_ended(ended),
            agent::Event::Exited(why) => {
                let said = match &why {
                    None => format!("{} has exited", self.name),
                    Some(why) if self.is_connected => format!("{} has stopped: {why}", self.name),
                    Some(why) => format!("{} did not start: {why}", self.name),
                };
                self.prompts.clear();
                self.on_prompt = false;
                self.transcript.error(&said);
                self.session.lost(said);
                self.failure = why;
            }
        }
    }

    fn update(&mut self, session: &SessionId, update: SessionUpdate) {
        // What is told of a session before it is open has happened long ago: it is shown, and
        // changes nothing of what is so now.
        if self.session.is_open() {
            self.session.apply(session, &update);
        }
        self.transcript.apply(session, &self.session, &update);
        if self.session.id().is_none_or(|own| own == session) {
            self.footer.apply(&update);
            match update {
                SessionUpdate::ConfigOptionUpdate(update) => self.settings.configured(update.config_options),
                SessionUpdate::CurrentModeUpdate(update) => self.settings.mode_changed(&update.current_mode_id),
                SessionUpdate::AvailableCommandsUpdate(update) => {
                    self.agent_commands = update.available_commands;
                    if self.menu.as_ref().is_some_and(|open| open.title.is_none()) {
                        self.look_up_commands();
                    }
                }
                _ => {}
            }
        }
    }

    /// Leaves the session, and goes on with another or with a new one.
    fn open(&mut self, session: Option<SessionId>) {
        if let Some(why) = self.refusal() {
            self.notice = Some(why);
            return;
        }
        self.drop_prompts(|_| true);
        if let Some(left) = self.session.id().filter(|_| self.session.is_open() && self.can.close) {
            self.send(Command::Close(left.clone()));
        }
        self.session = Session::new(session.clone());
        self.transcript = opening(&self.name, &self.servers);
        (self.settings, self.agent_commands) = (Settings::default(), Vec::new());
        self.footer.begin();
        self.scrolled = 0;
        self.send(Command::Open(session, self.servers.clone()));
    }

    /// Keeps only the servers this agent can use, and says so.
    fn leave_out_servers(&mut self) {
        let is_far = |server: &McpServer| matches!(server, McpServer::Http(_));
        let (left_out, kept) =
            std::mem::take(&mut self.servers).into_iter().partition(|it| is_far(it) && !self.can.reach);
        self.servers = kept;
        if !Vec::is_empty(&left_out) {
            self.transcript = opening(&self.name, &self.servers);
            self.notice = Some(format!("{} cannot use {}.", self.name, names(&left_out).join(", ")));
        }
    }

    /// The session to go on with another time, when there is something in it to go on with.
    pub fn resumable(&self) -> Option<&SessionId> {
        self.session.id().filter(|_| self.can.load && self.transcript.is_begun())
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

    fn turn_ended(&mut self, ended: Result<StopReason, Error>) {
        // The turn's own prompts end with it. A subagent may go on, and its prompts with it.
        let session = self.session.id().cloned();
        self.drop_prompts(|prompt| prompt.wait.id.is_some() && prompt.wait.session == session);
        self.footer.look_up_branch();
        self.notice = None;
        match ended {
            Ok(reason) => self.session.turn_ended(reason),
            Err(error) => {
                let why = agent::describe(&error);
                self.transcript.error(&why);
                self.session.turn_failed(why);
            }
        }
    }

    fn submit(&mut self) {
        let written = self.draft.lines().join("\n");
        if written.trim().is_empty() {
            return;
        }
        let Some(text) = self.run_own(written.trim()) else { return };
        let session = match self.refusal().map_or_else(|| self.open_session(), Err) {
            Ok(session) => session,
            Err(why) => {
                self.notice = Some(why);
                return;
            }
        };
        self.send(Command::Prompt(session.clone(), text.clone()));
        self.transcript.person(&text);
        self.session.turn_began();
        self.draft.clear();
        self.asked.push(written);
        (self.recalled, self.scrolled) = (None, 0);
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
        if self.session.is_working() {
            self.cancel();
        } else if self.draft.is_empty() {
            self.leaving = true;
        } else {
            self.draft.clear();
            (self.menu, self.recalled) = (None, None);
        }
    }

    fn escape(&mut self) {
        let on_question = matches!(self.prompts.front(), Some(Prompt { panel: Panel::Question { .. }, .. }));
        if self.on_prompt && on_question {
            self.next_prompt();
        } else {
            self.cancel();
        }
    }

    /// Stops the work under way. What it asked is answered as cancelled, by being dropped.
    fn cancel(&mut self) {
        let asks = self.prompts.iter().any(|prompt| prompt.wait.id.is_some());
        if let Some(session) = self.session.id().filter(|_| self.session.is_working() || asks) {
            self.send(Command::Cancel(session.clone()));
            self.notice = Some("Stopping…".to_owned());
        }
        self.drop_prompts(|prompt| prompt.wait.id.is_some());
    }

    fn ask(&mut self, ask: Ask) {
        let Ask { id, what } = ask;
        match what {
            Asked::Permission { session, tool, options, answer } => {
                let call = (session.clone(), tool.tool_call_id.clone());
                let line = self.transcript.ask(&session, &self.session, tool);
                let wait = Wait { id: Some(id), session: Some(session), kind: Kind::Permission, line };
                self.push(Prompt { wait, panel: Panel::Permission { call, options, chosen: None, answer } });
            }
            Asked::Question { session, message, schema, answer } => {
                let Some(form) = Form::new(&schema) else {
                    // Dropping the answer cancels it: the agent goes on without one.
                    self.transcript.error(&format!("{} asked something this client has no form for.", self.name));
                    return;
                };
                let wait = Wait { id: Some(id), session, kind: Kind::Question, line: text::line(&message) };
                self.push(Prompt { wait, panel: Panel::Question { message, form, answer } });
            }
        }
    }

    fn need_sign_in(&mut self, why: &str) {
        self.signed_in();
        let wait = Wait { id: None, session: None, kind: Kind::Auth, line: format!("Sign in to {}", self.name) };
        let panel = Panel::SignIn { why: text::line(why), chosen: 0, under_way: false };
        self.push(Prompt { wait, panel });
    }

    fn signed_in(&mut self) {
        self.drop_prompts(|prompt| prompt.wait.id.is_none());
    }

    /// Shows a prompt, after those that wait already. It takes the keys only from a person who is
    /// not writing.
    fn push(&mut self, prompt: Prompt) {
        if self.prompts.is_empty() {
            self.on_prompt = self.draft.is_empty() && self.menu.is_none();
        }
        self.prompts.push_back(prompt);
    }

    fn drop_prompts(&mut self, which: impl Fn(&Prompt) -> bool) {
        self.prompts.retain(|prompt| !which(prompt));
        self.on_prompt &= !self.prompts.is_empty();
    }

    fn next_prompt(&mut self) -> Option<Prompt> {
        let answered = self.prompts.pop_front();
        self.on_prompt &= !self.prompts.is_empty();
        answered
    }

    fn prompt_key(&mut self, key: KeyEvent) {
        let Some(prompt) = self.prompts.front_mut() else { return };
        match &mut prompt.panel {
            Panel::Permission { options, chosen, .. } => match key.code {
                KeyCode::Down => *chosen = Some(chosen.map_or(0, |at| at + 1).min(options.len().saturating_sub(1))),
                KeyCode::Up => *chosen = Some(chosen.unwrap_or(options.len()).saturating_sub(1)),
                KeyCode::Enter => match chosen.and_then(|at| options.get(at)).cloned() {
                    Some(option) => self.permit(option.option_id),
                    // None is chosen for the person: an Enter meant for something else is no yes.
                    None => self.notice = Some("Choose with ↑ and ↓ first.".to_owned()),
                },
                _ => {}
            },
            Panel::Question { form, .. } => match form.key(key) {
                Outcome::Editing => {}
                Outcome::Sent(content) => {
                    self.reply(ElicitationAction::Accept(ElicitationAcceptAction::new().content(content)));
                }
                Outcome::Declined => self.reply(ElicitationAction::Decline),
            },
            Panel::SignIn { chosen, under_way, .. } => match key.code {
                KeyCode::Down => *chosen = (*chosen + 1).min(self.sign_ins.len()),
                KeyCode::Up => *chosen = chosen.saturating_sub(1),
                KeyCode::Enter if *under_way => self.notice = Some("Finish signing in first.".to_owned()),
                KeyCode::Enter => match self.sign_ins.get(*chosen) {
                    Some(method) => {
                        *under_way = true;
                        let command = Command::SignIn(method.id().clone());
                        self.send(command);
                        self.notice = Some("Signing in…".to_owned());
                    }
                    None => self.agent(agent::Event::SignedIn),
                },
                _ => {}
            },
        }
    }

    fn permit(&mut self, option: PermissionOptionId) {
        if let Some(Prompt { panel: Panel::Permission { answer, .. }, .. }) = self.next_prompt() {
            // An agent that no longer waits for it has withdrawn, and says so.
            answer.send(option).ok();
        }
    }

    fn reply(&mut self, action: ElicitationAction) {
        if let Some(Prompt { panel: Panel::Question { answer, .. }, .. }) = self.next_prompt() {
            answer.send(action).ok();
        }
    }

    fn send(&self, command: Command) {
        // It fails only once the agent is gone, which is told of by itself.
        self.commands.unbounded_send(command).ok();
    }
}
