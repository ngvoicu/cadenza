//! A tool call: what the agent has a tool do, and what came of it.

use std::path::PathBuf;

use crate::agent::ids;

ids!(CallId);

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: CallId,
    /// The agent's own name for the tool, if it says it.
    pub name: Option<String>,
    pub title: String,
    pub status: ToolStatus,
    /// All it does is read, which is for the agent.
    pub is_read: bool,
    pub content: Vec<ToolContent>,
    /// The files it touches.
    pub places: Vec<PathBuf>,
    pub input: Option<ToolInput>,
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
    pub name: Option<String>,
    pub title: Option<String>,
    pub status: Option<ToolStatus>,
    pub is_read: Option<bool>,
    pub content: Option<Vec<ToolContent>>,
    pub places: Option<Vec<PathBuf>>,
    pub input: Option<ToolInput>,
}

impl ToolCall {
    /// One of which nothing is known yet but that there is one.
    pub fn unknown(id: CallId) -> Self {
        Self {
            id,
            name: None,
            title: "tool call".to_owned(),
            status: ToolStatus::UnderWay,
            is_read: false,
            content: Vec::new(),
            places: Vec::new(),
            input: None,
        }
    }

    pub fn update(&mut self, change: ToolChange) {
        let ToolChange { name, title, status, is_read, content, places, input } = change;
        self.name = name.or(self.name.take());
        replace(&mut self.title, title);
        replace(&mut self.status, status);
        replace(&mut self.is_read, is_read);
        replace(&mut self.content, content);
        replace(&mut self.places, places);
        self.input = input.or(self.input.take());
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
