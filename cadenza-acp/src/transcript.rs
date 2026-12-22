//! The conversation as it is shown.

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema::{
    ContentChunk, MessageId, SessionId, SessionMessage, SessionUpdate, ToolCall, ToolCallId, ToolCallUpdate,
};
use ratatui::style::{Style, Stylize as _};
use ratatui::text::Line;

use crate::layout::{self, Row};
use crate::session::Session;
use crate::{markdown, text, theme, tool};

const KEYS: &str = "/ commands · esc stop · ctrl+c clear/exit · ctrl+o expand · shift+tab effort";

#[derive(Debug)]
pub struct Transcript {
    entries: Vec<Entry>,
    /// Tool calls show all there is of them.
    expanded: bool,
    /// Links have their addresses written after them.
    spelled_out: bool,
    /// The tool call the person is being asked about, which is shown with the question instead.
    asked: Option<(SessionId, ToolCallId)>,
}

#[derive(Debug)]
struct Entry {
    /// The session it is of; none for what the client itself shows.
    session: Option<SessionId>,
    /// The title of that session when it is a subagent.
    of: Option<String>,
    kind: Kind,
    text: String,
    /// How it was last laid out, and how wide.
    laid: Option<(u16, Vec<Row>)>,
}

#[derive(Debug, PartialEq)]
enum Kind {
    /// The agent's name, the keys there are, and the servers it is given.
    Opening(Vec<String>),
    /// What was said, in the message with this id when it has one.
    Person(Option<MessageId>),
    Agent(Option<MessageId>),
    Thought(Option<MessageId>),
    Tool(Box<ToolCall>),
    /// What one session told another, and which other: "from" it or "to" it.
    Message(MessageId, String),
    Error,
}

impl Transcript {
    /// Of a session with the agent called `name` that is given `servers`, for a terminal where links
    /// are followed or not.
    pub fn new(name: &str, servers: Vec<String>, are_followed: bool) -> Self {
        let mut transcript = Self { entries: Vec::new(), expanded: false, spelled_out: !are_followed, asked: None };
        transcript.push(Kind::Opening(servers), name.to_owned());
        transcript
    }

    pub fn person(&mut self, said: &str) {
        self.push(Kind::Person(None), text::block(said));
    }

    /// The person has said something in it.
    pub fn is_begun(&self) -> bool {
        self.entries.iter().any(|entry| matches!(entry.kind, Kind::Person(_)))
    }

    pub fn error(&mut self, error: &str) {
        self.push(Kind::Error, text::block(error));
    }

