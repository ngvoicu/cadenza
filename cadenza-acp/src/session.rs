//! What the session and its subagents are doing, and the records that say so.
//!
//! This is the one source of the status. It follows the turn, what the agent asks for and what it
//! reports of its subagents; what a message of the agent says never changes it.

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema::{
    ContentBlock, ContentChunk, IdleStopReason, PlanEntry, PlanEntryStatus, SessionId, SessionUpdate, StateUpdate,
    StopReason, SubagentUpdate, ToolCallId, ToolCallStatus,
};

use crate::status::reporter::Records;
use crate::status::{Id, Kind, Msg, Percent, Report, State, Title};
use crate::{markdown, text};

/// How many records beneath the root one are held. A terminal keeps 64 at least, and past its cap
/// it drops the one that is oldest, which may well be the root's.
const MAX_CHILDREN: usize = 63;

/// The session the person talks to, and the subagents beneath it.
#[derive(Debug)]
pub struct Session {
    root: Work,
    /// Its id, once it is known.
    id: Option<SessionId>,
    is_open: bool,
    children: Vec<Child>,
    /// The agent is gone: nothing the person does here brings the session back.
    lost: bool,
}

#[derive(Debug)]
struct Child {
    session: SessionId,
    /// None beyond the depth an id may have.
    record: Option<Id>,
    title: Option<String>,
    work: Work,
}

#[derive(Debug, Default)]
struct Work {
    phase: Phase,
    tools: Vec<(ToolCallId, String)>,
    plan: Vec<PlanEntry>,
    reply: Headline,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Phase {
    /// Nothing is known to be true of it: it has no record.
    #[default]
    Unknown,
    Idle,
    Working,
    /// The agent says it waits for the person, and has not said what for.
    Waiting,
    Done(String),
    Failed(String),
}

/// Something the agent waits for the person to answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    /// The agent's request it is about; none for signing in.
    pub id: Option<u64>,
    /// The session that asks; none before there is one.
    pub session: Option<SessionId>,
    pub kind: Kind,
    pub line: String,
}

/// The first line of the last thing the agent said, which is what a finished turn is shown by.
#[derive(Debug, Default)]
struct Headline {
    line: String,
    whole: bool,
}

impl Session {
    /// One that is yet to be opened, with its id when it was opened before.
    pub fn new(id: Option<SessionId>) -> Self {
        Self { root: Work::default(), id, is_open: false, children: Vec::new(), lost: false }
    }

    pub fn id(&self) -> Option<&SessionId> {
        self.id.as_ref()
    }

    /// It is open and at rest.
    pub fn opened(&mut self, id: SessionId) {
        (self.id, self.is_open) = (Some(id), true);
        self.root.phase = Phase::Idle;
    }

