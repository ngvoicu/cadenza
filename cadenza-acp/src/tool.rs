//! A tool call as it is shown: what it does, and what came of it.

use std::time::Duration;

use agent_client_protocol::v1::schema::{Diff, ToolCall, ToolCallContent, ToolCallStatus, ToolKind};
use ratatui::style::{Color, Style, Stylize as _};
use ratatui::text::{Line, Span};
use similar::{ChangeTag, TextDiff};

use crate::{text, theme};

/// How many lines of what it wrote, and of what it changed, are shown until more is asked for.
const OUTPUT_LINES: usize = 5;
const DIFF_LINES: usize = 20;
/// How many lines around a change are shown with it.
const CONTEXT: usize = 2;

pub fn background(call: &ToolCall) -> Color {
    match call.status {
        ToolCallStatus::Completed => theme::SUCCESS_BG,
        ToolCallStatus::Failed => theme::ERROR_BG,
        _ => theme::PENDING_BG,
    }
}

pub fn lines(call: &ToolCall, expanded: bool) -> Vec<Line<'static>> {
    let mut lines = vec![heading(call)];
    let command = command(call);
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
            ToolCallContent::Content(_)
                if call.kind == ToolKind::Read && call.status == ToolCallStatus::Completed && !expanded =>
            {
                lines[0].push_span(" (ctrl+o to expand)".fg(theme::MUTED));
                continue;
            }
            ToolCallContent::Content(content) => {
                let written = text::content(&content.content);
                // Some agents say the command or the title here once more.
                if [command.as_deref(), Some(&*call.title)]
                    .into_iter()
                    .flatten()
                    .any(|said| said.trim() == written.trim())
                {
                    continue;
                }
                last(output(&written), expanded)
            }
            ToolCallContent::Diff(diff) => first(changes(diff), expanded),
            _ => continue,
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
    if lines.len() == 1 && command(call).is_none() {
        let places = call.locations.iter().map(|place| place.path.display().to_string());
        let given = places.chain(call.raw_input.as_ref().map(ToString::to_string));
        lines.extend(given.map(|given| text::cut(&text::line(&given), MAX_BYTES).fg(theme::MUTED).into()));
    }
    lines
}

/// The command it runs. The protocol has no place for one, and this is where agents put it.
fn command(call: &ToolCall) -> Option<String> {
    Some(text::block(call.raw_input.as_ref()?.get("command")?.as_str()?))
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
        if !path.is_empty() && call.locations.iter().any(|touched| touched.path.ends_with(path)) {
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

fn changes(diff: &Diff) -> Vec<Line<'static>> {
    // A file rewritten from end to end is not worth waiting for the smallest difference.
    const PATIENCE: Duration = Duration::from_millis(100);
    let old = text::block(diff.old_text.as_deref().unwrap_or_default());
    let new = text::block(&diff.new_text);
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
    use serde_json::{Value, json};

    use super::*;

    fn shown(call: Value, expanded: bool) -> Vec<String> {
        let call = serde_json::from_value(call).unwrap();
        lines(&call, expanded).iter().map(|line| line.to_string().trim_end().to_owned()).collect()
    }

    fn written(text: &str) -> Value {
        json!({"type": "content", "content": {"type": "text", "text": text}})
    }

    #[test]
    fn the_files_it_touches_stand_out_in_its_title() {
        let call = json!({
            "toolCallId": "1", "title": "Read `src/main.rs:4-9` please", "locations": [{"path": "/work/src/main.rs"}],
        });
        let line = heading(&serde_json::from_value(call).unwrap());
        assert_eq!(line.to_string(), "Read src/main.rs:4-9 please");
        assert_eq!(line.spans[1], "src/main.rs".fg(theme::ACCENT));
        assert_eq!(line.spans[2], ":4-9".fg(theme::WARNING));
    }

    #[test]
    fn a_command_shows_the_end_of_what_it_wrote_until_more_is_asked_for() {
        let wrote = (1..=7).map(|n| format!("{n}\n")).collect::<String>();
        let call = json!({
            "toolCallId": "1", "title": "`make`", "kind": "execute", "content": [written(&format!("```\n{wrote}```"))],
        });
        assert_eq!(
            shown(call.clone(), false),
            ["`make`", "", "… 2 earlier lines (ctrl+o to expand)", "3", "4", "5", "6", "7"]
        );
        assert_eq!(shown(call, true).len(), 9);
    }

    #[test]
    fn a_command_is_shown_when_its_title_does_not_say_it() {
        let call = |title: &str, content: &str| {
            json!({"toolCallId": "1", "title": title, "kind": "execute", "rawInput": {"command": "cat a &&\n  rm a"},
                "content": [written(content)]})
        };
        assert_eq!(shown(call("Ran cat", "gone"), false), ["Ran cat", "$ cat a &&", "    rm a", "", "gone"]);
        assert_eq!(shown(call("Execute `cat a && rm a`", "gone"), false), ["Execute `cat a && rm a`", "", "gone"]);
        assert_eq!(shown(call("Ran cat", "cat a &&\n  rm a\n"), false).len(), 3, "it is not what was written");
    }

    #[test]
    fn a_question_shows_what_the_tool_is_given_when_nothing_else_tells() {
        let asked = |call: Value| -> Vec<String> {
            asked(&serde_json::from_value(call).unwrap(), false).iter().map(ToString::to_string).collect()
        };
        let mut call =
            json!({"toolCallId": "1", "title": "Fetch", "locations": [{"path": "/a"}], "rawInput": {"url": "x"}});
        assert_eq!(asked(call.clone()), ["Fetch", "/a", r#"{"url":"x"}"#]);
        call["rawInput"] = json!({"command": "rm a"});
        assert_eq!(asked(call.clone()), ["Fetch", "$ rm a"]);
        call["title"] = json!("rm a");
        assert_eq!(asked(call), ["rm a"]);
    }

    #[test]
    fn what_was_read_is_shown_only_when_asked_for_or_when_it_failed() {
        let call = |status| json!({"toolCallId": "1", "title": "Read a", "kind": "read", "status": status, "content": [written("x")]});
        assert_eq!(shown(call("completed"), false), ["Read a (ctrl+o to expand)"]);
        assert_eq!(shown(call("completed"), true), ["Read a", "", "x"]);
        assert_eq!(shown(call("failed"), false), ["Read a", "", "x"]);
    }

    #[test]
    fn a_change_is_shown_with_the_lines_around_it() {
        let old = (1..=20).map(|n| format!("{n}\n")).collect::<String>();
        let new = old.replace("\n5\n", "\nfive\n").replace("\n15\n", "\n");
        let diff = json!({"type": "diff", "path": "/a", "oldText": old, "newText": new});
        let call = json!({"toolCallId": "1", "title": "Edit a", "kind": "edit", "content": [diff]});
        let expected =
            ["Edit a", "", "  3", "  4", "- 5", "+ five", "  6", "  7", "  …", "  13", "  14", "- 15", "  16", "  17"];
        assert_eq!(shown(call, false), expected);
        let made = json!({"type": "diff", "path": "/a", "newText": old});
        let call = json!({"toolCallId": "1", "title": "Write a", "kind": "edit", "content": [made]});
        assert_eq!(shown(call.clone(), false).len(), 2 + DIFF_LINES);
        assert_eq!(shown(call, false).last().map(String::as_str), Some("+ 20"));
    }
}
