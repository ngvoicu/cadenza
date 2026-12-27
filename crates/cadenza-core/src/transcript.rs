//! The conversation: what was said and done, by whom, in the order it began.

use std::collections::HashSet;

use crate::agent::{Doing, Level, MessageId, SessionId, Speaker, Update};
use crate::session::Session;
use crate::text;
use crate::tool::{CallId, ToolCall, ToolChange, ToolStatus};

#[derive(Debug, Default)]
pub struct Transcript {
    entries: Vec<Entry>,
    /// Only a call seen since opening, and still under way, can identify a permission by id alone.
    live: HashSet<usize>,
    /// How many times anything in it has changed.
    changes: u64,
}

#[derive(Debug)]
pub struct Entry {
    /// The session it is of; none for what the client itself shows.
    session: Option<SessionId>,
    /// The title of that session when it is a subagent.
    pub of: Option<String>,
    pub kind: Kind,
    /// As it was written, but for what a terminal would take for more than text.
    pub text: String,
    /// It is another one each time the entry changes, and of no other entry there ever was here.
    pub revision: u64,
}

#[derive(Debug, PartialEq)]
pub enum Kind {
    /// The agent's name, and the servers it is given.
    Opening(Vec<String>),
    /// What was said, in the message with this id when it has one.
    Said(Speaker, Option<MessageId>),
    Tool(Box<ToolCall>),
    /// What one session told another, and which other: "from" it or "to" it.
    Message(MessageId, String),
    /// Something the person is to know, which the agent does not say itself.
    Notice(Level),
    Error,
}

