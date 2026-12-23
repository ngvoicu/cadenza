//! What the session and its subagents are doing, and the records that say so.
//!
//! This is the one source of the status. It follows the turn, what the agent asks for and what it
//! reports of its subagents; what a message of the agent says never changes it.

use cadenza_osc7501::{Id, Kind, Msg, Percent, Record, Records, Report, State, Title};
use pulldown_cmark::{Event, Options, Parser};

use crate::agent::{Doing, Ending, MessageId, SessionId, Speaker, Step, StepStatus, Update};
use crate::text;
use crate::tool::{CallId, ToolStatus};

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
    /// Of its record. None beyond the depth an id may have.
    id: Option<Id>,
    title: Option<String>,
    work: Work,
}

#[derive(Debug, Default)]
struct Work {
    phase: Phase,
    tools: Vec<(CallId, String)>,
    plan: Vec<Step>,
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
    /// The agent's request it is about; none where it is the client that asks, as for signing in.
    pub id: Option<u64>,
    /// The session that asks; none before there is one.
    pub session: Option<SessionId>,
    pub kind: Kind,
    pub line: String,
}

/// The first line of the last thing the agent said, which is what a finished turn is shown by.
#[derive(Debug, Default)]
struct Headline {
    /// The message it is of, when that has an id.
    message: Option<MessageId>,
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

