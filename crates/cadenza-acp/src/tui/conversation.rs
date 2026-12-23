//! The conversation as it is shown.

use std::ops::Range;

use cadenza_core::agent::{Level, Speaker};
use cadenza_core::text;
use cadenza_core::transcript::{Entry, Kind, Transcript};
use ratatui::style::{Style, Stylize as _};
use ratatui::text::Line;

use super::layout::{self, Row};
use super::search::Search;
use super::{markdown, theme, tool};

const KEYS: &str = "/ commands · esc stop · ctrl+c clear/exit · ctrl+o expand · shift+tab effort · ctrl+t mode";

#[derive(Debug)]
pub struct Conversation {
    /// Its entries as they were last laid out, each where the transcript has it.
    laid: Vec<Laid>,
    /// The tool call the person is being asked about, as it is shown with the question.
    asked: Laid,
    /// Which entry that is, when it is shown with the question instead of here.
    left_out: Option<usize>,
    /// Tool calls show all there is of them.
    is_expanded: bool,
    /// Links have their addresses written after them.
    is_spelled_out: bool,
    /// How many lines above its end the view is.
    scrolled: usize,
    /// How wide it was laid out last, and in how many lines.
    measured: (u16, usize),
    /// What is looked for in it.
    pub search: Option<Search>,
}

/// What came of laying an entry out. It stands until the entry or the width is another.
#[derive(Debug, Default)]
struct Laid {
    of: (u64, u16),
    rows: Vec<Row>,
}

impl Laid {
    fn keep(&mut self, of: (u64, u16), rows: impl FnOnce() -> Vec<Row>) {
        if self.of != of {
            *self = Self { of, rows: rows() };
        }
    }
}

impl Conversation {
    /// In a terminal where links are followed or not.
    pub fn new(are_links_followed: bool) -> Self {
        Self {
            laid: Vec::new(),
            asked: Laid::default(),
            left_out: None,
            is_expanded: false,
            is_spelled_out: !are_links_followed,
            scrolled: 0,
            measured: (0, 0),
            search: None,
        }
    }

    /// Shows all there is of the tool calls, or again only what tells most.
    pub fn expand(&mut self) {
        self.is_expanded = !self.is_expanded;
        (self.laid, self.asked, self.measured) = (Vec::new(), Laid::default(), (0, 0));
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scrolled += lines;
    }

    pub fn scroll_down(&mut self, lines: usize) {
        self.scrolled = self.scrolled.saturating_sub(lines);
    }

    pub fn scroll_to_end(&mut self) {
        self.scrolled = 0;
    }

    /// Lays out the entries of `transcript` that have changed, but for the one that is `left_out`,
    /// to be seen in `height` rows of `width` columns.
    pub fn lay_out(&mut self, transcript: &Transcript, left_out: Option<usize>, width: u16, height: u16) {
        let entries = transcript.entries();
        self.left_out = left_out;
        self.laid.resize_with(entries.len(), Laid::default);
        for (at, (laid, entry)) in self.laid.iter_mut().zip(entries).enumerate() {
            if Some(at) != left_out {
                laid.keep((entry.revision, width), || lay(entry, width, self.is_expanded, self.is_spelled_out));
            }
        }
        let count = self.rows().count();
        let (was_width, was_count) = std::mem::replace(&mut self.measured, (width, count));
        if self.scrolled > 0 && was_width == width {
            // What comes after what the person reads does not move it.
            self.scrolled = (self.scrolled + count).saturating_sub(was_count);
        }
        let height = usize::from(height);
        self.scrolled = self.scrolled.min(count.saturating_sub(height));

        let shown = self.laid.iter().enumerate().filter(|(at, _)| Some(*at) != left_out);
        let to_see = self.search.as_mut().and_then(|search| search.look(shown.map(|(at, laid)| (at, &*laid.rows))));
        if let Some((entry, row)) = to_see {
            let row = self.start_of(entry) + row;
            let first = self.first_seen(height);
            if !(first..first + height).contains(&row) {
                self.scrolled = count.saturating_sub(row.saturating_sub(height / 2) + height);
            }
        }
    }

