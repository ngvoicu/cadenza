//! What an agent says and what it is told, in no protocol's own words.
//!
//! Text in here is as the agent wrote it: whoever shows it makes it safe first, with [`crate::text`].

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::{Map, Value as Json};

use crate::config::{AgentProfile, McpServer};
use crate::form::{Content, Form};
use crate::policy::SystemPrompt;
use crate::settings::{Setting, SettingId, Value};
use crate::tool::{CallId, ToolCall, ToolChange};

/// Makes a type of its own for each kind of id, so that one is never taken for another.
macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident)+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(std::sync::Arc<str>);

        impl From<&str> for $name {
            fn from(id: &str) -> Self {
                Self(id.into())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    )+};
}
pub(crate) use ids;

ids! {
    SessionId
    MessageId
    /// Of a way to sign in.
    SignInId
    /// Of an answer to a request for permission.
    PermissionId
}

/// What the agent says and asks, in the order it did.
#[derive(Debug)]
pub enum Event {
    /// It is connected. These are the ways to sign in to it, and what it can do.
    Connected {
        sign_ins: Vec<SignIn>,
        can: Can,
        build: Build,
        /// The `_meta` extensions that it says it takes, each by its known name.
        extensions: Vec<&'static str>,
    },
    /// The session is open and set up so, and all there was in it has been told.
    Opened(SessionId, Vec<Setting>),
    /// It opened none, and why.
    NotOpened(String),
    /// How the session is set up after it was to be set up in another way, with the number that had,
    /// or why it was not.
    Configured(u64, SessionId, Result<Vec<Setting>, String>),
    /// The sessions there are in this folder.
    Sessions(Vec<Earlier>),
    /// It did not tell which sessions there are, and why.
    Refused(String),
    /// There is no session, or no longer one that may be used: the person has to sign in. A turn
    /// that was asked for never ran.
    SignInNeeded(String),
    SignedIn,
    Update(SessionId, Update),
    Ask(Ask),
    /// The agent no longer waits for the answer to this.
    Withdrawn(u64),
    TurnEnded(Ending),
    /// It is gone, and why when it did not go by itself.
    Exited(Option<String>),
}

/// What an agent is told at its start that it may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Askable {
    /// That a form is filled in.
    pub forms: bool,
    /// That a command of its own signs the person in, where they have the terminal.
    pub sign_in_commands: bool,
}

impl Askable {
    /// Where there is a person at the terminal, and nobody else has a say.
    pub const ALL: Self = Self { forms: true, sign_in_commands: true };
}

/// What the agent can do besides opening new sessions.
#[derive(Debug, Default, Clone, Copy)]
pub struct Can {
    pub load: bool,
    pub list: bool,
    pub close: bool,
    /// Use MCP servers that have a web address.
    pub reach: bool,
    /// Take images in what the person says.
    pub see: bool,
    /// Take the text of a file there, and not only a link to it.
    pub embed: bool,
    /// It is known to leave out some of the files it is linked to, and does not say so.
    pub loses_links: bool,
    /// Take instructions from the client besides its own.
    pub be_told: bool,
    /// Take them in place of its own.
    pub be_told_anew: bool,
}

/// Which agent it is, as it says itself. Empty where it does not.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Build {
    pub name: String,
    pub version: String,
}

/// What goes to the agent along with what the person says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attachment {
    /// A file, for the agent to read where it is.
    File(PathBuf),
    /// All that is in the file at `path`.
    Text { path: PathBuf, text: String },
    /// An image, and what the person calls it.
    Image { name: String, media_type: &'static str, data: Vec<u8> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    pub id: SignInId,
    pub name: String,
    /// What signs the person in, unless it is the agent once it is told to.
    pub command: Option<SignInCommand>,
}

/// What the command that starts the agent is given besides its own, to sign the person in where it
/// has the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInCommand {
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// A session of before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    pub id: SessionId,
    pub title: Option<String>,
    pub updated: Option<SystemTime>,
}

