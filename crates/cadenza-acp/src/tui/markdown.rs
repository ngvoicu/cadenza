//! Lays Markdown out the way Pi does.

use cadenza_core::text;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Style, Stylize as _};
use ratatui::text::Span;

use super::layout::{self, Row};
use super::{code, link, theme};

const OPTIONS: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH).union(Options::ENABLE_TASKLISTS);

/// The rows of `written` in `width` columns, in `style` where Markdown has none of its own.
/// With `spelled_out` every link has its address written after it.
pub fn rows(written: &str, style: Style, width: usize, spelled_out: bool) -> Vec<Row> {
    let mut page = Page { width, spelled_out, styles: vec![style], ..Page::default() };
    Parser::new_ext(written, OPTIONS).for_each(|event| page.take(event));
    page.end_line();
    page.rows
}

/// The language and the text of each code block in `written`, as it was written.
pub fn code_blocks(written: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut is_within = false;
    for event in Parser::new_ext(written, OPTIONS) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                is_within = true;
                blocks.push((language(&kind), String::new()));
            }
            Event::End(TagEnd::CodeBlock) => is_within = false,
            Event::Text(text) if is_within => {
                blocks.iter_mut().last().into_iter().for_each(|(_, code)| code.push_str(&text::clean(&text)));
            }
            _ => {}
        }
    }
    blocks
}

fn language(kind: &CodeBlockKind) -> String {
    match kind {
        CodeBlockKind::Fenced(info) => text::line(info.split([' ', ',']).next().unwrap_or_default()),
        CodeBlockKind::Indented => String::new(),
    }
}

#[derive(Default)]
struct Page {
    width: usize,
    /// Every link has its address written after it.
    spelled_out: bool,
    rows: Vec<Row>,
    /// The line that is being written, before it is broken.
    line: Row,
    /// The style of the text here, after those it goes back to.
    styles: Vec<Style>,
    /// What stands left of the text: the bars of quotes, the marks of list items.
    margins: Vec<Margin>,
    /// Something came before in the same quote or list item, to be kept a line away from.
    follows: bool,
    /// The number of the next item in each list there is one in.
    lists: Vec<Option<u64>>,
    /// Where each link under way starts in the line, and where it leads.
    links: Vec<(usize, String)>,
    /// The code block under way: its language and its text.
    code: Option<(String, String)>,
    table: Option<Table>,
}

struct Margin {
    /// It on the next row, when that differs from the others.
    first: Option<Span<'static>>,
    rest: Span<'static>,
}

struct Table {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Row>>,
}