impl Transcript {
    /// Leaves all there is, and starts with the agent called `name` that is given `servers`.
    pub fn begin(&mut self, name: &str, servers: Vec<String>) {
        self.entries.clear();
        self.live.clear();
        self.push(Kind::Opening(servers), name.to_owned());
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The sessions that have said or done anything in it.
    pub fn sessions(&self) -> impl Iterator<Item = &SessionId> {
        self.entries.iter().filter_map(|entry| entry.session.as_ref())
    }

    /// Takes in what was said to the agent, `of` somebody else than the person here where it was not
    /// theirs.
    pub fn person(&mut self, said: &str, of: Option<&str>) {
        self.push(Kind::Said(Speaker::Person, None), text::clean(said));
        if let Some(entry) = self.entries.last_mut() {
            entry.of = of.map(str::to_owned);
        }
    }

    /// The tool call that is the entry at `at`.
    pub fn call(&self, at: usize) -> Option<&ToolCall> {
        match &self.entries.get(at)?.kind {
            Kind::Tool(call) => Some(call),
            _ => None,
        }
    }

    /// The person has said something in it.
    pub fn is_begun(&self) -> bool {
        self.entries.iter().any(|entry| matches!(entry.kind, Kind::Said(Speaker::Person, _)))
    }

    pub fn error(&mut self, error: &str) {
        self.push(Kind::Error, text::clean(error));
    }

    /// Takes in an update of `session`, which is `within` itself or one of its subagents.
    pub fn apply(&mut self, session: &SessionId, within: &Session, update: &Update) {
        let of = within.title_of(session);
        match update {
            // In an open session it is an echo of what the person said here.
            Update::Said { by: Speaker::Person, .. } if within.is_open() => {}
            Update::Said { by, message, text } => {
                let kind = Kind::Said(*by, message.clone());
                self.said(session, of, kind).text.push_str(&text::clean(text));
            }
            Update::Notice(level, text) => {
                self.entry(None, session, of, Kind::Notice(*level)).text = text::clean(text);
            }
            Update::ServerFailed { server, why } => {
                self.entry(None, session, of, Kind::Notice(Level::Warning)).text =
                    text::clean(&format!("Server {server}: {why}"));
            }
            Update::Tool(call) => {
                let at = self.place_of(session, &call.id);
                let index = at.unwrap_or(self.entries.len());
                if within.is_open() && call.status == ToolStatus::UnderWay {
                    self.live.insert(index);
                } else {
                    self.live.remove(&index);
                }
                *self.known(at, session, of, &call.id) = call.clone();
            }
            Update::ToolChanged(id, change) => {
                let at = self.changing(session, id, change);
                self.known(at, session, of, id).update(change.clone());
            }
            Update::Subagent { session, doing: Some(Doing::Ended(_)), .. } => self.end_calls(session),
            Update::Message { id, from, to, text } => {
                let between = match (from, to) {
                    (Some(from), Some(to)) if from == session => Some(format!("to {}", name(within, to))),
                    (Some(from), _) if from != session => Some(format!("from {}", name(within, from))),
                    _ => None,
                };
                let entry = self.message(session, of, id);
                if let (Kind::Message(_, known), Some(between)) = (&mut entry.kind, between) {
                    *known = between;
                }
                if let Some(text) = text {
                    entry.text = text::clean(text);
                }
            }
            Update::MessageMore(id, text) => self.message(session, of, id).text.push_str(&text::clean(text)),
            _ => {}
        }
    }

    /// Calls of a subagent may outlast the main turn.
    pub(crate) fn end_calls(&mut self, session: &SessionId) {
        self.live.retain(|at| self.entries[*at].session.as_ref() != Some(session));
    }

    /// The agent can give a call's status in a notification or in the permission request itself.
    fn changing(&mut self, session: &SessionId, id: &CallId, change: &ToolChange) -> Option<usize> {
        let at = self.place_of(session, id)?;
        if change.ends_call() {
            self.live.remove(&at);
        }
        Some(at)
    }

    /// A reused id must not lend a question an old call's name, server or input.
    pub fn ask(&mut self, session: &SessionId, within: &Session, id: &CallId, change: ToolChange) -> String {
        let at = self.changing(session, id, &change).filter(|at| self.live.contains(at));
        let call = self.known(at, session, within.title_of(session), id);
        call.update(change);
        text::line(&call.title)
    }

    /// Where the tool call `id` of `session` is among the entries.
    pub fn place_of(&self, session: &SessionId, id: &CallId) -> Option<usize> {
        self.position(session, |kind| matches!(kind, Kind::Tool(call) if call.id == *id))
    }

    fn revision(&mut self) -> u64 {
        self.changes += 1;
        self.changes
    }

    fn push(&mut self, kind: Kind, text: String) {
        let revision = self.revision();
        self.entries.push(Entry { session: None, of: None, kind, text, revision });
    }

    /// What `session` was saying, whatever others said meanwhile or it was noticed, or something new.
    fn said(&mut self, session: &SessionId, of: Option<&str>, kind: Kind) -> &mut Entry {
        let is_last = |entry: &Entry| match entry.kind {
            Kind::Notice(_) => false,
            Kind::Said(Speaker::Person, _) => true,
            _ => entry.session.as_ref() == Some(session),
        };
        let last = self.entries.iter().rposition(is_last).filter(|at| self.entries[*at].kind == kind);
        self.entry(last, session, of, kind)
    }

    /// The entry `at`, to be changed, or a new one of `kind`.
    fn entry(&mut self, at: Option<usize>, session: &SessionId, of: Option<&str>, kind: Kind) -> &mut Entry {
        let at = at.unwrap_or_else(|| {
            self.push(kind, String::new());
            self.entries.len() - 1
        });
        let revision = self.revision();
        let entry = &mut self.entries[at];
        entry.session = Some(session.clone());
        entry.of = of.map(str::to_owned);
        entry.revision = revision;
        entry
    }

    fn position(&self, session: &SessionId, is_it: impl Fn(&Kind) -> bool) -> Option<usize> {
        self.entries.iter().rposition(|entry| entry.session.as_ref() == Some(session) && is_it(&entry.kind))
    }

    fn known(&mut self, at: Option<usize>, session: &SessionId, of: Option<&str>, id: &CallId) -> &mut ToolCall {
        let new = Kind::Tool(Box::new(ToolCall::unknown(id.clone())));
        match &mut self.entry(at, session, of, new).kind {
            Kind::Tool(call) => call,
            _ => unreachable!("it is found by being a tool call, or made as one"),
        }
    }

    fn message(&mut self, session: &SessionId, of: Option<&str>, id: &MessageId) -> &mut Entry {
        let at = self.position(session, |kind| matches!(kind, Kind::Message(known, _) if known == id));
        self.entry(at, session, of, Kind::Message(id.clone(), "from another session".to_owned()))
    }
}

fn name<'a>(within: &'a Session, session: &SessionId) -> &'a str {
    within.title_of(session).unwrap_or("the main agent")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What each entry says after whom it is of, and when it is a message between whom.
    fn shown(transcript: &Transcript) -> Vec<String> {
        let entries = transcript.entries.iter().map(|entry| {
            let of = entry.of.as_ref().map(|of| format!("[{of}] ")).unwrap_or_default();
            match &entry.kind {
                Kind::Tool(call) => format!("{of}{}", call.title),
                Kind::Message(_, between) => format!("{of}{between}: {}", entry.text),
                _ => format!("{of}{}", entry.text),
            }
        });
        entries.collect()
    }

    fn say(transcript: &mut Transcript, within: &Session, of: &str, text: &str) {
        let update = Update::Said { by: Speaker::Agent, message: None, text: text.to_owned() };
        transcript.apply(&of.into(), within, &update);
    }

    fn opened() -> Session {
        let mut session = Session::new(None);
        session.opened("root".into());
        session
    }

    #[test]
    fn a_stream_is_one_entry_and_a_tool_is_updated_in_place() {
        let (mut transcript, session) = (Transcript::default(), Session::new(None));
        for text in ["Hel", "lo\x1b[31m"] {
            say(&mut transcript, &session, "s", text);
        }
        let call = ToolCall { title: "ls".to_owned(), ..ToolCall::unknown("1".into()) };
        transcript.apply(&"s".into(), &session, &Update::Tool(call));
        assert_eq!(shown(&transcript), ["Hello[31m", "ls"]);
        let before: Vec<u64> = transcript.entries().iter().map(|entry| entry.revision).collect();

        let change = ToolChange { title: Some("ls -l".to_owned()), ..ToolChange::default() };
        transcript.apply(&"s".into(), &session, &Update::ToolChanged("1".into(), change));
        assert_eq!(shown(&transcript), ["Hello[31m", "ls -l"]);
        let after: Vec<u64> = transcript.entries().iter().map(|entry| entry.revision).collect();
        assert_eq!((after[0], after[1] > before[1]), (before[0], true), "only what changed is another");
        transcript.begin("agent", Vec::new());
        assert!(transcript.entries()[0].revision > after[1], "a new conversation is not taken for the one before");
    }

    #[test]
    fn sessions_that_speak_at_once_are_not_mixed_up() {
        let (mut transcript, session) = (Transcript::default(), opened());
        for (of, text) in [("root", "Two "), ("a", "First "), ("b", "Second "), ("a", "one"), ("root", "of them")] {
            say(&mut transcript, &session, of, text);
        }
        let first = ["Two of them", "[another session] First one", "[another session] Second "];
        assert_eq!(shown(&transcript), first);
        transcript.person("Go on", None);
        say(&mut transcript, &session, "root", "Fine");
        assert_eq!(shown(&transcript)[3..], ["Go on", "Fine"], "a new turn is a new entry");
    }

    #[test]
    fn a_notice_does_not_come_between_the_parts_of_a_message() {
        let (mut transcript, session) = (Transcript::default(), opened());
        say(&mut transcript, &session, "root", "It is ");
        for text in ["Slow", "Slower"] {
            transcript.apply(&"root".into(), &session, &Update::Notice(Level::Warning, text.to_owned()));
        }
        say(&mut transcript, &session, "root", "mended");
        assert_eq!(shown(&transcript), ["It is mended", "Slow", "Slower"]);
    }

    #[test]
    fn what_one_session_tells_another_names_both() {
        let (mut transcript, mut session) = (Transcript::default(), opened());
        let child = Update::Subagent { session: "child".into(), title: Some("Tester".to_owned()), doing: None };
        session.apply(&"root".into(), &child);

        transcript.apply(&"child".into(), &session, &Update::MessageMore("m".into(), "Run them".to_owned()));
        assert_eq!(shown(&transcript), ["[Tester] from another session: Run them"]);
        let sender = Update::Message { id: "m".into(), from: Some("root".into()), to: None, text: None };
        transcript.apply(&"child".into(), &session, &sender);
        assert_eq!(shown(&transcript), ["[Tester] from the main agent: Run them"]);

        let text = Some("And again".to_owned());
        let sent = Update::Message { id: "n".into(), from: Some("root".into()), to: Some("child".into()), text };
        transcript.apply(&"root".into(), &session, &sent);
        assert_eq!(shown(&transcript)[1..], ["to Tester: And again"]);
    }
}