    /// The rows that are seen in `height` of them.
    pub fn seen(&self, height: u16) -> impl Iterator<Item = &Row> {
        self.rows().skip(self.first_seen(height.into())).take(height.into())
    }

    /// What was found in the rows that are seen in `height` of them: which row, which bytes of it,
    /// and whether it is what the person is at.
    pub fn found(&self, height: u16) -> impl Iterator<Item = (usize, &Range<usize>, bool)> {
        let first = self.first_seen(height.into());
        let found = self.search.iter().flat_map(Search::found);
        found.filter_map(move |(entry, row, bytes, is_at)| {
            let row = (self.start_of(entry) + row).checked_sub(first)?;
            (row < usize::from(height)).then_some((row, bytes, is_at))
        })
    }

    /// Looks for something in what is shown, from the end of what is seen up.
    pub fn begin_search(&mut self) {
        let mut last = self.measured.1.saturating_sub(self.scrolled + 1);
        let mut from = (0, 0);
        for (entry, laid) in self.laid.iter().enumerate().filter(|(at, _)| Some(*at) != self.left_out) {
            from = (entry, last);
            if last < laid.rows.len() {
                break;
            }
            last -= laid.rows.len();
        }
        self.search = Some(Search::from(from));
    }

    fn first_seen(&self, height: usize) -> usize {
        self.measured.1.saturating_sub(self.scrolled + height)
    }

    /// How many rows there are before those of `entry`.
    fn start_of(&self, entry: usize) -> usize {
        let before = self.laid.iter().enumerate().take(entry).filter(|(at, _)| Some(*at) != self.left_out);
        before.map(|(_, laid)| laid.rows.len()).sum()
    }

    /// The tool call `at` in `transcript`, laid out for the question about it.
    pub fn asked(&mut self, transcript: &Transcript, at: usize, width: u16) -> &[Row] {
        if let Some(Entry { kind: Kind::Tool(call), revision, .. }) = transcript.entries().get(at) {
            self.asked.keep((*revision, width), || wrapped(tool::asked(call, self.is_expanded), width));
        }
        &self.asked.rows
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        let shown = self.laid.iter().enumerate().filter(|(at, _)| Some(*at) != self.left_out);
        shown.flat_map(|(_, laid)| &laid.rows)
    }
}

/// The tool call `at` in `transcript`, for a question that has no room for all of it.
pub fn asked_in_short(transcript: &Transcript, at: usize, width: u16) -> Vec<Row> {
    match transcript.entries().get(at).map(|entry| &entry.kind) {
        Some(Kind::Tool(call)) => wrapped(tool::asked_in_short(call), width),
        _ => Vec::new(),
    }
}

fn wrapped(lines: Vec<Line<'static>>, width: u16) -> Vec<Row> {
    lines.into_iter().flat_map(|line| layout::wrap(&line.into(), layout::inner(width))).collect()
}