    pub fn turn_ended(&mut self, ending: Ending) {
        self.root.end(ending);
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

    /// The sessions of the subagents the agent has announced.
    pub fn subagents(&self) -> impl Iterator<Item = &SessionId> {
        self.children.iter().map(|child| &child.session)
    }

    /// Whether `session` is one of these.
    pub fn has(&self, session: &SessionId) -> bool {
        self.child(session).is_some()
    }

    pub fn apply(&mut self, session: &SessionId, update: &Update) {
        if let Update::Subagent { session: child, title, doing } = update {
            self.subagent(session, child, title.as_deref(), doing.as_ref());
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
        let mut children: Vec<(&Child, Record)> = self
            .children
            .iter()
            .filter_map(|child| {
                let waits = waits.iter().filter(|wait| wait.session.as_ref() == Some(&child.session));
                let title = Title::new(child.title.as_deref().unwrap_or("subagent"));
                Some((child, child.work.record(waits, title)?))
            })
            .collect();
        let mut over = children.len().saturating_sub(MAX_CHILDREN);
        children.retain(|(child, _)| {
            let dropped = over > 0 && child.work.is_finished();
            over -= usize::from(dropped);
            !dropped
        });

        let own = waits.iter().filter(|wait| !wait.session.as_ref().is_some_and(|session| self.has(session)));
        let root = self.root.record(own, None).map(|record| (None, record));
        let beneath = children.into_iter().filter_map(|(child, record)| Some((Some(child.id.clone()?), record)));
        root.into_iter().chain(beneath).collect()
    }

    fn child(&self, session: &SessionId) -> Option<&Child> {
        self.children.iter().find(|child| child.session == *session)
    }

    fn subagent(&mut self, parent: &SessionId, session: &SessionId, title: Option<&str>, doing: Option<&Doing>) {
        let at = self.children.iter().position(|child| child.session == *session).unwrap_or_else(|| {
            // Its own number, not the agent's id: that may hold what a record's id may not.
            let segment = format!("agent-{}", self.children.len() + 1);
            let id = match self.child(parent) {
                Some(parent) => parent.id.as_ref().and_then(|parent| Id::beneath(Some(parent), &segment)),
                None => Id::beneath(None, &segment),
            };
            self.children.push(Child { session: session.clone(), id, title: None, work: Work::default() });
            self.children.len() - 1
        });
        let child = &mut self.children[at];
        if let Some(title) = title {
            child.title = Some(text::line(title)).filter(|title| !title.is_empty());
        }
        if let Some(doing) = doing {
            child.work.follow(doing);
        }
    }
}

impl Work {
    /// Goes to the state the agent reports of a subagent.
    fn follow(&mut self, doing: &Doing) {
        match doing {
            Doing::Working if matches!(self.phase, Phase::Working | Phase::Waiting) => self.phase = Phase::Working,
            Doing::Working => *self = Self { phase: Phase::Working, ..Self::default() },
            Doing::Waiting => self.phase = Phase::Waiting,
            // One that was cancelled waits for no instruction of the person's.
            Doing::Ended(Ending::Cancelled) => self.end(Ending::Unsaid),
            Doing::Ended(ending) => self.end(ending.clone()),
            // Not even that it goes on: what was known of it is not to be shown as true.
            Doing::Unknown => self.phase = Phase::Unknown,
        }
    }

    fn apply(&mut self, update: &Update) {
        match update {
            Update::Said { by: Speaker::Agent, message, text } => {
                if self.reply.message != *message {
                    self.reply = Headline { message: message.clone(), ..Headline::default() };
                }
                self.reply.push(text);
            }
            Update::Tool(call) => {
                self.reply = Headline::default();
                self.tool(&call.id, Some(&call.title), Some(call.status));
            }
            Update::ToolChanged(id, change) => self.tool(id, change.title.as_deref(), change.status),
            Update::Plan(steps) => self.plan.clone_from(steps),
            _ => {}
        }
    }

    fn tool(&mut self, id: &CallId, title: Option<&str>, status: Option<ToolStatus>) {
        if matches!(status, Some(ToolStatus::Completed | ToolStatus::Failed)) {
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
            Ending::Finished => Phase::Done(plain(&std::mem::take(&mut self.reply).line)),
            Ending::Cancelled => Phase::Idle,
            Ending::Unsaid => Phase::Unknown,
            Ending::TokenLimit => Phase::Failed(TOKEN_LIMIT.to_owned()),
            Ending::RequestLimit => Phase::Failed(REQUEST_LIMIT.to_owned()),
            Ending::Refused => Phase::Failed(REFUSED.to_owned()),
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
        let step = self.plan.iter().find(|step| step.status == StepStatus::UnderWay);
        step.map(|step| step.text.as_str()).or_else(|| self.tools.last().map(|(_, title)| title.as_str()))
    }

    fn progress(&self) -> Option<Percent> {
        let done = self.plan.iter().filter(|step| step.status == StepStatus::Completed).count();
        Percent::of(done, self.plan.len())
    }

    /// Its record, blocked while something of its own waits for the person whatever else it does.
    fn record<'a>(&self, mut waits: impl Iterator<Item = &'a &'a Wait>, title: Option<Title>) -> Option<Record> {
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
        let report = Report { state, title, msg: Msg::new(&line) };
        Some(Record { report, wait: first.and_then(|wait| wait.id) })
    }
}

const TOKEN_LIMIT: &str = "Stopped at the token limit";
const REQUEST_LIMIT: &str = "Stopped at the limit of requests in a turn";
const REFUSED: &str = "The agent refused to go on";

/// The text of a line of Markdown without the marks.
fn plain(line: &str) -> String {
    let mut shown = String::new();
    for event in Parser::new_ext(line, Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Text(text) | Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                shown.push_str(&text);
            }
            _ => {}
        }
    }
    shown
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
    use super::*;
    use crate::tool::ToolCall;

    const IDLE: State = State::Idle;
    const WORKING: State = State::Working { progress: None };

    fn session() -> Session {
        let mut session = Session::new(None);
        session.opened("root".into());
        session
    }

    fn subagent(session: &mut Session, parent: &str, id: &str, doing: Doing) {
        let update = Update::Subagent { session: id.into(), title: Some(id.to_owned()), doing: Some(doing) };
        session.apply(&parent.into(), &update);
    }

    fn say(session: &mut Session, text: &str) {
        session.apply(&"root".into(), &Update::Said { by: Speaker::Agent, message: None, text: text.to_owned() });
    }

