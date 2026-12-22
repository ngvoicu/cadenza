//! The Program Status Protocol, OSC 7501 revision 0.4: the reports this program writes.
//!
//! <https://www.superlogical.com/rex/docs/build/program-status>
//!
//! A terminal discards a report whole when any part of it breaks a rule, its state included. So
//! the types here can only hold what the protocol allows, and encoding them cannot fail.

pub mod probe;
pub mod reporter;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::text;

/// What this program is to a terminal that groups or filters by program.
const APP: &str = "cadenza-acp";

/// What one record says. Each report replaces its record whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    pub title: Option<Title>,
    pub msg: Option<Msg>,
    /// Which prompt it is blocked on. It is not written: two in a row may read the same.
    pub wait: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Working { progress: Option<Percent> },
    Done,
    Blocked { kind: Option<Kind>, progress: Option<Percent> },
    Error,
}

/// What the person has to do for a blocked program to go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Percent(u8);

/// One line of text of at most `MAX` bytes, with nothing in it a terminal refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<const MAX: usize>(String);

pub type Msg = Line<2048>;
pub type Title = Line<192>;

/// Which record a report is of, below the root one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Id(String);

impl Report {
    /// The report as the terminal reads it, for the record `id` or the root one.
    pub fn encode(&self, id: Option<&Id>) -> String {
        let mut pairs = vec![format!("state={}", self.state.name()), format!("app={APP}")];
        if let Some(id) = id {
            pairs.push(format!("id={}", id.0));
        }
        let (kind, progress) = match self.state {
            State::Blocked { kind, progress } => (kind, progress),
            State::Working { progress } => (None, progress),
            State::Idle | State::Done | State::Error => (None, None),
        };
        pairs.extend(kind.map(|kind| format!("kind={}", kind.name())));
        pairs.extend(progress.map(|percent| format!("progress={}", percent.0)));
        pairs.extend(self.title.as_ref().map(|title| format!("title={}", title.encode())));
        pairs.extend(self.msg.as_ref().map(|msg| format!("msg={}", msg.encode())));
        sequence(&pairs.join(":"))
    }
}

/// Removes the record `id` and those beneath it, or every record of the terminal.
pub fn clear(id: Option<&Id>) -> String {
    match id {
        Some(id) => sequence(&format!("state=clear:id={}", id.0)),
        None => sequence("state=clear"),
    }
}

fn sequence(body: &str) -> String {
    format!("\x1b]7501;{body}\x1b\\")
}

impl State {
    const fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working { .. } => "working",
            Self::Done => "done",
            Self::Blocked { .. } => "blocked",
            Self::Error => "error",
        }
    }
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Auth => "auth",
        }
    }
}

impl Percent {
    /// How much of `total` is `done`; none when there is nothing to count.
    pub fn of(done: usize, total: usize) -> Option<Self> {
        let percent = (done.min(total) * 100).checked_div(total)?;
        u8::try_from(percent).ok().map(Self)
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

impl<const MAX: usize> Line<MAX> {
    /// None when nothing of `raw` shows: a key with no value says nothing.
    pub fn new(raw: &str) -> Option<Self> {
        let line = text::cut(&text::line(raw), MAX);
        (!line.is_empty()).then_some(Self(line))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn encode(&self) -> String {
        STANDARD.encode(&self.0)
    }
}

impl Id {
    const MAX_BYTES: usize = 128;
    const MAX_SEGMENT: usize = 32;
    const MAX_LEVELS: usize = 8;

    /// The record `segment` beneath `parent`, or beneath the root one. None when the protocol has
    /// no such id: a terminal ignores a report that carries one.
    pub fn beneath(parent: Option<&Self>, segment: &str) -> Option<Self> {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b"_.+-".contains(&b);
        if segment.is_empty() || segment.len() > Self::MAX_SEGMENT || !segment.bytes().all(allowed) {
            return None;
        }
        let path = parent.map_or_else(|| segment.to_owned(), |parent| format!("{}/{segment}", parent.0));
        (path.len() <= Self::MAX_BYTES && path.split('/').count() <= Self::MAX_LEVELS).then_some(Self(path))
    }

    /// Whether clearing `other` clears this record too.
    fn is_within(&self, other: &Self) -> bool {
        self.0.strip_prefix(&other.0).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(state: State, msg: &str) -> Report {
        Report { state, title: None, msg: Msg::new(msg), wait: None }
    }

    #[test]
    fn reports_read_as_the_specification_writes_them() {
        // The messages and their encodings are the specification's own examples.
        let blocked = State::Blocked { kind: Some(Kind::Permission), progress: None };
        assert_eq!(
            report(blocked, "Apply 3 to add, 1 to change, 0 to destroy?").encode(None),
            "\x1b]7501;state=blocked:app=cadenza-acp:kind=permission:\
             msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/\x1b\\"
        );
        let east = Report {
            state: State::Working { progress: Percent::of(2, 5) },
            title: Title::new("US East"),
            msg: Msg::new("Pushing image"),
            wait: None,
        };
        assert_eq!(
            east.encode(Id::beneath(None, "us-east").as_ref()),
            "\x1b]7501;state=working:app=cadenza-acp:id=us-east:progress=40:\
             title=VVMgRWFzdA==:msg=UHVzaGluZyBpbWFnZQ==\x1b\\"
        );
        assert_eq!(report(State::Idle, "").encode(None), "\x1b]7501;state=idle:app=cadenza-acp\x1b\\");
        assert_eq!(clear(Id::beneath(None, "us-east").as_ref()), "\x1b]7501;state=clear:id=us-east\x1b\\");
        assert_eq!(clear(None), "\x1b]7501;state=clear\x1b\\");
    }

    #[test]
    fn the_largest_report_is_within_every_limit() {
        let mut id = None;
        while let Some(deeper) = Id::beneath(id.as_ref(), "agent-1000") {
            id = Some(deeper);
        }
        let largest = Report {
            state: State::Blocked { kind: Some(Kind::Permission), progress: Percent::of(1, 1) },
            title: Title::new(&"t".repeat(5000)),
            msg: Msg::new(&"€".repeat(5000)),
            wait: None,
        };
        assert!(largest.title.as_ref().unwrap().encode().len() <= 256);
        assert!(largest.msg.as_ref().unwrap().encode().len() <= 2732);
        assert!(largest.encode(id.as_ref()).len() < 3300);
    }

    #[test]
    fn an_id_the_protocol_does_not_have_is_none() {
        for segment in ["", "a b", "a/b", "é", &"a".repeat(33)] {
            assert_eq!(Id::beneath(None, segment), None, "{segment:?}");
        }
        let levels = std::iter::successors(Id::beneath(None, "a"), |id| Id::beneath(Some(id), "a")).count();
        assert_eq!(levels, 8);
        let long = "a".repeat(32);
        let bytes = std::iter::successors(Id::beneath(None, &long), |id| Id::beneath(Some(id), &long)).last().unwrap();
        assert!(bytes.0.len() <= 128);
    }

    #[test]
    fn progress_is_a_whole_percent() {
        assert_eq!(Percent::of(1, 3).map(Percent::get), Some(33));
        assert_eq!(Percent::of(9, 3).map(Percent::get), Some(100));
        assert_eq!(Percent::of(0, 0), None);
    }
}