fn lay(entry: &Entry, width: u16, is_expanded: bool, is_spelled_out: bool) -> Vec<Row> {
    let written = |style: Style| -> Vec<Row> {
        let text = text::block(&entry.text);
        text.trim_matches('\n').lines().map(|line| Line::from(line.to_owned()).style(style).into()).collect()
    };
    let markdown = |style: Style| markdown::rows(&entry.text, style, layout::inner(width), is_spelled_out);
    let mut background = None;
    let mut rows = match &entry.kind {
        Kind::Opening(servers) => {
            let name = format!(" · {}", entry.text).fg(theme::DIM);
            let mut rows: Vec<Row> =
                vec![Line::from(vec!["cadenza".fg(theme::ACCENT).bold(), name]).into(), KEYS.fg(theme::DIM).into()];
            if !servers.is_empty() {
                rows.push(format!("mcp · {}", servers.join(", ")).fg(theme::DIM).into());
            }
            rows
        }
        Kind::Said(Speaker::Person, _) => {
            background = Some(theme::PERSON_BG);
            written(Style::new().fg(theme::TEXT))
        }
        Kind::Said(Speaker::Agent, _) => markdown(Style::new()),
        Kind::Said(Speaker::Thought, _) => markdown(Style::new().fg(theme::DIM).italic()),
        Kind::Tool(call) => {
            background = Some(tool::background(call));
            tool::lines(call, is_expanded).into_iter().map(Row::from).collect()
        }
        Kind::Message(_, between) => {
            let mut rows = markdown(Style::new().fg(theme::DIM));
            rows.insert(0, between.clone().fg(theme::ACCENT).into());
            rows
        }
        Kind::Notice(Level::Info) => written(Style::new().fg(theme::DIM)),
        Kind::Notice(Level::Warning) => written(Style::new().fg(theme::WARNING)),
        Kind::Notice(Level::Error) | Kind::Error => written(Style::new().fg(theme::ERROR)),
    };
    if let (Some(of), Some(first)) = (&entry.of, rows.first_mut()) {
        *first = std::mem::take(first).after(format!("[{of}] ").fg(theme::ACCENT));
    }
    let mut laid = match background {
        Some(background) => layout::block(&rows, width, background),
        None => layout::inset(&rows, width),
    };
    laid.push(Row::default());
    laid
}

#[cfg(test)]
mod tests {
    use cadenza_core::agent::Update;
    use cadenza_core::session::Session;
    use cadenza_core::tool::{ToolCall, ToolChange, ToolContent};

    use super::*;

    /// The lines after the opening, without the empty ones and the space around the others.
    fn shown(conversation: &mut Conversation, transcript: &Transcript, width: u16) -> Vec<String> {
        conversation.lay_out(transcript, None, width, 1);
        let rows = conversation.laid[1..].iter().flat_map(|laid| &laid.rows);
        rows.map(|row| row.line.to_string().trim().to_owned()).filter(|line| !line.is_empty()).collect()
    }

    fn begun() -> Transcript {
        let mut transcript = Transcript::default();
        transcript.begin("agent", Vec::new());
        transcript
    }

    #[test]
    fn it_is_laid_out_again_when_the_width_or_what_there_is_changes() {
        let (mut conversation, mut transcript) = (Conversation::new(true), begun());
        transcript.person("one two three and a word", None);
        assert_eq!(shown(&mut conversation, &transcript, 100), ["one two three and a word"]);
        assert_eq!(shown(&mut conversation, &transcript, 12), ["one two", "three and", "a word"]);

        let call = ToolCall { title: "ls".to_owned(), ..ToolCall::unknown("1".into()) };
        transcript.apply(&"s".into(), &Session::new(None), &Update::Tool(call));
        assert_eq!(shown(&mut conversation, &transcript, 100)[1..], ["ls"]);
        let content = Some(vec![ToolContent::Text("a.txt".to_owned())]);
        let change = Update::ToolChanged("1".into(), ToolChange { content, ..ToolChange::default() });
        transcript.apply(&"s".into(), &Session::new(None), &change);
        assert_eq!(shown(&mut conversation, &transcript, 100)[1..], ["ls", "a.txt"]);

        // All of another one is there before the next frame.
        transcript.begin("agent", Vec::new());
        transcript.person("Another", None);
        transcript.error("Broken");
        assert_eq!(shown(&mut conversation, &transcript, 100), ["Another", "Broken"]);
    }

    #[test]
    fn a_question_shows_the_call_it_is_about_and_not_the_one_before() {
        let (mut conversation, mut transcript) = (Conversation::new(true), begun());
        for (id, title) in [("1", "ls"), ("2", "rm a")] {
            let call = ToolCall { title: title.to_owned(), ..ToolCall::unknown(id.into()) };
            transcript.apply(&"s".into(), &Session::new(None), &Update::Tool(call));
        }
        for (at, title) in [(1, "ls"), (2, "rm a"), (1, "ls")] {
            let asked = conversation.asked(&transcript, at, 40);
            assert_eq!(asked.iter().map(Row::text).collect::<Vec<_>>(), [title]);
        }
    }