    fn wait(session: &str, kind: Kind, line: &str) -> Wait {
        Wait { id: Some(1), session: Some(session.into()), kind, line: line.to_owned() }
    }

    fn root(session: &Session, waits: &[&Wait]) -> Option<(State, String)> {
        let records = session.records(waits);
        let Report { state, msg, .. } = &records.get(&None)?.report;
        Some((*state, msg.as_ref().map(|msg| msg.as_str().to_owned()).unwrap_or_default()))
    }

    /// The records beneath the root one, in the terminal's words.
    fn children(session: &Session, waits: &[&Wait]) -> Vec<String> {
        let records = session.records(waits);
        let beneath = records.iter().filter(|(id, _)| id.is_some());
        beneath.map(|(id, record)| format!("{:?} {:?}", id.as_ref().unwrap(), record.report.state)).collect()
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
    fn a_turn_ends_as_the_agent_says() {
        for (ending, state, line) in [
            (Ending::Finished, State::Done, "All tests pass."),
            (Ending::Cancelled, IDLE, ""),
            (Ending::TokenLimit, State::Error, TOKEN_LIMIT),
            (Ending::RequestLimit, State::Error, REQUEST_LIMIT),
            (Ending::Refused, State::Error, REFUSED),
            (Ending::Failed("Overloaded".to_owned()), State::Error, "Overloaded"),
        ] {
            let mut session = session();
            session.turn_began();
            say(&mut session, "Let me look.\n");
            let call = ToolCall { title: "cargo test".to_owned(), ..ToolCall::unknown("1".into()) };
            session.apply(&"root".into(), &Update::Tool(call));
            assert_eq!(root(&session, &[]), Some((WORKING, "cargo test".to_owned())));
            say(&mut session, "\n\n**All tests");
            say(&mut session, " pass.**\nDetails follow.");
            session.turn_ended(ending.clone());
            assert_eq!(root(&session, &[]), Some((state, line.to_owned())), "{ending:?}");
            session.seen();
            assert_eq!(root(&session, &[]), Some((IDLE, String::new())), "{ending:?}");
        }
    }

    #[test]
    fn a_finished_turn_is_shown_by_the_last_message() {
        let turn = |said: &[(Option<&str>, &str)]| {
            let mut session = session();
            session.turn_began();
            for (message, text) in said {
                let message = message.map(MessageId::from);
                let said = Update::Said { by: Speaker::Agent, message, text: (*text).to_owned() };
                session.apply(&"root".into(), &said);
            }
            session.turn_ended(Ending::Finished);
            root(&session, &[]).unwrap().1
        };
        assert_eq!(turn(&[(None, "Warning: old.\n"), (Some("a"), "All "), (Some("a"), "good.")]), "All good.");
        assert_eq!(turn(&[(Some("a"), "Let me look."), (Some("b"), "All good.\nReally.")]), "All good.");
        assert_eq!(turn(&[(None, "All "), (None, "good.")]), "All good.", "without ids it is all one message");
    }

    #[test]
    fn an_agent_that_is_gone_stays_failed() {
        let mut session = session();
        session.turn_began();
        subagent(&mut session, "root", "a", Doing::Working);
        session.lost("devin exited".to_owned());
        session.seen();
        assert_eq!(root(&session, &[]), Some((State::Error, "devin exited".to_owned())));
        assert!(children(&session, &[]).is_empty());
    }

    #[test]
    fn a_plan_gives_the_step_and_the_progress() {
        let mut session = session();
        session.turn_began();
        let step = |text: &str, status| Step { text: text.to_owned(), status };
        let steps = [("Read", StepStatus::Completed), ("Write", StepStatus::UnderWay), ("Test", StepStatus::Pending)];
        session.apply(&"root".into(), &Update::Plan(steps.map(|(text, status)| step(text, status)).into()));
        let progress = Percent::of(1, 3);
        assert_eq!(root(&session, &[]), Some((State::Working { progress }, "Write".to_owned())));
        let ask = wait("root", Kind::Permission, "Edit main.rs");
        let blocked = State::Blocked { kind: Some(Kind::Permission), progress };
        assert_eq!(root(&session, &[&ask]), Some((blocked, "Edit main.rs".to_owned())));
        session.turn_ended(Ending::Finished);
        session.turn_began();
        assert_eq!(root(&session, &[]), Some((WORKING, String::new())), "a new turn has no plan yet");
    }

    #[test]
    fn a_subagent_that_waits_has_a_record_of_its_own() {
        let mut session = session();
        session.turn_began();
        subagent(&mut session, "root", "a", Doing::Working);
        subagent(&mut session, "a", "b", Doing::Working);
        let ask = wait("b", Kind::Permission, "rm -r build");
        assert_eq!(root(&session, &[&ask]), Some((WORKING, String::new())), "the session itself goes on");
        assert_eq!(
            children(&session, &[&ask]),
            [
                r#"Id("agent-1") Working { progress: None }"#,
                r#"Id("agent-1/agent-2") Blocked { kind: Some(Permission), progress: None }"#
            ]
        );
        subagent(&mut session, "a", "b", Doing::Waiting);
        assert!(children(&session, &[])[1].ends_with("Blocked { kind: None, progress: None }"));
    }

    #[test]
    fn a_subagent_is_shown_only_as_what_is_known_of_it() {
        for (doing, shown) in [
            (Doing::Ended(Ending::Finished), Some("Done")),
            (Doing::Ended(Ending::Failed("No key".to_owned())), Some("Error")),
            (Doing::Ended(Ending::TokenLimit), Some("Error")),
            (Doing::Ended(Ending::Cancelled), None),
            (Doing::Ended(Ending::Unsaid), None),
            (Doing::Unknown, None),
        ] {
            let mut session = session();
            session.turn_began();
            subagent(&mut session, "root", "a", Doing::Working);
            subagent(&mut session, "root", "a", doing.clone());
            let records = children(&session, &[]);
            assert_eq!(records.len(), usize::from(shown.is_some()), "{doing:?}");
            assert!(shown.is_none_or(|shown| records[0].ends_with(shown)), "{doing:?}: {records:?}");
            session.seen();
            assert!(children(&session, &[]).is_empty(), "{doing:?}");
        }
    }

    #[test]
    fn a_subagent_outlives_the_turn_that_started_it() {
        let mut session = session();
        session.turn_began();
        subagent(&mut session, "root", "a", Doing::Working);
        session.turn_ended(Ending::Finished);
        session.seen();
        assert_eq!(children(&session, &[]), [r#"Id("agent-1") Working { progress: None }"#]);
    }

    #[test]
    fn finished_subagents_make_room_and_working_ones_do_not() {
        let mut session = session();
        for n in 0..80 {
            subagent(&mut session, "root", &format!("s{n}"), Doing::Working);
            if n < 40 {
                subagent(&mut session, "root", &format!("s{n}"), Doing::Ended(Ending::Finished));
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
        session.turn_ended(Ending::Finished);
        let (state, line) = root(&session, &[]).unwrap();
        assert_eq!((state, line.contains('\x1b')), (State::Done, false));
    }

    #[test]
    fn a_title_that_is_taken_back_is_that_of_any_subagent() {
        let mut session = session();
        subagent(&mut session, "root", "a", Doing::Working);
        assert_eq!(session.title_of(&"a".into()), Some("a"));
        let untitled = Update::Subagent { session: "a".into(), title: Some(String::new()), doing: None };
        session.apply(&"root".into(), &untitled);
        assert_eq!(session.title_of(&"a".into()), Some("subagent"));
        assert_eq!(children(&session, &[]).len(), 1, "what it does was not said again, and stays");
    }

    #[test]
    fn a_line_is_told_without_its_marks() {
        assert_eq!(plain("## **Done**: see [it](https://a.ro)"), "Done: see it");
        assert_eq!(plain("- `a < b` ~~holds~~"), "a < b holds");
    }
}
