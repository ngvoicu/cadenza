//! What is on the screen: laid out for its size first, and then drawn.

use cadenza_core::agent::Can;
use cadenza_core::config::AgentProfile;
use cadenza_core::engine::Shown;
use cadenza_core::menu::Menu;
use cadenza_osc7501::{Records, State};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize as _};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Padding};

use super::app::App;
use super::conversation;
use super::draft::Draft;
use super::layout::{self, Row};
use super::{sign_in, theme};

const MAX_DRAFT_LINES: usize = 8;
/// How much of a menu is seen at once.
const MENU_LINES: usize = 8;

const SEARCH_KEYS: &str = "↑↓ to go through them · ctrl+o to look in all output · esc to leave";

/// Everything there is to draw, and where.
pub struct Screen {
    conversation: Rect,
    prompt: Option<Prompt>,
    asked: Rect,
    /// The draft, or what is looked for in a menu.
    input: Rect,
    /// What there is to choose from, or what goes along with the draft.
    menu: Vec<Row>,
    choices: Rect,
    footer: Vec<Line<'static>>,
    foot: Rect,
}

/// A prompt in a block as wide as the screen.
struct Prompt {
    rows: Vec<Row>,
    /// Which of them has to be seen.
    needed: usize,
    /// What it is about has no room in it, and is to be read in the conversation.
    is_in_short: bool,
}

impl Screen {
    /// `agent` is what runs in it, for what the person is to know of that.
    pub fn of(app: &mut App, agent: &AgentProfile, area: Rect) -> Self {
        let width = area.width;
        let has_query = query(app).is_some();
        let draft = if has_query { 1 } else { app.draft.area.lines().len().min(MAX_DRAFT_LINES) };
        let menu = match (&app.menu, &app.conversation.search) {
            (Some(open), _) => menu(&open.menu, width),
            (None, Some(_)) => layout::inset(&[SEARCH_KEYS.fg(theme::MUTED).into()], width),
            (None, None) => attached(&app.draft, app.engine.can(), width),
        };
        let (prompt, left_out) = lay_prompt(app, agent, width, usize::from(area.height) / 2);
        let to_read = if prompt.as_ref().is_some_and(|prompt| prompt.is_in_short) { area.height / 5 } else { 0 };
        let rows = |rows: usize| u16::try_from(rows).unwrap_or(u16::MAX);
        let [conversation, asked, input, choices, foot] = Layout::vertical([
            Constraint::Min(to_read),
            Constraint::Max(prompt.as_ref().map_or(0, |prompt| rows(prompt.rows.len() + 2))),
            Constraint::Length(rows(draft + 2)),
            Constraint::Length(rows(menu.len())),
            Constraint::Length(2),
        ])
        .areas(area);

        app.conversation.lay_out(app.engine.transcript(), left_out, conversation.width, conversation.height);
        let footer = app.footer.lines(app.engine.name(), app.engine.settings(), app.engine.usage(), width);
        Self { conversation, prompt, asked, input, menu, choices, footer, foot }
    }

    pub fn draw(self, app: &App, records: &Records, frame: &mut Frame) {
        let seen: Vec<&Row> = app.conversation.seen(self.conversation.height).collect();
        layout::draw(frame, seen.iter().copied(), self.conversation);
        for (row, bytes, is_at) in app.conversation.found(self.conversation.height) {
            let style = Style::new().fg(Color::Black).bg(if is_at { theme::WARNING } else { theme::MUTED });
            let area = self.conversation.rows().nth(row).unwrap_or_default();
            layout::mark(frame, seen[row], bytes, style, area);
        }
        if let Some(Prompt { rows, needed, .. }) = &self.prompt {
            let block =
                Block::new().padding(Padding::uniform(1)).style(Style::new().fg(theme::TEXT).bg(theme::PENDING_BG));
            let within = block.inner(self.asked);
            // A prompt too tall for the screen shows where the person is in it.
            let above = (needed + 1).saturating_sub(within.height.into());
            frame.render_widget(block, self.asked);
            layout::draw(frame, &rows[above.min(rows.len())..], within);
        }

        let has_keys = !app.is_on_prompt();
        let query = query(app);
        let title = query.as_ref().map(|(title, _)| title.clone().fg(theme::ACCENT));
        let border = border([title, label(app, records)], if has_keys { theme::RULE } else { theme::DIM });
        if let Some((_, query)) = query {
            draw_query(frame, query, border, has_keys, self.input);
        } else {
            let within = border.inner(self.input);
            frame.render_widget(border, self.input);
            frame.render_widget(&app.draft.area, within);
        }
        layout::draw(frame, &self.menu, self.choices);
        frame.render_widget(Text::from(self.footer), self.foot);
    }
}

