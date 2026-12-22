//! A tool call as it is shown: what it does, and what came of it.

use std::path::Path;
use std::time::Duration;

use cadenza_core::text;
use cadenza_core::tool::{ToolCall, ToolContent, ToolStatus};
use ratatui::style::{Color, Style, Stylize as _};
use ratatui::text::{Line, Span};
use similar::{ChangeTag, TextDiff};

use super::theme;

/// How many lines of what it wrote, and of what it changed, are shown until more is asked for.
const OUTPUT_LINES: usize = 5;
const DIFF_LINES: usize = 20;
/// How many lines around a change are shown with it.
const CONTEXT: usize = 2;

pub fn background(call: &ToolCall) -> Color {
    match call.status {
        ToolStatus::Completed => theme::SUCCESS_BG,
        ToolStatus::Failed => theme::ERROR_BG,
        ToolStatus::UnderWay => theme::PENDING_BG,
    }
}

pub fn lines(call: &ToolCall, expanded: bool) -> Vec<Line<'static>> {
    let mut lines = vec![heading(call)];
    let command = call.command().map(text::block);
    // Its title says it in other words, or not at all.
    if let Some(command) = command.as_ref().filter(|command| !text::line(&call.title).contains(&text::line(command))) {
        let written = command.lines().enumerate().map(|(at, line)| {
            let mark = if at == 0 { "$ " } else { "  " };
            Line::from(format!("{mark}{line}").fg(theme::TEXT))
        });
        lines.extend(first(written.collect(), expanded));
    }
    for content in &call.content {
        let part = match content {
            // What it read is there to be read by the agent.
            ToolContent::Text(_) if call.is_read && call.status == ToolStatus::Completed && !expanded => {
                lines[0].push_span(" (ctrl+o to expand)".fg(theme::MUTED));
                continue;
            }
            ToolContent::Text(written) => {
                let written = text::block(written);
                // Some agents say the command or the title here once more.
                let said = [command.as_deref(), Some(&*call.title)];
                if said.into_iter().flatten().any(|said| said.trim() == written.trim()) {
                    continue;
                }
                last(output(&written), expanded)
            }
            // Its title need not say which file it is, nor which of two of the same name.
            ToolContent::Diff { path, old, new } => {
                std::iter::once(file(path)).chain(first(changes(old, new), expanded)).collect()
            }
        };
        if !part.is_empty() {
            lines.push(Line::default());
            lines.extend(part);
        }
    }
    lines
}

/// It as the person is asked about it. When all there is to judge it by is what the tool is given,
/// they are shown that.
pub fn asked(call: &ToolCall, expanded: bool) -> Vec<Line<'static>> {
    const MAX_BYTES: usize = 4096;
    let mut lines = lines(call, expanded);
    if lines.len() == 1 && call.command().is_none() {
        let places = call.places.iter().map(|place| place.display().to_string());
        let given = places.chain(call.input.as_ref().map(|input| input.all.to_string()));
        lines.extend(given.map(|given| text::cut(&text::line(&given), MAX_BYTES).fg(theme::MUTED).into()));
    }
    lines
}

/// The same in short: its title, and every file that it changes.
pub fn asked_in_short(call: &ToolCall) -> Vec<Line<'static>> {
    let changed = call.content.iter().filter_map(|content| match content {
        ToolContent::Diff { path, .. } => Some(file(path)),
        ToolContent::Text(_) => None,
    });
    std::iter::once(heading(call)).chain(changed).collect()
}

fn file(path: &Path) -> Line<'static> {
    text::line(&path.display().to_string()).fg(theme::ACCENT).into()
}

/// Its title, in which the files it touches stand out.
fn heading(call: &ToolCall) -> Line<'static> {
    let bold = Style::new().fg(theme::TEXT).bold();
    let title = text::line(&call.title);
    let mut spans = Vec::new();
    for word in title.split_inclusive(' ') {
        let (name, space) = word.split_at(word.trim_end().len());
        let name = name.trim_matches('`');
        let (path, place) = name.split_at(name.find(':').unwrap_or(name.len()));
        if !path.is_empty() && call.places.iter().any(|touched| touched.ends_with(path)) {
            spans.extend([
                path.to_owned().fg(theme::ACCENT),
                place.to_owned().fg(theme::WARNING),
                space.to_owned().into(),
            ]);
        } else {
            spans.push(Span::styled(word.to_owned(), bold));
        }
    }
    Line::from(spans)
}