impl Page {
    fn take(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => self.text(&text),
            Event::Code(code) => {
                let style = self.style().patch(Style::new().fg(theme::ACCENT));
                self.line.push(Span::styled(text::line(&code), style));
            }
            Event::SoftBreak | Event::HardBreak => self.line.push("\n"),
            Event::Rule => {
                self.start_block();
                self.push("─".repeat(self.room().min(80)).fg(theme::MUTED).into());
            }
            Event::TaskListMarker(done) => self.line.push(if done { "[x] " } else { "[ ] " }),
            // Those that are not asked for.
            Event::InlineMath(_) | Event::DisplayMath(_) | Event::FootnoteReference(_) => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        let style = self.style();
        match tag {
            Tag::Paragraph | Tag::HtmlBlock => self.start_block(),
            Tag::Heading { level, .. } => {
                self.start_block();
                let heading = Style::new().fg(theme::WARNING).bold();
                self.styles.push(if level == HeadingLevel::H1 { heading.underlined() } else { heading });
                if level >= HeadingLevel::H3 {
                    self.line.push(Span::styled(format!("{} ", "#".repeat(level as usize)), heading));
                }
            }
            Tag::BlockQuote(_) => {
                self.start_block();
                self.margins.push(Margin { first: None, rest: "│ ".fg(theme::MUTED) });
                self.styles.push(Style::new().fg(theme::MUTED).italic());
                self.follows = false;
            }
            Tag::CodeBlock(kind) => {
                self.start_block();
                self.code = Some((language(&kind), String::new()));
            }
            Tag::List(first) => {
                match self.lists.is_empty() {
                    true => self.start_block(),
                    false => self.end_line(),
                }
                self.lists.push(first);
            }
            Tag::Item => {
                let mark = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        *number += 1;
                        format!("{}. ", *number - 1)
                    }
                    _ => "- ".to_owned(),
                };
                let rest = " ".repeat(mark.len()).into();
                self.margins.push(Margin { first: Some(mark.fg(theme::ACCENT)), rest });
                self.follows = false;
            }
            Tag::Table(alignments) => {
                self.start_block();
                self.table = Some(Table { alignments, rows: Vec::new() });
            }
            Tag::TableHead => {
                self.start_table_row();
                self.styles.push(style.bold());
            }
            Tag::TableRow => self.start_table_row(),
            Tag::Emphasis => self.styles.push(style.italic()),
            Tag::Strong => self.styles.push(style.bold()),
            Tag::Strikethrough => self.styles.push(style.crossed_out()),
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                self.links.push((self.line.len(), dest_url.into_string()));
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock => self.end_line(),
            TagEnd::Heading(_) => {
                self.end_line();
                self.styles.pop();
            }
            TagEnd::BlockQuote(_) => {
                self.end_line();
                self.margins.pop();
                self.styles.pop();
                self.follows = true;
            }
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::List(_) => {
                self.lists.pop();
            }
            TagEnd::Item => {
                self.end_line();
                // One with nothing in it has its mark all the same.
                if self.margins.last().is_some_and(|margin| margin.first.is_some()) {
                    self.push(Row::default());
                }
                self.margins.pop();
                self.follows = true;
            }
            TagEnd::Table => self.end_table(),
            TagEnd::TableHead => {
                self.styles.pop();
            }
            TagEnd::TableCell => {
                let cell = self.take_line();
                if let Some(row) = self.table.as_mut().and_then(|table| table.rows.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.styles.pop();
            }
            TagEnd::Link | TagEnd::Image => self.end_link(),
            _ => {}
        }
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    /// What was made safe before may hold a control again: one that was written as `&#27;`.
    fn text(&mut self, raw: &str) {
        let shown = text::block(raw);
        match &mut self.code {
            Some((_, code)) => code.push_str(&shown),
            None => self.line.push(Span::styled(shown, self.style())),
        }
    }

    /// Links the text since the link's start. Where it leads is written out when it cannot be
    /// followed, and when the text would have the person think it leads elsewhere.
    fn end_link(&mut self) {
        let Some((start, target)) = self.links.pop() else { return };
        let shown = self.line.text().split_off(start);
        let address = link::address(&target);
        if let Some(address) = &address {
            self.line.link(start, address);
        }
        let is_file_said = target
            .strip_suffix(&*shown)
            .is_some_and(|folder| !shown.is_empty() && folder.starts_with("file://") && folder.ends_with('/'));
        let is_said = shown == target || is_file_said || target.strip_prefix("mailto:") == Some(&shown);
        if !is_said && (self.spelled_out || address.is_none() || shown.contains("://")) {
            self.line.push(format!(" ({})", text::line(&target)).fg(theme::MUTED));
        }
    }

    /// How many columns there are right of the margins.
    fn room(&self) -> usize {
        let margins: usize = self.margins.iter().map(|margin| margin.rest.width()).sum();
        self.width.saturating_sub(margins).max(1)
    }

    fn start_block(&mut self) {
        self.end_line();
        if std::mem::replace(&mut self.follows, true) {
            self.push(Row::default());
        }
    }

    fn take_line(&mut self) -> Row {
        let mut line = std::mem::take(&mut self.line);
        line.find_links();
        line
    }

    fn end_line(&mut self) {
        if self.line.len() > 0 {
            let line = self.take_line();
            let laid = layout::wrap(&line, self.room());
            laid.into_iter().for_each(|row| self.push(row));
            self.follows = true;
        }
    }

    /// Writes a row that is laid out already, after the margins.
    fn push(&mut self, row: Row) {
        let margins = self.margins.iter_mut().rev();
        let row = margins.fold(row, |row, margin| row.after(margin.first.take().unwrap_or(margin.rest.clone())));
        self.rows.push(row);
    }

