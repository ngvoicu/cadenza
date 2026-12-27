//! A tool call: what the agent has a tool do, and what came of it.

use std::path::PathBuf;

use crate::agent::{SessionId, ids};

ids!(CallId);

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: CallId,
    /// Which tool it is, if the agent says it.
    pub tool: Option<Tool>,
    /// The subagent that calls it, where the agent only marks it with that.
    pub subagent: Option<SessionId>,
    pub title: String,
    pub status: ToolStatus,
    /// All it does is read, which is for the agent.
    pub is_read: bool,
    pub content: Vec<ToolContent>,
    /// The files it touches.
    pub places: Vec<PathBuf>,
    pub input: Option<ToolInput>,
}

/// A tool as the agent names it for programs. The title of a call is for people, and names none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub origin: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The agent's own.
    Own,
    /// Of the server of this name.
    Server(String),
    /// Of a server that the agent has from elsewhere than the session, such as the person's settings.
    OtherServer(String),
    /// The agent does not say.
    Unsaid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    UnderWay,
    Completed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolContent {
    Text(String),
    /// A file that is to be other than it was.
    Diff {
        path: PathBuf,
        old: String,
        new: String,
    },
}

/// What the tool is given.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInput {
    /// The command it runs, of a tool that runs one.
    pub command: Option<String>,
    pub all: serde_json::Value,
}

/// What is said anew of a tool call. The rest of it stays as it was.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolChange {
    pub tool: Option<Tool>,
    pub subagent: Option<SessionId>,
    pub title: Option<String>,
    pub status: Option<ToolStatus>,
    pub is_read: Option<bool>,
    pub content: Option<Vec<ToolContent>>,
    pub places: Option<Vec<PathBuf>>,
    pub input: Option<ToolInput>,
}

impl ToolChange {
    pub fn ends_call(&self) -> bool {
        matches!(self.status, Some(ToolStatus::Completed | ToolStatus::Failed))
    }
}

impl ToolCall {
    /// One of which nothing is known yet but that there is one.
    pub fn unknown(id: CallId) -> Self {
        Self {
            id,
            tool: None,
            subagent: None,
            title: "tool call".to_owned(),
            status: ToolStatus::UnderWay,
            is_read: false,
            content: Vec::new(),
            places: Vec::new(),
            input: None,
        }
    }

    pub fn update(&mut self, change: ToolChange) {
        let ToolChange { tool, subagent, title, status, is_read, content, places, input } = change;
        let is_said_again = |tool: &Tool| {
            tool.origin == Origin::Unsaid && self.tool.as_ref().is_some_and(|known| known.name == tool.name)
        };
        self.tool = tool.filter(|tool| !is_said_again(tool)).or(self.tool.take());
        self.subagent = subagent.or(self.subagent.take());
        replace(&mut self.title, title);
        replace(&mut self.status, status);
        replace(&mut self.is_read, is_read);
        replace(&mut self.content, content);
        replace(&mut self.places, places);
        self.input = input.or(self.input.take());
    }

    /// The session's server that its tool is of, and what that calls it, where the agent says both.
    pub fn of_server(&self) -> Option<(&str, &str)> {
        match self.tool.as_ref()? {
            Tool { name, origin: Origin::Server(server) } => Some((server, name)),
            _ => None,
        }
    }

    /// The command it runs, if it does.
    pub fn command(&self) -> Option<&str> {
        self.input.as_ref()?.command.as_deref()
    }
}

fn replace<T>(old: &mut T, new: Option<T>) {
    if let Some(new) = new {
        *old = new;
    }
}