/// Draws a choice that is made before there is anything else, in `place`.
pub fn choose<T>(frame: &mut Frame, title: &str, menu: &Menu<T>, place: Line) {
    let choices = self::menu(menu, frame.area().width);
    let [opening, input, listed, foot] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(3),
        Constraint::Length(u16::try_from(choices.len()).unwrap_or(u16::MAX)),
        Constraint::Length(2),
    ])
    .areas(frame.area());
    let opening_rows = layout::inset(
        &["cadenza".fg(theme::ACCENT).bold().into(), "↑↓ choose · enter start · esc leave".fg(theme::DIM).into()],
        opening.width,
    );
    layout::draw(frame, &opening_rows, opening);
    draw_query(frame, menu.query(), border([Some(title.to_owned().fg(theme::ACCENT)), None], theme::RULE), true, input);
    layout::draw(frame, &choices, listed);
    frame.render_widget(place, foot);
}

/// What the person looks for, in place of the draft, and what it is they look through.
fn query(app: &App) -> Option<(String, &str)> {
    if let Some(open) = &app.menu {
        return Some((open.title.clone()?, open.menu.query()));
    }
    let search = app.conversation.search.as_ref()?;
    let place = match search.place() {
        Some((at, count)) => format!(" · {at}/{count}"),
        None if search.query().is_empty() => String::new(),
        None => " · nothing like it".to_owned(),
    };
    Some((format!("Search{place}"), search.query()))
}