    pub fn not_opened(&mut self, error: String) {
        self.root.end(Ending::Failed(error));
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// It is neither open yet nor known not to be.
    pub fn is_opening(&self) -> bool {
        !self.is_open && !self.root.is_finished()
    }

    pub fn turn_began(&mut self) {
        self.root = Work { phase: Phase::Working, ..Work::default() };
    }

    pub fn turn_ended(&mut self, reason: StopReason) {
        self.root.end(Ending::from(reason));
    }

    pub fn turn_failed(&mut self, error: String) {
        self.root.end(Ending::Failed(error));
    }

    /// The turn never ran: the agent wants the person to sign in first.
    pub fn turn_refused(&mut self) {
        self.root.end(Ending::Cancelled);
    }

    /// The agent is gone, and its subagents with it.
    pub fn lost(&mut self, error: String) {
        (self.lost, self.is_open) = (true, false);
        self.root.end(Ending::Failed(error));
        self.children.clear();
    }

    pub fn is_working(&self) -> bool {
        self.root.phase == Phase::Working
    }

    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// The title of the subagent `session` is, or none for the session itself. Not every agent
    /// announces its subagents.
    pub fn title_of(&self, session: &SessionId) -> Option<&str> {
        match self.child(session) {
            Some(child) => Some(child.title.as_deref().unwrap_or("subagent")),
            None => self.id.as_ref().filter(|id| *id != session).map(|_| "another session"),
        }
    }

    pub fn apply(&mut self, session: &SessionId, update: &SessionUpdate) {
        if let SessionUpdate::SubagentUpdate(update) = update {
            self.subagent(session, update);
        } else if let Some(child) = self.children.iter_mut().find(|child| child.session == *session) {
            child.work.apply(update);
        } else if self.id.as_ref() == Some(session) {
            self.root.apply(update);
        }
    }

    /// The person has seen what finished: the session is at rest, and its finished subagents have
    /// nothing more to say.
    pub fn seen(&mut self) {
        if self.is_open && self.root.is_finished() {
            self.root.phase = Phase::Idle;
        }
        for child in self.children.iter_mut().filter(|child| child.work.is_finished()) {
            child.work.phase = Phase::Unknown;
        }
    }

    /// What the terminal is to hold, with `waits` for the person, the one shown to them first.
    pub fn records(&self, waits: &[&Wait]) -> Records {
        let mut children: Vec<(&Child, Report)> = self
            .children
            .iter()
            .filter_map(|child| {
                let waits = waits.iter().filter(|wait| wait.session.as_ref() == Some(&child.session));
                let title = Title::new(child.title.as_deref().unwrap_or("subagent"));
                Some((child, child.work.report(waits, title)?))
            })
            .collect();
        let mut over = children.len().saturating_sub(MAX_CHILDREN);
        children.retain(|(child, _)| {
            let dropped = over > 0 && child.work.is_finished();
            over -= usize::from(dropped);
            !dropped
        });

        let own = waits.iter().filter(|wait| wait.session.as_ref().is_none_or(|session| self.child(session).is_none()));
        let root = self.root.report(own, None).map(|report| (None, report));
        let beneath = children.into_iter().filter_map(|(child, report)| Some((Some(child.record.clone()?), report)));
        root.into_iter().chain(beneath).collect()
    }

    fn child(&self, session: &SessionId) -> Option<&Child> {
        self.children.iter().find(|child| child.session == *session)
    }

    fn subagent(&mut self, parent: &SessionId, update: &SubagentUpdate) {
        let at = self.children.iter().position(|child| child.session == update.session_id).unwrap_or_else(|| {
            // Its own number, not the agent's id: that may hold what a record's id may not.
            let segment = format!("agent-{}", self.children.len() + 1);
            let record = match self.child(parent) {
                Some(parent) => parent.record.as_ref().and_then(|parent| Id::beneath(Some(parent), &segment)),
                None => Id::beneath(None, &segment),
            };
            let session = update.session_id.clone();
            self.children.push(Child { session, record, title: None, work: Work::default() });
            self.children.len() - 1
        });
        let child = &mut self.children[at];
        match &update.title {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Null => child.title = None,
            MaybeUndefined::Value(title) => child.title = Some(text::line(title)),
        }
        match &update.state {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Null => child.work.phase = Phase::Unknown,
            MaybeUndefined::Value(state) => child.work.follow(state),
        }
    }
}

impl Work {
    /// Goes to the state the agent reports of a subagent.
    fn follow(&mut self, state: &StateUpdate) {
        match state {
            StateUpdate::Running(_) if matches!(self.phase, Phase::Working | Phase::Waiting) => {
                self.phase = Phase::Working;
            }
            StateUpdate::Running(_) => *self = Self { phase: Phase::Working, ..Self::default() },
            StateUpdate::RequiresAction(_) => self.phase = Phase::Waiting,
            StateUpdate::Idle(idle) => self.end(idle.stop_reason.as_ref().map_or(Ending::Unsaid, Ending::from)),
            // Not even that it goes on: what was known of it is not to be shown as true.
            _ => self.phase = Phase::Unknown,
        }
    }

    fn apply(&mut self, update: &SessionUpdate) {
        match update {
            SessionUpdate::AgentMessageChunk(ContentChunk { content: ContentBlock::Text(content), .. }) => {
                self.reply.push(&content.text);
            }
            SessionUpdate::ToolCall(call) => {
                self.reply = Headline::default();
                self.tool(&call.tool_call_id, Some(&call.title), Some(call.status));
            }
            SessionUpdate::ToolCallUpdate(call) => {
                self.tool(&call.tool_call_id, call.fields.title.as_deref(), call.fields.status);
            }
            SessionUpdate::Plan(plan) => self.plan.clone_from(&plan.entries),
            _ => {}
        }
    }