    /// Shows an update of `session`, which is `within` itself or one of its subagents.
    pub fn apply(&mut self, session: &SessionId, within: &Session, update: &SessionUpdate) {
        let of = within.title_of(session);
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => self.stream(session, of, Kind::Agent, chunk),
            SessionUpdate::AgentThoughtChunk(chunk) => self.stream(session, of, Kind::Thought, chunk),
            // In an open session it is an echo of what the person said here.
            SessionUpdate::UserMessageChunk(chunk) if !within.is_open() => {
                self.stream(session, of, Kind::Person, chunk);
            }
            SessionUpdate::ToolCall(call) => *self.call(session, of, &call.tool_call_id) = call.clone(),
            SessionUpdate::ToolCallUpdate(call) => {
                self.call(session, of, &call.tool_call_id).update(call.fields.clone());
            }
            SessionUpdate::SessionMessage(message) => self.message(session, within, message),
            SessionUpdate::SessionMessageChunk(chunk) => {
                let entry = self.message_entry(session, of, &chunk.message_id);
                entry.text.push_str(&text::content(&chunk.content));
            }
            _ => {}
        }
    }

    /// Takes in what a question says of a tool call: it may be no more than which one it is. Gives
    /// its title.
    pub fn ask(&mut self, session: &SessionId, within: &Session, asked: ToolCallUpdate) -> String {
        let call = self.call(session, within.title_of(session), &asked.tool_call_id);
        call.update(asked.fields);
        text::line(&call.title)
    }

    /// Leaves the call the person is being asked about to the question.
    pub fn leave_out(&mut self, asked: Option<(SessionId, ToolCallId)>) {
        self.asked = asked;
    }

    /// The call as it is shown with the question about it.
    pub fn asked(&self, session: &SessionId, id: &ToolCallId) -> Vec<Line<'static>> {
        let is_it = |kind: &Kind| matches!(kind, Kind::Tool(call) if call.tool_call_id == *id);
        match self.position(session, is_it).map(|at| &self.entries[at].kind) {
            Some(Kind::Tool(call)) => tool::asked(call, self.expanded),
            _ => Vec::new(),
        }
    }

    /// Shows all there is of the tool calls, or again only what tells most.
    pub fn expand(&mut self) {
        self.expanded = !self.expanded;
        self.entries.iter_mut().for_each(|entry| entry.laid = None);
    }

    /// Every row of it at `width`. Only what changed since is laid out again.
    pub fn rows(&mut self, width: u16) -> impl DoubleEndedIterator<Item = &Row> {
        for entry in &mut self.entries {
            if entry.laid.as_ref().is_none_or(|(laid, _)| *laid != width) {
                entry.laid = Some((width, entry.lay(width, self.expanded, self.spelled_out)));
            }
        }
        let is_shown = |entry: &&Entry| match (&entry.kind, &self.asked) {
            (Kind::Tool(call), Some((session, id))) => {
                entry.session.as_ref() != Some(session) || call.tool_call_id != *id
            }
            _ => true,
        };
        self.entries.iter().filter(is_shown).filter_map(|entry| entry.laid.as_ref()).flat_map(|(_, rows)| rows)
    }

    fn push(&mut self, kind: Kind, text: String) {
        self.entries.push(Entry { session: None, of: None, kind, text, laid: None });
    }

    /// Goes on with what `session` was saying, whatever others said meanwhile, or starts anew.
    fn stream(
        &mut self,
        session: &SessionId,
        of: Option<&str>,
        kind: fn(Option<MessageId>) -> Kind,
        chunk: &ContentChunk,
    ) {
        let kind = kind(chunk.message_id.clone());
        let is_last = |entry: &Entry| entry.session.as_ref() == Some(session) || matches!(entry.kind, Kind::Person(_));
        let last = self.entries.iter().rposition(is_last).filter(|at| self.entries[*at].kind == kind);
        self.entry(last, session, of, kind).text.push_str(&text::content(&chunk.content));
    }

    /// The entry `at`, to be changed, or a new one of `kind`.
    fn entry(&mut self, at: Option<usize>, session: &SessionId, of: Option<&str>, kind: Kind) -> &mut Entry {
        let at = at.unwrap_or_else(|| {
            self.push(kind, String::new());
            self.entries.len() - 1
        });
        let entry = &mut self.entries[at];
        entry.session = Some(session.clone());
        entry.of = of.map(str::to_owned);
        entry.laid = None;
        entry
    }

    fn position(&self, session: &SessionId, is_it: impl Fn(&Kind) -> bool) -> Option<usize> {
        self.entries.iter().rposition(|entry| entry.session.as_ref() == Some(session) && is_it(&entry.kind))
    }

    fn call(&mut self, session: &SessionId, of: Option<&str>, id: &ToolCallId) -> &mut ToolCall {
        let at = self.position(session, |kind| matches!(kind, Kind::Tool(call) if call.tool_call_id == *id));
        let new = Kind::Tool(Box::new(ToolCall::new(id.clone(), "tool call")));
        match &mut self.entry(at, session, of, new).kind {
            Kind::Tool(call) => call,
            _ => unreachable!("it is found by being a tool call, or made as one"),
        }
    }

    fn message_entry(&mut self, session: &SessionId, of: Option<&str>, id: &MessageId) -> &mut Entry {
        let at = self.position(session, |kind| matches!(kind, Kind::Message(known, _) if known == id));
        self.entry(at, session, of, Kind::Message(id.clone(), "from another session".to_owned()))
    }

    fn message(&mut self, session: &SessionId, within: &Session, message: &SessionMessage) {
        let name = |id: &SessionId| within.title_of(id).unwrap_or("the main agent").to_owned();
        let between = match (&message.sender_session_id, &message.recipient_session_id) {
            (MaybeUndefined::Value(from), MaybeUndefined::Value(to)) if from == session => {
                Some(format!("to {}", name(to)))
            }
            (MaybeUndefined::Value(from), _) if from != session => Some(format!("from {}", name(from))),
            _ => None,
        };
        let entry = self.message_entry(session, within.title_of(session), &message.message_id);
        if let (Kind::Message(_, known), Some(between)) = (&mut entry.kind, between) {
            *known = between;
        }
        match &message.content {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Null => entry.text.clear(),
            MaybeUndefined::Value(content) => entry.text = content.iter().map(text::content).collect(),
        }
    }
}