/// The lines above and below what the person writes, with what is said on the first.
fn border(labels: [Option<Span<'static>>; 2], color: Color) -> Block<'static> {
    let block = Block::new().borders(Borders::TOP | Borders::BOTTOM).border_style(color);
    let labels = labels.into_iter().flatten();
    labels.fold(block, |block, label| block.title(Line::from(vec!["── ".fg(color), label, " ".into()])))
}

/// Draws what is looked for in a menu, where the draft is otherwise.
fn draw_query(frame: &mut Frame, query: &str, border: Block, has_keys: bool, area: Rect) {
    let within = border.inner(area);
    let cursor = if has_keys { Style::new().reversed() } else { Style::new() };
    frame.render_widget(border, area);
    frame.render_widget(Line::from(vec![query.into(), Span::styled(" ", cursor)]), within);
}

/// What goes along with the draft to an agent that `can` this much, if anything does.
fn attached(draft: &Draft, can: Can, width: u16) -> Vec<Row> {
    let attached = draft.attached();
    if attached.is_empty() {
        return Vec::new();
    }
    let mut line = Line::from("goes along: ".fg(theme::MUTED));
    for (at, attached) in attached.iter().enumerate() {
        line.push_span(if at == 0 { "" } else { ", " }.fg(theme::MUTED));
        line.push_span(attached.name.clone());
        line.push_span(format!(" ({})", attached.kind(can)).fg(theme::MUTED));
    }
    line.push_span(" · erase its name to leave it out".fg(theme::MUTED));
    layout::inset(&[line.into()], width)
}

/// What a menu lists, around what is chosen in it.
fn menu<T>(menu: &Menu<T>, width: u16) -> Vec<Row> {
    let found = menu.found();
    let (chosen, first) = menu.place(MENU_LINES);
    let seen = || found.iter().enumerate().skip(first).take(MENU_LINES);
    let most = usize::from(width) * 2 / 5;
    let names = seen().map(|(_, item)| Line::from(&*item.name).width()).max().unwrap_or(0).min(most);
    let rows = seen().map(|(at, item)| {
        let (mark, color) = if at == chosen { ("→ ", theme::ACCENT) } else { ("  ", Color::Reset) };
        let current = if item.is_current { "✓ " } else { "" };
        let gap = " ".repeat(names.saturating_sub(Line::from(&*item.name).width()) + 2);
        Line::from(vec![
            format!("{mark}{}{gap}", item.name).fg(color),
            current.fg(theme::SUCCESS),
            item.detail.clone().fg(theme::MUTED),
        ])
        .into()
    });
    let mut rows: Vec<Row> = rows.collect();
    let count = match found.len() {
        0 => "nothing like it".to_owned(),
        count if count > MENU_LINES => format!("{}/{count}", chosen + 1),
        _ => return rows,
    };
    rows.push(format!("  {count}").fg(theme::DIM).into());
    rows
}

/// What waits for the person, if anything does, and the entry of the conversation that is shown in
/// it and not there. A tool call that takes more than `most` rows is left there, where all of it
/// can be gone through.
fn lay_prompt(app: &mut App, agent: &AgentProfile, width: u16, most: usize) -> (Option<Prompt>, Option<usize>) {
    let has_keys = app.is_on_prompt();
    let Some(shown) = app.engine.prompt() else { return (None, None) };
    let Shown { heading, said, call, rows: choices, runs, problem, is_yours } = shown;
    let lay =
        |text: &str, style: Style| layout::wrap(&Line::from(text.to_owned()).style(style).into(), layout::inner(width));
    let mut rows: Vec<Row> = said.lines().flat_map(|line| lay(line, Style::new().bold())).collect();
    let mut is_in_short = false;
    if let Some(at) = call {
        let asked = app.conversation.asked(app.engine.transcript(), at, width);
        if asked.len() > most {
            rows.extend(conversation::asked_in_short(app.engine.transcript(), at, width));
            rows.extend(lay("all of it is above · pgup pgdn go through it", Style::new().fg(theme::MUTED)));
            is_in_short = true;
        } else {
            rows.extend_from_slice(asked);
        }
    }
    rows.push(Row::default());
    rows.extend(lay(&heading, Style::new().fg(theme::WARNING).bold()));
    let mut current = None;
    for choice in &choices {
        let marked = choice.is_current && has_keys;
        let (mark, style) = if marked { ("→", Style::new().fg(theme::ACCENT)) } else { (" ", Style::new()) };
        rows.extend(lay(&format!("{mark} {}", choice.text), style));
        let muted = Style::new().fg(theme::MUTED);
        rows.extend(choice.details.iter().flat_map(|detail| lay(&format!("    {detail}"), muted)));
        current = current.or(marked.then(|| rows.len() - 1));
    }
    let runs = runs.map(|with| sign_in::preview(agent, with)).unwrap_or_default();
    rows.extend(runs.iter().flat_map(|line| lay(&format!("    {line}"), Style::new().fg(theme::MUTED))));
    rows.extend(problem.iter().flat_map(|problem| lay(problem, Style::new().fg(theme::ERROR))));
    rows.push(Row::default());
    let keys = match (is_yours, has_keys) {
        (true, true) => "↑↓ choose · enter confirm · tab to your text",
        (true, false) => "tab to answer",
        (false, _) => "esc stops the work",
    };
    rows.extend(lay(keys, Style::new().fg(theme::MUTED)));
    let needed = current.unwrap_or(rows.len() - 1);
    (Some(Prompt { rows, needed, is_in_short }), call.filter(|_| !is_in_short))
}

/// What the agent is at, in the words the terminal is told too.
fn label(app: &App, records: &Records) -> Option<Span<'static>> {
    if let Some(notice) = app.engine.notice() {
        return Some(notice.to_owned().fg(theme::WARNING));
    }
    let root = records.get(&None).map(|record| &record.report);
    let said = root.and_then(|report| report.msg.as_ref()).map(|msg| msg.as_str().to_owned());
    let (state, color): (Option<String>, Color) = match root.map(|report| report.state) {
        None => (Some(format!("{} starting", app.spinner())), theme::DIM),
        Some(State::Working { progress }) => {
            let progress = progress.map(|percent| format!(" · {}%", percent.get())).unwrap_or_default();
            let doing = said.as_deref().unwrap_or("working");
            (Some(format!("{} {doing}{progress}", app.spinner())), theme::ACCENT)
        }
        Some(State::Blocked { .. }) => (Some("waits for you".to_owned()), theme::WARNING),
        Some(State::Error) => (Some(said.unwrap_or_else(|| "failed".to_owned())), theme::ERROR),
        Some(State::Idle | State::Done) => (None, theme::DIM),
    };
    let subagents = match records.keys().flatten().count() {
        0 => None,
        1 => Some("1 subagent".to_owned()),
        count => Some(format!("{count} subagents")),
    };
    let parts: Vec<String> = state.into_iter().chain(subagents).collect();
    (!parts.is_empty()).then(|| parts.join(" · ").fg(color))
}