/// Something that goes on in a session, or in one beneath it.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// More of what is being said, in the message with this id when it has one.
    Said {
        by: Speaker,
        message: Option<MessageId>,
        text: String,
    },
    /// Something the person is to know that is no part of what the agent says.
    Notice(Level, String),
    /// A named MCP server that the agent says failed to start.
    ServerFailed {
        server: String,
        why: String,
    },
    /// A tool call, new or told of anew.
    Tool(ToolCall),
    ToolChanged(CallId, ToolChange),
    /// What one session told another, as far as it is known by now.
    Message {
        id: MessageId,
        from: Option<SessionId>,
        to: Option<SessionId>,
        text: Option<String>,
    },
    /// More of the text of one.
    MessageMore(MessageId, String),
    Plan(Vec<Step>),
    /// Of a session beneath this one: its title, empty when it has none, and what it does. None is
    /// said of what stays as it was.
    Subagent {
        session: SessionId,
        title: Option<String>,
        doing: Option<Doing>,
    },
    /// All the commands the agent has now.
    Commands(Vec<AgentCommand>),
    /// How the session is set up now.
    Settings(Vec<Setting>),
    Usage(Usage),
}

/// How much a notice matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    Person,
    Agent,
    /// The agent, to itself.
    Thought,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    pub status: StepStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    UnderWay,
    Completed,
}

/// What a subagent does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doing {
    Working,
    /// It waits for the person.
    Waiting,
    Ended(Ending),
    /// The agent does not say, or not in words that are known here.
    Unknown,
}

/// How work came to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    Finished,
    Cancelled,
    TokenLimit,
    /// The limit of requests in one turn.
    RequestLimit,
    /// The agent would not go on.
    Refused,
    Failed(String),
    /// It stopped, and why was not said: no success to show.
    Unsaid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCommand {
    pub name: String,
    pub about: String,
    /// What is written after it, of a command that takes something.
    pub takes: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    /// How many tokens of the context are used, and how many there are.
    pub used: u64,
    pub size: u64,
    pub cost: Option<Cost>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cost {
    pub amount: f64,
    pub currency: String,
}

/// Something the agent waits for the person to answer.
#[derive(Debug)]
pub struct Ask {
    pub id: u64,
    pub what: Asked,
}

#[derive(Debug)]
pub enum Asked {
    Permission {
        session: SessionId,
        call: CallId,
        /// What the question says of the call: it may be nothing.
        change: Box<ToolChange>,
        options: Vec<Permission>,
        answer: Answer<PermissionId>,
    },
    Question {
        /// None when it is about signing in or the like.
        session: Option<SessionId>,
        message: String,
        /// None when it has a field there is no input for here.
        form: Option<Form>,
        /// None declines it.
        answer: Answer<Option<Content>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub id: PermissionId,
    pub name: String,
    pub effect: Effect,
}

/// What an answer to a request for permission comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    /// The agent says it in no words that are known here.
    Unknown,
}

/// The way an answer goes back. Dropping it without one cancels what was asked.
pub struct Answer<T>(Box<dyn FnOnce(T) + Send>);

impl<T> Answer<T> {
    pub fn new(give: impl FnOnce(T) + Send + 'static) -> Self {
        Self(Box::new(give))
    }

    pub fn give(self, answer: T) {
        (self.0)(answer);
    }
}

impl<T> fmt::Debug for Answer<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Answer")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Start it again as this says, before any session: it tells anew what it is and can do.
    StartAgain(AgentProfile),
    SignIn(SignInId),
    /// Open this session again, or a new one.
    Open(Option<SessionId>, Terms),
    Close(SessionId),
    /// Tell which sessions there are.
    List,
    /// Set the session up in another way. The answer has the same number.
    Set(u64, SessionId, SettingId, Value),
    /// What the person says, and what goes along with it.
    Prompt(SessionId, String, Vec<Attachment>),
    Cancel(SessionId),
}

/// What a session is opened with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Terms {
    pub servers: Vec<McpServer>,
    pub system_prompt: Option<SystemPrompt>,
    /// What is said to this agent alone, in the place the protocol leaves for it.
    pub meta: Map<String, Json>,
}

/// The way to the agent. When it is dropped the agent is asked to go.
pub trait AgentHandle {
    /// It fails only once the agent is gone, which is told of by itself.
    fn send(&self, command: Command);
}