    fn end_code(&mut self) {
        const INDENT: &str = "  ";
        let Some((language, code)) = self.code.take() else { return };
        self.push(format!("```{language}").fg(theme::MUTED).into());
        let room = self.room().saturating_sub(INDENT.len()).max(1);
        for line in code::lines(&code, &language) {
            layout::wrap(&line.into(), room).into_iter().for_each(|row| self.push(row.after(INDENT)));
        }
        self.push("```".fg(theme::MUTED).into());
    }

    fn start_table_row(&mut self) {
        self.table.iter_mut().for_each(|table| table.rows.push(Vec::new()));
    }

    fn end_table(&mut self) {
        if let Some(table) = self.table.take() {
            table.lay(self.room()).into_iter().for_each(|row| self.push(row));
        }
    }
}

impl Table {
    fn lay(self, width: usize) -> Vec<Row> {
        let count = self.alignments.len();
        let natural = |at: usize| self.rows.iter().filter_map(|row| row.get(at)).map(|cell| cell.line.width()).max();
        let mut widths: Vec<usize> = (0..count).map(|at| natural(at).unwrap_or(0).max(1)).collect();
        // A bar and a space left of each column, a space right of it, and a bar at the end.
        let room = width.saturating_sub(3 * count + 1);
        if room < count {
            // Not even a letter of each fits: the cells stand beneath each other.
            return self.rows.into_iter().flatten().flat_map(|cell| layout::wrap(&cell, width)).collect();
        }
        while widths.iter().sum::<usize>() > room {
            widths.iter_mut().max().into_iter().for_each(|widest| *widest -= 1);
        }
        let rule = |left: &str, between: &str, right: &str| {
            let columns: Vec<String> = widths.iter().map(|width| "─".repeat(width + 2)).collect();
            Row::from(format!("{left}{}{right}", columns.join(between)).fg(theme::MUTED))
        };
        let mut laid = Vec::new();
        for (at, row) in self.rows.iter().enumerate() {
            laid.push(if at == 0 { rule("┌", "┬", "┐") } else { rule("├", "┼", "┤") });
            let cells: Vec<Vec<Row>> =
                row.iter().zip(&widths).map(|(cell, width)| layout::wrap(cell, *width)).collect();
            for line in 0..cells.iter().map(Vec::len).max().unwrap_or(0) {
                let mut joined = Row::from("│".fg(theme::MUTED));
                for ((cell, width), alignment) in cells.iter().zip(&widths).zip(&self.alignments) {
                    let part = cell.get(line).cloned().unwrap_or_default();
                    let free = width.saturating_sub(part.line.width());
                    let before = match alignment {
                        Alignment::Right => free,
                        Alignment::Center => free / 2,
                        Alignment::Left | Alignment::None => 0,
                    };
                    joined.append(part.after(" ".repeat(before + 1)));
                    joined.push(" ".repeat(free - before + 1));
                    joined.push("│".fg(theme::MUTED));
                }
                laid.push(joined);
            }
        }
        laid.push(rule("└", "┴", "┘"));
        laid
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    fn shown(written: &str, width: usize) -> Vec<String> {
        rows(written, Style::new(), width, false).iter().map(|row| row.line.to_string().trim_end().to_owned()).collect()
    }

    /// Every address the page leads to.
    fn addresses(written: &str) -> Vec<String> {
        let rows = rows(written, Style::new(), 80, false);
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
        terminal.draw(|frame| layout::draw(frame, &rows, frame.area())).unwrap();
        let cells = terminal.backend().buffer().content().iter();
        let link =
            |symbol: &str| Some(symbol.strip_prefix("\x1b]8;id=")?.split_once(';')?.1.split_once('\x1b')?.0.to_owned());
        let addresses = cells.filter_map(|cell| link(cell.symbol()));
        let mut addresses: Vec<String> = addresses.collect();
        addresses.dedup();
        addresses
    }

    #[test]
    fn a_link_that_is_not_followed_has_its_address_written_out_once() {
        let written = "[docs](https://a.ro/b) <https://a.ro/c> https://a.ro/d";
        let spelled: Vec<String> =
            rows(written, Style::new(), 100, true).iter().map(|row| row.line.to_string()).collect();
        assert_eq!(spelled, ["docs (https://a.ro/b) https://a.ro/c https://a.ro/d"]);
        assert_eq!(shown(written, 100), ["docs https://a.ro/c https://a.ro/d"]);
    }

    #[test]
    fn the_marks_go_and_what_they_mean_stays() {
        let laid = rows("## Why\nIt is **so** `x` ~~no~~\nand *more*", Style::new(), 40, false);
        let texts: Vec<String> = laid.iter().map(|row| row.line.to_string()).collect();
        assert_eq!(texts, ["Why", "", "It is so x no", "and more"]);
        assert_eq!(laid[0].line.spans, [Span::styled("Why", Style::new().fg(theme::WARNING).bold())]);
        assert_eq!(laid[2].line.spans[1..4], ["so".bold(), " ".into(), "x".fg(theme::ACCENT)]);
        assert_eq!(laid[3].line.spans[1], "more".italic());
    }

    #[test]
    fn a_list_hangs_from_its_marks() {
        let written = "Do:\n\n1. one two three\n   - in it\n2. two\n\n   more\n- [x] done\n-\n\nEnd";
        let expected = [
            "Do:",
            "",
            "1. one two",
            "   three",
            "   - in it",
            "2. two",
            "",
            "   more",
            "",
            "- [x] done",
            "-",
            "",
            "End",
        ];
        assert_eq!(shown(written, 11), expected);
    }

    #[test]
    fn a_quote_has_a_bar_on_every_row() {
        assert_eq!(
            shown("> first line\n>\n> - three\n\nafter", 9),
            ["│ first", "│ line", "│", "│ - three", "", "after"]
        );
    }

    #[test]
    fn code_is_kept_as_it_is_also_before_it_ends() {
        assert_eq!(
            shown("So:\n```rust\nfn a() {\n    **b**", 40),
            ["So:", "", "```rust", "  fn a() {", "      **b**", "```"]
        );
    }

    #[test]
    fn a_table_fits_its_width() {
        let written = "| Name | Size |\n|---|--:|\n| a | 1 |\n| long name | 200 |";
        let expected = [
            "┌──────┬──────┐",
            "│ Name │ Size │",
            "├──────┼──────┤",
            "│ a    │    1 │",
            "├──────┼──────┤",
            "│ long │  200 │",
            "│ name │      │",
            "└──────┴──────┘",
        ];
        assert_eq!(shown(written, 15), expected);
        assert!(shown(written, 40)[5].starts_with("│ long name │"));
        assert_eq!(shown(written, 6)[..2], ["Name", "Size"], "too narrow for a table");
    }

    #[test]
    fn a_link_leads_where_it_says() {
        assert_eq!(shown("[the docs](https://a.ro/b) and https://c.ro.", 60), ["the docs and https://c.ro."]);
        assert_eq!(addresses("[the docs](https://a.ro/b) and https://c.ro."), ["https://a.ro/b", "https://c.ro"]);
        assert_eq!(shown("[main](src/main.rs) <a@b.ro>", 60), ["main (src/main.rs) a@b.ro"]);
        assert_eq!(
            shown("[notes.md](file:///work/notes.md) [notes](file:///work/a.md)", 60),
            ["notes.md notes (file:///work/a.md)"]
        );
        assert_eq!(
            shown("[s.md](file:///work/notes.md) [](file:///a)", 60),
            ["s.md (file:///work/notes.md)  (file:///a)"]
        );
        // One that says another address than it leads to.
        assert_eq!(shown("[https://bank.ro](https://evil.ro)", 60), ["https://bank.ro (https://evil.ro)"]);
        assert_eq!(addresses("[https://bank.ro](https://evil.ro)")[0], "https://evil.ro");
    }

    #[test]
    fn a_control_written_as_an_entity_does_not_become_one() {
        let hostile = "a&#27;]7501;state=error&#7; `b` [x](https://a.ro/&#27;]7501;state=error&#7;)\n\n```&#27;]0;c\n\u{1b}d\n```\n\
            | &#27;[2J |\n|---|\n| &#155;2J |";
        let laid = rows(hostile, Style::new(), 200, false);
        assert!(!laid.iter().any(|row| row.line.to_string().contains(char::is_control)), "{laid:?}");
        assert_eq!(addresses(hostile), ["https://a.ro/]7501;state=error"], "it leads where it is seen to");
    }
}