    fn tool(&mut self, id: &ToolCallId, title: Option<&str>, status: Option<ToolCallStatus>) {
        if matches!(status, Some(ToolCallStatus::Completed | ToolCallStatus::Failed)) {
            self.tools.retain(|(known, _)| known != id);
        } else if let Some(title) = title {
            match self.tools.iter_mut().find(|(known, _)| known == id) {
                Some((_, known)) => title.clone_into(known),
                None => self.tools.push((id.clone(), title.to_owned())),
            }
        }
    }

    fn end(&mut self, ending: Ending) {
        self.phase = match ending {
            Ending::Finished => Phase::Done(markdown::plain(&std::mem::take(&mut self.reply).line)),
            Ending::Cancelled => Phase::Idle,
            Ending::Unsaid => Phase::Unknown,
            Ending::Failed(why) => Phase::Failed(why),
        };
        self.tools.clear();
        self.plan.clear();
    }

    fn is_finished(&self) -> bool {
        matches!(self.phase, Phase::Done(_) | Phase::Failed(_))
    }

    /// What it is at: the step of its plan, or the tool it started last.
    fn doing(&self) -> Option<&str> {
        let step = self.plan.iter().find(|entry| entry.status == PlanEntryStatus::InProgress);
        step.map(|entry| entry.content.as_str()).or_else(|| self.tools.last().map(|(_, title)| title.as_str()))
    }

    fn progress(&self) -> Option<Percent> {
        let done = self.plan.iter().filter(|entry| entry.status == PlanEntryStatus::Completed).count();
        Percent::of(done, self.plan.len())
    }

    /// Its record, blocked while something of its own waits for the person whatever else it does.
    fn report<'a>(&self, mut waits: impl Iterator<Item = &'a &'a Wait>, title: Option<Title>) -> Option<Report> {
        let progress = self.progress();
        let first = waits.next();
        let (state, line) = if let Some(first) = first {
            (State::Blocked { kind: Some(first.kind), progress }, first.line.clone())
        } else {
            match &self.phase {
                Phase::Unknown => return None,
                Phase::Idle => (State::Idle, String::new()),
                Phase::Working => (State::Working { progress }, self.doing().unwrap_or_default().to_owned()),
                Phase::Waiting => {
                    (State::Blocked { kind: None, progress }, self.doing().unwrap_or_default().to_owned())
                }
                Phase::Done(line) => (State::Done, line.clone()),
                Phase::Failed(why) => (State::Error, why.clone()),
            }
        };
        Some(Report { state, title, msg: Msg::new(&line), wait: first.and_then(|wait| wait.id) })
    }
}

/// How work came to its end.
enum Ending {
    Finished,
    Cancelled,
    /// It stopped, and why was not said: no success to show.
    Unsaid,
    Failed(String),
}

const TOKEN_LIMIT: &str = "Stopped at the token limit";
const REQUEST_LIMIT: &str = "Stopped at the limit of requests in a turn";
const REFUSED: &str = "The agent refused to go on";

impl From<StopReason> for Ending {
    fn from(reason: StopReason) -> Self {
        match reason {
            StopReason::EndTurn => Self::Finished,
            StopReason::Cancelled => Self::Cancelled,
            StopReason::MaxTokens => Self::Failed(TOKEN_LIMIT.to_owned()),
            StopReason::MaxTurnRequests => Self::Failed(REQUEST_LIMIT.to_owned()),
            StopReason::Refusal => Self::Failed(REFUSED.to_owned()),
            _ => Self::Unsaid,
        }
    }
}

impl From<&IdleStopReason> for Ending {
    fn from(reason: &IdleStopReason) -> Self {
        match reason {
            IdleStopReason::EndTurn => Self::Finished,
            // A subagent that was cancelled waits for no instruction of the person's.
            IdleStopReason::Cancelled => Self::Unsaid,
            IdleStopReason::MaxTokens => Self::Failed(TOKEN_LIMIT.to_owned()),
            IdleStopReason::MaxTurnRequests => Self::Failed(REQUEST_LIMIT.to_owned()),
            IdleStopReason::Refusal => Self::Failed(REFUSED.to_owned()),
            IdleStopReason::Error(stop) => {
                Self::Failed(stop.error.as_ref().map(|error| error.message.clone()).unwrap_or_default())
            }
            _ => Self::Unsaid,
        }
    }
}

