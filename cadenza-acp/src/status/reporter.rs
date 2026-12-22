//! Keeps the terminal's records as the session's: writes what changed, and nothing else.

use std::collections::BTreeMap;
use std::io::{self, Write};

use super::probe::Support;
use super::{Id, Report, State, clear};

/// What the terminal is to hold: the root record, under none, and those beneath it.
pub type Records = BTreeMap<Option<Id>, Report>;

#[derive(Debug, Default)]
pub struct Reporter {
    support: Option<Support>,
    held: Records,
}

impl Reporter {
    /// With no support it writes nothing.
    pub fn new(support: Option<Support>) -> Self {
        Self { support, held: Records::new() }
    }

    /// Makes the terminal hold `wanted`. `out` is where the screen is drawn too, between frames.
    pub fn sync(&mut self, wanted: Records, out: &mut impl Write) -> io::Result<()> {
        let Some(support) = &self.support else { return Ok(()) };
        let wanted: Records =
            wanted.into_iter().filter_map(|(id, report)| Some((id, support.adapt(report)?))).collect();

        // Each record that goes is cleared by its own id: not every terminal clears what is
        // beneath it. One that does also drops records that stay, so those are written again.
        let gone: Vec<Option<Id>> = self.held.keys().filter(|id| !wanted.contains_key(*id)).cloned().collect();
        self.held.retain(|id, _| !gone.iter().any(|gone| is_within(id.as_ref(), gone.as_ref())));

        let mut bytes: String = gone.iter().map(|id| clear(id.as_ref())).collect();
        for (id, report) in &wanted {
            let held = self.held.get(id);
            if held == Some(report) {
                continue;
            }
            // The prompt before was answered, and the work went on. Left out, this one would be
            // that one still to a terminal that sees the same words.
            let between = held.and_then(|held| went_on(held, report)).and_then(|report| support.adapt(report));
            for report in between.iter().chain([report]) {
                bytes.push_str(&report.encode(id.as_ref()));
            }
        }
        self.held = wanted;
        if bytes.is_empty() {
            return Ok(());
        }
        out.write_all(bytes.as_bytes())?;
        out.flush()
    }
}

/// The report between two prompts, when `held` is about one and `next` about another.
fn went_on(held: &Report, next: &Report) -> Option<Report> {
    let State::Blocked { progress, .. } = next.state else { return None };
    let another = held.wait.is_some() && next.wait.is_some() && held.wait != next.wait;
    another.then(|| Report { state: State::Working { progress }, msg: None, wait: None, ..next.clone() })
}

fn is_within(id: Option<&Id>, cleared: Option<&Id>) -> bool {
    match (id, cleared) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(id), Some(cleared)) => id.is_within(cleared),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Msg;
    use super::*;

    fn records<const N: usize>(of: [(&[&str], State); N]) -> Records {
        of.into_iter()
            .map(|(path, state)| {
                let id = path.iter().fold(None, |parent, segment| Id::beneath(parent.as_ref(), segment));
                (id, Report { state, title: None, msg: Msg::new("m"), wait: None })
            })
            .collect()
    }

    fn written(reporter: &mut Reporter, wanted: Records) -> Vec<String> {
        let mut out = Vec::new();
        reporter.sync(wanted, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        out.split("\x1b\\").filter(|part| !part.is_empty()).map(|part| part.replace("\x1b]7501;", "")).collect()
    }

    const WORKING: State = State::Working { progress: None };

    #[test]
    fn only_what_changed_is_written() {
        let mut reporter = Reporter::new(Support::from_reply("?"));
        let first = written(&mut reporter, records([(&[], WORKING), (&["a"], WORKING)]));
        assert_eq!(first.len(), 2);
        assert!(first[0].starts_with("state=working:app=cadenza-acp:msg="), "the root one first: {first:?}");
        assert!(written(&mut reporter, records([(&[], WORKING), (&["a"], WORKING)])).is_empty());
        let then = written(&mut reporter, records([(&[], State::Done), (&["a"], WORKING)]));
        assert_eq!(then.len(), 1);
        assert!(then[0].starts_with("state=done:"));
    }

    #[test]
    fn a_record_beneath_one_that_went_is_written_again() {
        let mut reporter = Reporter::new(Support::from_reply("?"));
        written(
            &mut reporter,
            records([(&[], WORKING), (&["a"], WORKING), (&["a", "b"], WORKING), (&["ab"], WORKING)]),
        );
        let after = written(&mut reporter, records([(&[], WORKING), (&["a", "b"], WORKING), (&["ab"], WORKING)]));
        assert_eq!(after.len(), 2, "{after:?}");
        assert_eq!(after[0], "state=clear:id=a");
        assert!(after[1].contains(":id=a/b:"));
    }

    #[test]
    fn a_prompt_after_another_is_told_from_it() {
        let mut reporter = Reporter::new(Support::from_reply("?"));
        let mut states = |wait| {
            let mut wanted = records([(&[], State::Blocked { kind: None, progress: None })]);
            wanted.get_mut(&None).unwrap().wait = Some(wait);
            let written = written(&mut reporter, wanted);
            written.iter().map(|report| report.split(':').next().unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(states(1), ["state=blocked"]);
        assert!(states(1).is_empty());
        assert_eq!(states(2), ["state=working", "state=blocked"]);
    }

    #[test]
    fn at_the_end_every_record_is_cleared_by_its_own_id() {
        let mut reporter = Reporter::new(Support::from_reply("?"));
        written(&mut reporter, records([(&[], WORKING), (&["a"], WORKING)]));
        assert_eq!(written(&mut reporter, Records::new()), ["state=clear", "state=clear:id=a"]);
    }

    #[test]
    fn a_terminal_that_did_not_answer_is_sent_nothing() {
        assert!(written(&mut Reporter::new(None), records([(&[], WORKING)])).is_empty());
    }
}