    #[test]
    fn what_is_seen_is_the_end_until_it_is_scrolled_and_never_past_the_start() {
        let (mut conversation, mut transcript) = (Conversation::new(true), begun());
        (1..=9).for_each(|n| transcript.error(&n.to_string()));
        let mut seen = |scroll: usize| {
            conversation.scroll_up(scroll);
            conversation.lay_out(&transcript, None, 40, 2);
            conversation.seen(2).map(|row| row.line.to_string().trim().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(seen(0), ["9", ""]);
        assert_eq!(seen(2), ["8", ""]);
        assert_eq!(seen(1000)[0], "cadenza · agent");
        assert_eq!(seen(0)[0], "cadenza · agent", "it stays where it is");
    }

    #[test]
    fn what_is_read_stays_where_it_is_while_more_comes() {
        let (mut conversation, mut transcript) = (Conversation::new(true), begun());
        (1..=9).for_each(|n| transcript.error(&n.to_string()));
        let seen = |conversation: &mut Conversation, transcript: &Transcript| {
            conversation.lay_out(transcript, None, 40, 2);
            conversation.seen(2).map(|row| row.line.to_string().trim().to_owned()).collect::<Vec<_>>()
        };
        seen(&mut conversation, &transcript);
        conversation.scroll_up(4);
        assert_eq!(seen(&mut conversation, &transcript), ["7", ""]);
        transcript.error("10");
        assert_eq!(seen(&mut conversation, &transcript), ["7", ""]);
        conversation.scroll_to_end();
        transcript.error("11");
        assert_eq!(seen(&mut conversation, &transcript), ["11", ""]);
    }

    #[test]
    fn a_search_shows_where_it_is_and_stays_there_while_more_comes() {
        let (mut conversation, mut transcript) = (Conversation::new(true), begun());
        for n in 1..=9 {
            transcript.error(&format!("{n} the parser reads"));
        }
        // What is found in the rows that are seen: which row, what it says there, and if it is here.
        let found = |conversation: &mut Conversation, transcript: &Transcript| {
            conversation.lay_out(transcript, None, 14, 3);
            let rows: Vec<Row> = conversation.seen(3).cloned().collect();
            let found =
                conversation.found(3).map(|(row, at, is_here)| (row, rows[row].text()[at.clone()].to_owned(), is_here));
            (rows[0].text().trim().to_owned(), found.collect::<Vec<_>>())
        };
        found(&mut conversation, &transcript);
        conversation.begin_search();
        conversation.search.as_mut().unwrap().set_query("Parser reads".to_owned());
        let last = ("9 the parser".to_owned(), vec![(0, "parser".to_owned(), true), (1, "reads".to_owned(), true)]);
        assert_eq!(found(&mut conversation, &transcript), last);
        conversation.search.as_mut().unwrap().go(false);
        let first = found(&mut conversation, &transcript);
        assert_eq!(conversation.search.as_ref().unwrap().place(), Some((1, 9)));
        assert!(first.1.iter().any(|(_, _, is_here)| *is_here), "{first:?}");
        transcript.error("10 the parser reads");
        assert_eq!(found(&mut conversation, &transcript), first);
        assert_eq!(conversation.search.as_ref().unwrap().place(), Some((1, 10)));
    }

    #[test]
    fn a_call_that_is_shown_with_its_question_is_left_out_here() {
        let (mut conversation, mut transcript) = (Conversation::new(true), begun());
        let call = ToolCall { title: "rm a".to_owned(), ..ToolCall::unknown("1".into()) };
        transcript.apply(&"s".into(), &Session::new(None), &Update::Tool(call));
        let at = transcript.place_of(&"s".into(), &"1".into());
        assert_eq!(at, Some(1));
        assert_eq!(conversation.asked(&transcript, 1, 40).len(), 1);
        let mut has_call = |left_out| {
            conversation.lay_out(&transcript, left_out, 40, 50);
            conversation.seen(50).any(|row| row.line.to_string().contains("rm a"))
        };
        assert!(!has_call(at));
        assert!(has_call(None));
    }
}