/// The lines it wrote, without the fences some agents put around them.
fn output(written: &str) -> Vec<Line<'static>> {
    let lines = written.trim_matches('\n').lines().filter(|line| !line.starts_with("```"));
    lines.map(|line| line.to_owned().fg(theme::MUTED).into()).collect()
}

fn changes(old: &str, new: &str) -> Vec<Line<'static>> {
    // A file rewritten from end to end is not worth waiting for the smallest difference.
    const PATIENCE: Duration = Duration::from_millis(100);
    let old = text::block(old);
    let new = text::block(new);
    let changed = TextDiff::configure().timeout(PATIENCE).diff_lines(old.as_str(), new.as_str());
    let mut lines = Vec::new();
    for group in changed.grouped_ops(CONTEXT) {
        if !lines.is_empty() {
            lines.push("  …".fg(theme::MUTED).into());
        }
        for change in group.iter().flat_map(|op| changed.iter_changes(op)) {
            let (mark, color) = match change.tag() {
                ChangeTag::Delete => ("-", theme::ERROR),
                ChangeTag::Insert => ("+", theme::SUCCESS),
                ChangeTag::Equal => (" ", theme::MUTED),
            };
            lines.push(format!("{mark} {}", change.value().trim_end_matches('\n')).fg(color).into());
        }
    }
    lines
}