impl Headline {
    const MAX_BYTES: usize = 200;

    fn push(&mut self, piece: &str) {
        for part in piece.split_inclusive('\n') {
            if self.whole {
                return;
            }
            self.line.push_str(part);
            self.whole =
                !text::line(&self.line).is_empty() && (part.ends_with('\n') || self.line.len() > Self::MAX_BYTES);
        }
        if self.whole {
            self.line = text::cut(&text::line(&self.line), Self::MAX_BYTES);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const IDLE: State = State::Idle;
    const WORKING: State = State::Working { progress: None };

    fn session() -> Session {
        let mut session = Session::new(None);
        session.opened("root".into());
        session
    }

    /// An update as an agent sends it.
    fn send(session: &mut Session, of: &str, update: Value) {
        session.apply(&SessionId::new(of), &serde_json::from_value(update).expect("an update"));
    }

    fn subagent(session: &mut Session, parent: &str, id: &str, state: Value) {
        send(
            session,
            parent,
            json!({"sessionUpdate": "subagent_update", "sessionId": id, "title": id, "state": state}),
        );
    }

    fn say(session: &mut Session, text: &str) {
        let content = json!({"type": "text", "text": text});
        send(session, "root", json!({"sessionUpdate": "agent_message_chunk", "content": content}));
    }

    fn wait(session: &str, kind: Kind, line: &str) -> Wait {
        Wait { id: Some(1), session: Some(SessionId::new(session)), kind, line: line.to_owned() }
    }

    fn root(session: &Session, waits: &[&Wait]) -> Option<(State, String)> {
        let records = session.records(waits);
        let report = records.get(&None)?;
        Some((report.state, report.msg.as_ref().map(|msg| msg.as_str().to_owned()).unwrap_or_default()))
    }

    /// The records beneath the root one, in the terminal's words.
    fn children(session: &Session, waits: &[&Wait]) -> Vec<String> {
        let records = session.records(waits);
        let beneath = records.iter().filter(|(id, _)| id.is_some());
        beneath.map(|(id, report)| format!("{:?} {:?}", id.as_ref().unwrap(), report.state)).collect()
    }

    #[test]
    fn nothing_is_said_before_the_session_is_open() {
        assert_eq!(root(&Session::new(None), &[]), None);
        assert_eq!(root(&session(), &[]), Some((IDLE, String::new())));
        let sign_in = Wait { id: None, session: None, kind: Kind::Auth, line: "Sign in".to_owned() };
        let blocked = State::Blocked { kind: Some(Kind::Auth), progress: None };
        assert_eq!(root(&Session::new(None), &[&sign_in]), Some((blocked, "Sign in".to_owned())));
    }

    #[test]
    fn a_turn_ends_as_its_stop_reason_says() {
        for (reason, state, line) in [
            (StopReason::EndTurn, State::Done, "All tests pass."),
            (StopReason::Cancelled, IDLE, ""),
            (StopReason::MaxTokens, State::Error, TOKEN_LIMIT),
            (StopReason::MaxTurnRequests, State::Error, REQUEST_LIMIT),
            (StopReason::Refusal, State::Error, REFUSED),
        ] {
            let mut session = session();
            session.turn_began();
            say(&mut session, "Let me look.\n");
            send(&mut session, "root", json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "cargo test"}));
            assert_eq!(root(&session, &[]), Some((WORKING, "cargo test".to_owned())));
            say(&mut session, "\n\nAll tests");
            say(&mut session, " pass.\nDetails follow.");
            session.turn_ended(reason);
            assert_eq!(root(&session, &[]), Some((state, line.to_owned())), "{reason:?}");
            session.seen();
            assert_eq!(root(&session, &[]), Some((IDLE, String::new())), "{reason:?}");
        }
    }

    #[test]
    fn an_agent_that_is_gone_stays_failed() {
        let mut session = session();
        session.turn_began();
        subagent(&mut session, "root", "a", json!({"state": "running"}));
        session.lost("devin exited".to_owned());
        session.seen();
        assert_eq!(root(&session, &[]), Some((State::Error, "devin exited".to_owned())));
        assert!(children(&session, &[]).is_empty());
    }

