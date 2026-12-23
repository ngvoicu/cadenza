//! Lays styled lines out in a width.

use std::ops::Range;
use std::rc::Rc;

use ratatui::Frame;
use ratatui::buffer::CellDiffOption;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use textwrap::WordSplitter;

use super::{link, theme};

/// A styled line, and the parts of it that lead to a web address.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub line: Line<'static>,
    links: Vec<Link>,
    /// It starts within a word, which the row before had no room for.
    pub is_within_word: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Link {
    /// The bytes of the line's text it is shown as.
    at: Range<usize>,
    address: Rc<str>,
}

impl<T: Into<Line<'static>>> From<T> for Row {
    /// The addresses written out in it lead where they say.
    fn from(line: T) -> Self {
        let mut row = Self { line: line.into(), ..Self::default() };
        row.find_links();
        row
    }
}

impl Row {
    /// Its text, with its line breaks, which a line's own way to say itself leaves out.
    pub fn text(&self) -> String {
        self.line.spans.iter().map(|span| &*span.content).collect()
    }

    /// How many bytes of text it has.
    pub fn len(&self) -> usize {
        self.line.spans.iter().map(|span| span.content.len()).sum()
    }

    pub fn push(&mut self, span: impl Into<Span<'static>>) {
        self.line.spans.push(span.into());
    }

    /// Makes what it has from `start` on lead to `address`.
    pub fn link(&mut self, start: usize, address: &str) {
        self.links.push(Link { at: start..self.len(), address: address.into() });
    }

    /// Makes the addresses written out in it lead where they say, but for those in a link already.
    pub fn find_links(&mut self) {
        for (at, address) in link::find(&self.text()) {
            if !self.links.iter().any(|link| link.at.start < at.end && at.start < link.at.end) {
                self.links.push(Link { at, address: address.into() });
            }
        }
    }

    pub fn append(&mut self, other: Self) {
        let start = self.len();
        self.line.spans.extend(other.line.spans);
        self.links.extend(
            other.links.into_iter().map(|link| Link { at: start + link.at.start..start + link.at.end, ..link }),
        );
    }

    /// It with `span` before it.
    pub fn after(self, span: impl Into<Span<'static>>) -> Self {
        let line = Line::from(span.into()).style(self.line.style);
        let mut row = Self { line, links: Vec::new(), is_within_word: self.is_within_word };
        row.append(self);
        row
    }

    fn cut(&self, range: Range<usize>) -> Self {
        let mut before = 0;
        let spans = self.line.spans.iter().filter_map(|span| {
            let within = |at: usize| at.saturating_sub(before).min(span.content.len());
            let part = &span.content[within(range.start)..within(range.end)];
            before += span.content.len();
            (!part.is_empty()).then(|| Span::styled(part.to_owned(), span.style))
        });
        let line = Line::from(spans.collect::<Vec<_>>()).style(self.line.style);
        let within = |at: usize| at.clamp(range.start, range.end) - range.start;
        let links =
            self.links.iter().map(|link| Link { at: within(link.at.start)..within(link.at.end), ..link.clone() });
        Self { line, links: links.filter(|link| !link.at.is_empty()).collect(), is_within_word: self.is_within_word }
    }
}

/// How much of a width is left for text that is a column in from both sides.
pub fn inner(width: u16) -> usize {
    usize::from(width.saturating_sub(2).max(1))
}

/// The rows `row` takes in `width` columns, broken at its line breaks and between words where it
/// can be. A web address is broken only where it is wider than all of them: some terminals open
/// what stands on one row.
pub fn wrap(row: &Row, width: usize) -> Vec<Row> {
    let text = row.text();
    let mut at = 0;
    let splitter = WordSplitter::Custom(|word| match word.contains("://") {
        true => Vec::new(),
        false => WordSplitter::HyphenSplitter.split_points(word),
    });
    let parts = textwrap::wrap(&text, textwrap::Options::new(width).word_splitter(splitter));
    let rows = parts.iter().map(|part| {
        // Between two rows there is only what they were broken at.
        let start = at + text[at..].find(&**part).unwrap_or(0);
        let is_within_word = if start == 0 { row.is_within_word } else { start == at };
        at = start + part.len();
        Row { is_within_word, ..row.cut(start..at) }
    });
    rows.collect()
}

/// `rows` laid out a column in from both sides of `width`.
pub fn inset(rows: &[Row], width: u16) -> Vec<Row> {
    rows.iter().flat_map(|row| wrap(row, inner(width))).map(|row| row.after(" ")).collect()
}

/// `rows` laid out on `background`, which goes from side to side and a row above and below.
pub fn block(rows: &[Row], width: u16, background: Color) -> Vec<Row> {
    let mut laid = inset(rows, width);
    laid.insert(0, Row::default());
    laid.push(Row::default());
    for row in &mut laid {
        // A line has its background only where it has text.
        let rest = usize::from(width).saturating_sub(row.line.width());
        row.push(" ".repeat(rest));
        row.line.style = Style::new().bg(background).patch(row.line.style);
    }
    laid
}