fn last(mut lines: Vec<Line<'static>>, expanded: bool) -> Vec<Line<'static>> {
    let hidden = lines.len().saturating_sub(OUTPUT_LINES);
    if !expanded && hidden > 0 {
        lines.splice(..hidden, [more(hidden, "earlier")]);
    }
    lines
}

fn first(mut lines: Vec<Line<'static>>, expanded: bool) -> Vec<Line<'static>> {
    let hidden = lines.len().saturating_sub(DIFF_LINES);
    if !expanded && hidden > 0 {
        lines.truncate(DIFF_LINES);
        lines.push(more(hidden, "more"));
    }
    lines
}

fn more(hidden: usize, which: &str) -> Line<'static> {
    format!("… {hidden} {which} lines (ctrl+o to expand)").fg(theme::MUTED).into()
}

#[cfg(test)]
mod tests {
    use cadenza_core::tool::ToolInput;
    use serde_json::{Value, json};

    use super::*;

    fn call(title: &str) -> ToolCall {
        ToolCall { title: title.to_owned(), ..ToolCall::unknown("1".into()) }
    }

    fn diff(path: &str, old: &str, new: &str) -> ToolContent {
        ToolContent::Diff { path: path.into(), old: old.to_owned(), new: new.to_owned() }
    }

    fn written(text: &str) -> Vec<ToolContent> {
        vec![ToolContent::Text(text.to_owned())]
    }

    fn input(command: Option<&str>, all: Value) -> Option<ToolInput> {
        Some(ToolInput { command: command.map(str::to_owned), all })
    }

    fn shown(call: &ToolCall, expanded: bool) -> Vec<String> {
        lines(call, expanded).iter().map(|line| line.to_string().trim_end().to_owned()).collect()
    }

    #[test]
    fn the_files_it_touches_stand_out_in_its_title() {
        let call = ToolCall { places: vec!["/work/src/main.rs".into()], ..call("Read `src/main.rs:4-9` please") };
        let line = heading(&call);
        assert_eq!(line.to_string(), "Read src/main.rs:4-9 please");
        assert_eq!(line.spans[1], "src/main.rs".fg(theme::ACCENT));
        assert_eq!(line.spans[2], ":4-9".fg(theme::WARNING));
    }

    #[test]
    fn a_command_shows_the_end_of_what_it_wrote_until_more_is_asked_for() {
        let wrote = (1..=7).map(|n| format!("{n}\n")).collect::<String>();
        let call = ToolCall { content: written(&format!("```\n{wrote}```")), ..call("`make`") };
        assert_eq!(
            shown(&call, false),
            ["`make`", "", "… 2 earlier lines (ctrl+o to expand)", "3", "4", "5", "6", "7"]
        );
        assert_eq!(shown(&call, true).len(), 9);
    }

    #[test]
    fn a_command_is_shown_when_its_title_does_not_say_it() {
        let call = |title: &str, content: &str| ToolCall {
            input: input(Some("cat a &&\n  rm a"), Value::Null),
            content: written(content),
            ..call(title)
        };
        assert_eq!(shown(&call("Ran cat", "gone"), false), ["Ran cat", "$ cat a &&", "    rm a", "", "gone"]);
        assert_eq!(shown(&call("Execute `cat a && rm a`", "gone"), false), ["Execute `cat a && rm a`", "", "gone"]);
        assert_eq!(shown(&call("Ran cat", "cat a &&\n  rm a\n"), false).len(), 3, "it is not what was written");
    }

    #[test]
    fn a_question_shows_what_the_tool_is_given_when_nothing_else_tells() {
        let asked = |call: &ToolCall| asked(call, false).iter().map(ToString::to_string).collect::<Vec<_>>();
        let places = vec!["/a".into()];
        let mut call = ToolCall { places, input: input(None, json!({"url": "x"})), ..call("Fetch") };
        assert_eq!(asked(&call), ["Fetch", "/a", r#"{"url":"x"}"#]);
        call.input = input(Some("rm a"), json!({"command": "rm a"}));
        assert_eq!(asked(&call), ["Fetch", "$ rm a"]);
        call.title = "rm a".to_owned();
        assert_eq!(asked(&call), ["rm a"]);
    }

    #[test]
    fn what_was_read_is_shown_only_when_asked_for_or_when_it_failed() {
        let call = |status| ToolCall { status, is_read: true, content: written("x"), ..call("Read a") };
        assert_eq!(shown(&call(ToolStatus::Completed), false), ["Read a (ctrl+o to expand)"]);
        assert_eq!(shown(&call(ToolStatus::Completed), true), ["Read a", "", "x"]);
        assert_eq!(shown(&call(ToolStatus::Failed), false), ["Read a", "", "x"]);
    }

    #[test]
    fn a_change_is_shown_with_the_lines_around_it() {
        let old = (1..=20).map(|n| format!("{n}\n")).collect::<String>();
        let new = old.replace("\n5\n", "\nfive\n").replace("\n15\n", "\n");
        let changed = ToolCall { content: vec![diff("/work/a", &old, &new)], ..call("Edit a") };
        let expected = [
            "Edit a", "", "/work/a", "  3", "  4", "- 5", "+ five", "  6", "  7", "  …", "  13", "  14", "- 15",
            "  16", "  17",
        ];
        assert_eq!(shown(&changed, false), expected);
        let made = ToolCall { content: vec![diff("/work/a", "", &old)], ..call("Write a") };
        assert_eq!(shown(&made, false).len(), 3 + DIFF_LINES);
        assert_eq!(shown(&made, false).last().map(String::as_str), Some("+ 20"));
    }

    #[test]
    fn a_change_names_its_file_whatever_the_title_says() {
        let content = vec![diff("/work/a/mod.rs", "1\n", "2\n"), diff("/work/b/mod.rs", "1\n", "2\n")];
        let places = vec!["/work/a/mod.rs".into(), "/work/b/mod.rs".into()];
        let both = ToolCall { content, places, ..call("Edit file") };
        let expected = ["Edit file", "", "/work/a/mod.rs", "- 1", "+ 2", "", "/work/b/mod.rs", "- 1", "+ 2"];
        for expanded in [false, true] {
            assert_eq!(shown(&both, expanded), expected);
            let asked = asked(&both, expanded);
            assert_eq!(asked.iter().map(|line| line.to_string().trim_end().to_owned()).collect::<Vec<_>>(), expected);
        }
        // However narrow the terminal, all of it is there to be read.
        let path = format!("/work/{}/mod.rs", "a-long-name/".repeat(9));
        let far = ToolCall { content: vec![diff(&path, "1\n", "2\n")], ..call("Edit file") };
        let rows = asked(&far, false).into_iter().flat_map(|line| crate::tui::layout::wrap(&line.into(), 30));
        assert!(rows.map(|row| row.text().trim_end().to_owned()).collect::<String>().contains(&path));
        // There is nothing to show of one that is made empty, but that it is.
        let empty = ToolCall { content: vec![diff("/work/new\u{1b}[2J", "", "")], ..call("Write file") };
        assert_eq!(shown(&empty, false), ["Write file", "", "/work/new[2J"]);
    }
}