impl Entry {
    fn lay(&self, width: u16, expanded: bool, spelled_out: bool) -> Vec<Row> {
        let written = |style: Style| -> Vec<Row> {
            self.text.trim_matches('\n').lines().map(|line| Line::from(line.to_owned()).style(style).into()).collect()
        };
        let markdown = |style: Style| markdown::rows(&self.text, style, layout::inner(width), spelled_out);
        let mut background = None;
        let mut rows = match &self.kind {
            Kind::Opening(servers) => {
                let name = format!(" · {}", self.text).fg(theme::DIM);
                let mut rows: Vec<Row> =
                    vec![Line::from(vec!["cadenza".fg(theme::ACCENT).bold(), name]).into(), KEYS.fg(theme::DIM).into()];
                if !servers.is_empty() {
                    rows.push(format!("mcp · {}", servers.join(", ")).fg(theme::DIM).into());
                }
                rows
            }
            Kind::Person(_) => {
                background = Some(theme::PERSON_BG);
                written(Style::new().fg(theme::TEXT))
            }
            Kind::Agent(_) => markdown(Style::new()),
            Kind::Thought(_) => markdown(Style::new().fg(theme::DIM).italic()),
            Kind::Tool(call) => {
                background = Some(tool::background(call));
                tool::lines(call, expanded).into_iter().map(Row::from).collect()
            }
            Kind::Message(_, between) => {
                let mut rows = markdown(Style::new().fg(theme::DIM));
                rows.insert(0, between.clone().fg(theme::ACCENT).into());
                rows
            }
            Kind::Error => written(Style::new().fg(theme::ERROR)),
        };
        if let (Some(of), Some(first)) = (&self.of, rows.first_mut()) {
            *first = std::mem::take(first).after(format!("[{of}] ").fg(theme::ACCENT));
        }
        let mut laid = match background {
            Some(background) => layout::block(&rows, width, background),
            None => layout::inset(&rows, width),
        };
        laid.push(Row::default());
        laid
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// One without its opening.
    fn empty() -> Transcript {
        Transcript { entries: Vec::new(), expanded: false, spelled_out: false, asked: None }
    }

    /// Its lines, without the empty ones and the space around the others.
    fn shown(transcript: &mut Transcript, width: u16) -> Vec<String> {
        let lines = transcript.rows(width).map(|row| row.line.to_string().trim().to_owned());
        lines.filter(|line| !line.is_empty()).collect()
    }

    fn send(transcript: &mut Transcript, within: &Session, session: &str, update: Value) {
        transcript.apply(&SessionId::new(session), within, &serde_json::from_value(update).unwrap());
    }

    #[test]
    fn a_stream_is_one_entry_and_a_tool_is_updated_in_place() {
        let (mut transcript, session) = (empty(), Session::new(None));
        for text in ["Hel", "lo\x1b[31m"] {
            let chunk = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}});
            send(&mut transcript, &session, "s", chunk);
        }
        send(&mut transcript, &session, "s", json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "ls"}));
        assert_eq!(shown(&mut transcript, 100), ["Hello[31m", "ls"]);
        let written = json!([{"type": "content", "content": {"type": "text", "text": "a.txt"}}]);
        let update = json!({"sessionUpdate": "tool_call_update", "toolCallId": "1", "content": written});
        send(&mut transcript, &session, "s", update);
        assert_eq!(shown(&mut transcript, 100), ["Hello[31m", "ls", "a.txt"]);
    }

    #[test]
    fn sessions_that_speak_at_once_are_not_mixed_up() {
        let (mut transcript, mut session) = (empty(), Session::new(None));
        session.opened("root".into());
        let mut say = |of: &str, text: &str| {
            let chunk = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}});
            send(&mut transcript, &session, of, chunk);
        };
        for (of, text) in [("root", "Two "), ("a", "First "), ("b", "Second "), ("a", "one"), ("root", "of them")] {
            say(of, text);
        }
        let first = ["Two of them", "[another session] First one", "[another session] Second"];
        assert_eq!(shown(&mut transcript, 100), first);
        transcript.person("Go on");
        let chunk = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Fine"}});
        send(&mut transcript, &session, "root", chunk);
        assert_eq!(shown(&mut transcript, 100)[3..], ["Go on", "Fine"], "a new turn is a new entry");
    }

    #[test]
    fn it_is_laid_out_again_when_the_width_changes() {
        let mut transcript = empty();
        transcript.person("one two three and a word");
        assert_eq!(shown(&mut transcript, 100), ["one two three and a word"]);
        assert_eq!(shown(&mut transcript, 12), ["one two", "three and", "a word"]);
    }

    #[test]
    fn what_one_session_tells_another_names_both() {
        let (mut transcript, mut session) = (empty(), Session::new(None));
        session.opened("root".into());
        let child = json!({"sessionUpdate": "subagent_update", "sessionId": "child", "title": "Tester"});
        session.apply(&"root".into(), &serde_json::from_value(child).unwrap());

        let chunk = json!({"sessionUpdate": "session_message_chunk", "messageId": "m",
            "content": {"type": "text", "text": "Run them"}});
        send(&mut transcript, &session, "child", chunk);
        assert_eq!(shown(&mut transcript, 100), ["[Tester] from another session", "Run them"]);
        let sender = json!({"sessionUpdate": "session_message", "messageId": "m", "senderSessionId": "root"});
        send(&mut transcript, &session, "child", sender);
        assert_eq!(shown(&mut transcript, 100), ["[Tester] from the main agent", "Run them"]);

        let sent = json!({"sessionUpdate": "session_message", "messageId": "n", "senderSessionId": "root",
            "recipientSessionId": "child", "content": [{"type": "text", "text": "And again"}]});
        send(&mut transcript, &session, "root", sent);
        assert_eq!(shown(&mut transcript, 100)[2..], ["to Tester", "And again"]);
    }
}