    #[test]
    fn a_plan_gives_the_step_and_the_progress() {
        let mut session = session();
        session.turn_began();
        let entry = |content: &str, status: &str| json!({"content": content, "priority": "high", "status": status});
        let entries = [entry("Read", "completed"), entry("Write", "in_progress"), entry("Test", "pending")];
        send(&mut session, "root", json!({"sessionUpdate": "plan", "entries": entries}));
        let progress = Percent::of(1, 3);
        assert_eq!(root(&session, &[]), Some((State::Working { progress }, "Write".to_owned())));
        let ask = wait("root", Kind::Permission, "Edit main.rs");
        let blocked = State::Blocked { kind: Some(Kind::Permission), progress };
        assert_eq!(root(&session, &[&ask]), Some((blocked, "Edit main.rs".to_owned())));
        session.turn_ended(StopReason::EndTurn);
        session.turn_began();
        assert_eq!(root(&session, &[]), Some((WORKING, String::new())), "a new turn has no plan yet");
    }

    #[test]
    fn a_subagent_that_waits_has_a_record_of_its_own() {
        let mut session = session();
        session.turn_began();
        subagent(&mut session, "root", "a", json!({"state": "running"}));
        subagent(&mut session, "a", "b", json!({"state": "running"}));
        let ask = wait("b", Kind::Permission, "rm -r build");
        assert_eq!(root(&session, &[&ask]), Some((WORKING, String::new())), "the session itself goes on");
        assert_eq!(
            children(&session, &[&ask]),
            [
                r#"Id("agent-1") Working { progress: None }"#,
                r#"Id("agent-1/agent-2") Blocked { kind: Some(Permission), progress: None }"#
            ]
        );
        subagent(&mut session, "a", "b", json!({"state": "requires_action"}));
        assert!(children(&session, &[])[1].ends_with("Blocked { kind: None, progress: None }"));
    }

    #[test]
    fn a_subagent_is_shown_only_as_what_is_known_of_it() {
        for (state, shown) in [
            (json!({"state": "idle", "stopReason": "end_turn"}), Some("Done")),
            (
                json!({"state": "idle", "stopReason": "error", "error": {"code": -32000, "message": "No key"}}),
                Some("Error"),
            ),
            (json!({"state": "idle", "stopReason": "max_tokens"}), Some("Error")),
            (json!({"state": "idle", "stopReason": "cancelled"}), None),
            (json!({"state": "idle"}), None),
            (json!({"state": "unknown"}), None),
            (Value::Null, None),
        ] {
            let mut session = session();
            session.turn_began();
            subagent(&mut session, "root", "a", json!({"state": "running"}));
            subagent(&mut session, "root", "a", state.clone());
            let records = children(&session, &[]);
            assert_eq!(records.len(), usize::from(shown.is_some()), "{state}");
            assert!(shown.is_none_or(|shown| records[0].ends_with(shown)), "{state}: {records:?}");
            session.seen();
            assert!(children(&session, &[]).is_empty(), "{state}");
        }
    }

    #[test]
    fn a_subagent_outlives_the_turn_that_started_it() {
        let mut session = session();
        session.turn_began();
        subagent(&mut session, "root", "a", json!({"state": "running"}));
        session.turn_ended(StopReason::EndTurn);
        session.seen();
        assert_eq!(children(&session, &[]), [r#"Id("agent-1") Working { progress: None }"#]);
    }

    #[test]
    fn finished_subagents_make_room_and_working_ones_do_not() {
        let mut session = session();
        for n in 0..80 {
            subagent(&mut session, "root", &format!("s{n}"), json!({"state": "running"}));
            if n < 40 {
                subagent(&mut session, "root", &format!("s{n}"), json!({"state": "idle", "stopReason": "end_turn"}));
            }
        }
        let records = children(&session, &[]);
        assert_eq!(records.len(), MAX_CHILDREN);
        assert_eq!(records.iter().filter(|record| record.contains("Working")).count(), 40);
    }

    #[test]
    fn what_the_agent_says_is_never_a_state() {
        let mut session = session();
        session.turn_began();
        say(&mut session, "\x1b]7501;state=error:msg=eA==\x07 done");
        assert_eq!(root(&session, &[]), Some((WORKING, String::new())));
        session.turn_ended(StopReason::EndTurn);
        let (state, line) = root(&session, &[]).unwrap();
        assert_eq!((state, line.contains('\x1b')), (State::Done, false));
    }
}