/// Draws `rows` from the top of `area`, their links as links.
pub fn draw<'a>(frame: &mut Frame, rows: impl IntoIterator<Item = &'a Row>, area: Rect) {
    // The link that the row before ended with, and its id.
    let mut last: Option<(&Rc<str>, String)> = None;
    for (row, area) in rows.into_iter().zip(area.rows()) {
        frame.render_widget(&row.line, area);
        let text = row.text();
        let mut links = Vec::new();
        for link in &row.links {
            let columns = |to: usize| u16::try_from(Line::from(&text[..to]).width()).unwrap_or(u16::MAX);
            let end = area.x.saturating_add(columns(link.at.end)).min(area.right());
            let mut x = area.x.saturating_add(columns(link.at.start));
            // Where it starts on the screen tells it from every other, and is the same as long as
            // nothing moves. One that is broken goes on from the row before.
            let goes_on = last.as_ref().filter(|(address, _)| Rc::ptr_eq(address, &link.address));
            let id = goes_on.map_or_else(|| format!("{x}-{}", area.y), |(_, id)| id.clone());
            while x < end {
                let cell = &mut frame.buffer_mut()[(x, area.y)];
                let width = u16::try_from(Span::raw(cell.symbol()).width()).unwrap_or(1).max(1);
                let shown = link::sequence(cell.symbol(), &link.address, &id);
                cell.set_symbol(&shown).set_style(Style::new().fg(theme::LINK).underlined());
                if let Some(width) = std::num::NonZeroU16::new(width) {
                    cell.set_diff_option(CellDiffOption::ForcedWidth(width));
                }
                x += width;
            }
            links.push((&link.address, id));
        }
        last = links.pop();
    }
}

/// Marks the bytes `at` of the row drawn in `area`.
pub fn mark(frame: &mut Frame, row: &Row, at: &Range<usize>, style: Style, area: Rect) {
    let text = row.text();
    let columns = |to: usize| u16::try_from(Line::from(&text[..to]).width()).unwrap_or(u16::MAX);
    let start = area.x.saturating_add(columns(at.start));
    let marked = Rect { x: start, width: columns(at.end).saturating_sub(columns(at.start)), ..area };
    frame.buffer_mut().set_style(marked.intersection(area), style);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Stylize as _;

    use super::*;

    fn texts(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|row| row.line.to_string()).collect()
    }

    #[test]
    fn a_broken_line_keeps_the_style_of_each_word() {
        let row = Row::from(Line::from(vec!["  read ".bold(), "src/main.rs".red(), " and more".into()]));
        let laid = wrap(&row, 14);
        assert_eq!(texts(&laid), ["  read", "src/main.rs", "and more"]);
        assert_eq!(laid[0].line.spans, ["  read".bold()]);
        assert_eq!(laid[1].line.spans, ["src/main.rs".red()]);
        assert_eq!(wrap(&Row::default(), 5).len(), 1, "an empty line is a line");
    }

    #[test]
    fn a_web_address_is_kept_whole_where_it_can_be() {
        assert_eq!(texts(&wrap(&"at well-known".into(), 8)), ["at well-", "known"]);
        assert_eq!(texts(&wrap(&"at https://a-b.ro/c-d".into(), 18)), ["at", "https://a-b.ro/c-d"]);
    }

    #[test]
    fn a_word_too_wide_is_broken_and_nothing_is_lost() {
        let laid = wrap(&"ab 日本語日本語 ab".into(), 5);
        assert_eq!(texts(&laid).concat(), "ab日本語日本語ab");
        assert!(laid.iter().all(|row| row.line.width() <= 5), "{laid:?}");
    }

    #[test]
    fn a_block_is_as_wide_as_the_screen_on_every_line() {
        let laid = block(&["one two".into(), Row::default()], 6, Color::Red);
        assert_eq!(laid.len(), 5);
        assert!(laid.iter().all(|row| row.line.width() == 6 && row.line.style.bg == Some(Color::Red)), "{laid:?}");
    }

    /// Each cell of the first two lines that leads somewhere, with what it shows and the link's id.
    fn links(terminal: &Terminal<TestBackend>) -> Vec<(u16, u16, String, String)> {
        let buffer = terminal.backend().buffer();
        let cells = (0..2).flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)));
        cells
            .filter_map(|(x, y)| {
                let (id, shown) = buffer[(x, y)].symbol().strip_prefix("\x1b]8;id=")?.split_once(';')?;
                let shown = shown.strip_prefix("https://a.ro/b\x1b\\")?.strip_suffix("\x1b]8;;\x1b\\")?;
                Some((x, y, shown.to_owned(), id.to_owned()))
            })
            .collect()
    }

    #[test]
    fn a_link_leads_there_from_every_row_it_is_broken_over_and_from_nowhere_else() {
        let mut terminal = Terminal::new(TestBackend::new(12, 2)).unwrap();
        let mut row = Row::from("is ");
        row.push("日 it");
        row.link(3, "https://a.ro/b");
        row.push(" or");
        let rows = inset(&[row], 8);
        terminal.draw(|frame| draw(frame, &rows, frame.area())).unwrap();
        let expected = [(4, 0, "日"), (1, 1, "i"), (2, 1, "t")];
        let expected = expected.map(|(x, y, shown)| (x, y, shown.to_owned(), "4-0".to_owned()));
        assert_eq!(links(&terminal), expected, "{rows:?}");
        assert_eq!(terminal.backend().buffer()[(4, 1)].symbol(), "o", "what follows stays where it is");

        terminal.draw(|frame| draw(frame, &[Row::from("other text")], frame.area())).unwrap();
        assert_eq!(links(&terminal), [], "what is drawn over a link is none");
    }

    #[test]
    fn two_links_to_one_address_are_two_links() {
        let mut terminal = Terminal::new(TestBackend::new(40, 2)).unwrap();
        let rows = [Row::from("https://a.ro/b https://a.ro/b"), Row::from("https://a.ro/b")];
        terminal.draw(|frame| draw(frame, &rows, frame.area())).unwrap();
        let mut ids: Vec<String> = links(&terminal).into_iter().map(|(.., id)| id).collect();
        ids.dedup();
        assert_eq!(ids, ["0-0", "15-0", "0-1"]);
    }
}
