//! What a terminal answers when it is asked whether it takes reports.

use crate::{Report, State, text};

/// Asks it, and then for its device attributes: every terminal answers those, and in order, so one
/// that has not answered before them will not.
pub const QUERY: &[u8] = b"\x1b]7501;?\x1b\\\x1b[c";

/// What a terminal that answered the query accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Support {
    states: Vec<String>,
    kinds: Vec<String>,
}

/// What the terminal answered, and what the person had typed by then.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub support: Option<Support>,
    pub typed: String,
    /// This is all there will be.
    pub is_whole: bool,
}

impl Support {
    /// From the body of the reply. A list that is missing means the ones revision 0.4 names, for
    /// good; what else the reply says is for a later revision.
    pub(crate) fn from_reply(body: &str) -> Option<Self> {
        let mut pairs = body.split(':').map(str::trim);
        if pairs.next() != Some("?") {
            return None;
        }
        let mut support =
            Self { states: names("idle,working,done,blocked,error"), kinds: names("permission,question,auth") };
        for (key, value) in pairs.filter_map(|pair| pair.split_once('=')) {
            match key.trim() {
                "states" => support.states = names(value),
                "kinds" => support.kinds = names(value),
                _ => {}
            }
        }
        Some(support)
    }

    /// `report` in what the terminal accepts. It would ignore a state it does not know and go on
    /// showing the last one, so what waits for the person is said as `idle`, which does too. None
    /// when no state it has is true: the record is to go.
    pub fn adapt(&self, report: &Report) -> Option<Report> {
        let mut report = report.clone();
        let has = |state: State| self.states.iter().any(|name| name == state.name());
        if !has(report.state) {
            if matches!(report.state, State::Working { .. }) || !has(State::Idle) {
                return None;
            }
            report.state = State::Idle;
        }
        if let State::Blocked { kind, .. } = &mut report.state {
            *kind = kind.filter(|kind| self.kinds.iter().any(|name| name == kind.name()));
        }
        Some(report)
    }
}

fn names(list: &str) -> Vec<String> {
    list.split(',').map(|name| name.trim().to_owned()).collect()
}

/// Reads what came in since the [`QUERY`].
pub fn parse_answer(input: &[u8]) -> Answer {
    let mut answer = Answer::default();
    let mut typed = Vec::new();
    let mut rest = input;
    while let Some((&first, after)) = rest.split_first() {
        if let Some((body, tail)) = osc_7501(rest) {
            answer.support = answer.support.or_else(|| Support::from_reply(&String::from_utf8_lossy(body)));
            rest = tail;
        } else if let Some((sequence, tail)) = csi(rest) {
            answer.is_whole |= sequence.first() == Some(&b'?') && sequence.last() == Some(&b'c');
            rest = tail;
        } else if rest.starts_with(b"\x1b[") || rest.starts_with(b"\x1b]") {
            // The beginning of an answer, which nobody typed.
            break;
        } else {
            typed.push(first);
            rest = after;
        }
    }
    answer.typed = text::block(&String::from_utf8_lossy(&typed).replace('\r', "\n"));
    answer
}

/// The body of an OSC 7501 that `input` starts with, and what follows it.
fn osc_7501(input: &[u8]) -> Option<(&[u8], &[u8])> {
    let body = input.strip_prefix(b"\x1b]7501;")?;
    let end = body.iter().position(|b| matches!(b, 0x07 | 0x1b))?;
    let tail = if body[end] == 0x07 { &body[end + 1..] } else { body[end..].strip_prefix(b"\x1b\\")? };
    Some((&body[..end], tail))
}

/// A control sequence that `input` starts with, from its parameters to its final byte.
fn csi(input: &[u8]) -> Option<(&[u8], &[u8])> {
    let body = input.strip_prefix(b"\x1b[")?;
    let end = body.iter().position(|b| (0x40..=0x7e).contains(b))?;
    Some(body.split_at(end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Msg};

    const REPLY: &str = "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";
    const ATTRIBUTES: &str = "\x1b[?62;c";

    fn support(body: &str) -> Support {
        Support::from_reply(body).expect("a reply")
    }

    fn answer(input: &str) -> Answer {
        let answer = parse_answer(input.as_bytes());
        assert!(answer.is_whole);
        answer
    }

    #[test]
    fn a_reply_before_the_device_attributes_is_support() {
        let full = answer(&format!("{REPLY}{ATTRIBUTES}"));
        assert_eq!(full.support, Some(support("?")));
        let bell = answer(&format!("\x1b]7501;?\x07{ATTRIBUTES}"));
        assert_eq!(bell.support, Some(support("?")));
        assert_eq!(answer(ATTRIBUTES).support, None);
    }

    #[test]
    fn it_waits_for_the_whole_of_the_answer() {
        let whole = format!("{REPLY}{ATTRIBUTES}");
        for end in 0..whole.len() {
            let answer = parse_answer(&whole.as_bytes()[..end]);
            assert_eq!((answer.typed.as_str(), answer.is_whole), ("", false), "{end} bytes");
            assert_eq!(answer.support.is_some(), end >= REPLY.len(), "{end} bytes");
        }
    }

    #[test]
    fn what_was_typed_meanwhile_is_kept_and_keys_that_type_nothing_are_not() {
        let answer = answer(&format!("fix{REPLY} \x1b[Athe bug\r{ATTRIBUTES}ș"));
        assert_eq!(answer.typed, "fix the bug\nș");
        assert!(answer.support.is_some());
    }

    #[test]
    fn a_reply_names_what_it_accepts_and_the_rest_of_it_is_passed_over() {
        let some = support("?:states=idle,working,paused:later=1:kinds=auth");
        assert_eq!(some.states, ["idle", "working", "paused"]);
        assert_eq!(some.kinds, ["auth"]);
        assert_eq!(Support::from_reply("state=idle"), None);
    }

    #[test]
    fn a_state_the_terminal_lacks_is_said_as_one_that_is_true() {
        let report = |state| Report { state, title: None, msg: Msg::new("m") };
        let blocked = report(State::Blocked { kind: Some(Kind::Question), progress: None });
        let state_in = |body: &str, report: &Report| support(body).adapt(report).map(|report| report.state);

        assert_eq!(state_in("?", &blocked), Some(blocked.state));
        assert_eq!(state_in("?:kinds=auth", &blocked), Some(State::Blocked { kind: None, progress: None }));
        assert_eq!(state_in("?:states=idle,working", &blocked), Some(State::Idle));
        assert_eq!(state_in("?:states=idle", &report(State::Working { progress: None })), None);
        assert_eq!(state_in("?:states=working", &report(State::Error)), None);
    }
}
