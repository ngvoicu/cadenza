//! Draws the screen.

use agent_client_protocol::v1::schema::{SessionId, ToolCallId};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize as _};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Padding};

use crate::app::{App, Shown};
use crate::layout::{self, Row};
use crate::menu::Menu;
use crate::status::State;
use crate::theme;

const MAX_DRAFT_LINES: usize = 8;
/// How much of a menu is seen at once.
const MENU_LINES: usize = 8;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let width = frame.area().width;
    let query = app.menu.as_ref().and_then(|open| Some((open.title.clone()?, open.menu.query().to_owned())));
    let draft = if query.is_some() { 1 } else { app.draft.lines().len().min(MAX_DRAFT_LINES) };
    let draft = u16::try_from(draft).unwrap_or(1) + 2;
    let menu = app.menu.as_ref().map(|open| menu(&open.menu, width)).unwrap_or_default();
    let (prompt, left_out) = match app.shown() {
        Some(shown) => {
            let (prompt, left_out) = prompt(&shown, width, usize::from(frame.area().height) / 2);
            (Some(prompt), left_out)
        }
        None => (None, None),
    };
    app.transcript.leave_out(left_out);
    let prompt_height = prompt.as_ref().map_or(0, |(lines, _)| u16::try_from(lines.len() + 2).unwrap_or(u16::MAX));
    let footer = app.footer.lines(&app.name, &app.settings, width);
    let [conversation, asked, input, choices, foot] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Max(prompt_height),
        Constraint::Length(draft),
        Constraint::Length(u16::try_from(menu.len()).unwrap_or(u16::MAX)),
        Constraint::Length(2),
    ])
    .areas(frame.area());

    draw_transcript(frame, app, conversation);
    if let Some((lines, needed)) = prompt {
        let block = Block::new().padding(Padding::uniform(1)).style(Style::new().fg(theme::TEXT).bg(theme::PENDING_BG));
        // A prompt too tall for the screen shows where the person is in it.
        let above = (needed + 1).saturating_sub(block.inner(asked).height.into());
        let within = block.inner(asked);
        frame.render_widget(block, asked);
        layout::draw(frame, &lines[above.min(lines.len())..], within);
    }

    let has_keys = app.shown().is_none_or(|shown| !shown.has_keys);
    let rule = if has_keys { theme::RULE } else { theme::DIM };
    let mut border = Block::new().borders(Borders::TOP | Borders::BOTTOM).border_style(rule);
    let title = query.as_ref().map(|(title, _)| title.clone().fg(theme::ACCENT));
    for label in [title, label(app)].into_iter().flatten() {
        border = border.title(Line::from(vec!["── ".fg(rule), label, " ".into()]));
    }
    let cursor = if has_keys { Style::new().reversed() } else { Style::new() };
    if let Some((_, query)) = query {
        draw_query(frame, query, border, cursor, input);
    } else {
        app.draft.set_block(border);
        app.draft.set_cursor_style(cursor);
        frame.render_widget(&app.draft, input);
    }
    layout::draw(frame, &menu, choices);
    frame.render_widget(Text::from(footer), foot);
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
    let title = vec!["── ".fg(theme::RULE), title.to_owned().fg(theme::ACCENT), " ".into()];
    let border =
        Block::new().borders(Borders::TOP | Borders::BOTTOM).border_style(theme::RULE).title(Line::from(title));
    draw_query(frame, menu.query().to_owned(), border, Style::new().reversed(), input);
    layout::draw(frame, &choices, listed);
    frame.render_widget(place, foot);
}

/// Draws what is looked for in a menu, where the draft is otherwise.
fn draw_query(frame: &mut Frame, query: String, border: Block, cursor: Style, area: Rect) {
    let within = border.inner(area);
    frame.render_widget(border, area);
    frame.render_widget(Line::from(vec![query.into(), Span::styled(" ", cursor)]), within);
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

fn draw_transcript(frame: &mut Frame, app: &mut App, area: Rect) {
    let height = usize::from(area.height);
    let count = app.transcript.rows(area.width).count();
    app.scrolled = app.scrolled.min(count.saturating_sub(height));
    let first = count.saturating_sub(app.scrolled + height);
    layout::draw(frame, app.transcript.rows(area.width).skip(first), area);
}

/// A prompt's rows, and which of them has to be seen.
type Prompt = (Vec<Row>, usize);

/// The prompt in a block as wide as the screen, and the tool call that is shown in it and not in
/// the conversation. One that takes more than `most` rows is left there, where all of it can be
/// gone through.
fn prompt(shown: &Shown, width: u16, most: usize) -> (Prompt, Option<(SessionId, ToolCallId)>) {
    let lay =
        |text: &str, style: Style| layout::wrap(&Line::from(text.to_owned()).style(style).into(), layout::inner(width));
    let mut lines = Vec::new();
    for detail in &shown.detail {
        lines.extend(layout::wrap(&detail.clone().into(), layout::inner(width)));
    }
    let mut left_out = shown.call;
    if shown.call.is_some() && lines.len() > most {
        lines.truncate(1);
        lines.extend(lay("all of it is above · pgup pgdn go through it", Style::new().fg(theme::MUTED)));
        left_out = None;
    }
    lines.push(Row::default());
    lines.extend(lay(&shown.heading, Style::new().fg(theme::WARNING).bold()));
    let mut current = None;
    for row in &shown.rows {
        let marked = row.is_current && shown.has_keys;
        let (mark, style) = if marked { ("→", Style::new().fg(theme::ACCENT)) } else { (" ", Style::new()) };
        lines.extend(lay(&format!("{mark} {}", row.text), style));
        current = current.or(marked.then(|| lines.len() - 1));
    }
    lines.extend(shown.problem.iter().flat_map(|problem| lay(problem, Style::new().fg(theme::ERROR))));
    lines.push(Row::default());
    let keys = if shown.has_keys { "↑↓ choose · enter confirm · tab to your text" } else { "tab to answer" };
    lines.extend(lay(keys, Style::new().fg(theme::MUTED)));
    let needed = current.unwrap_or(lines.len() - 1);
    ((lines, needed), left_out.cloned())
}

/// What the agent is at, in the words the terminal is told too.
fn label(app: &App) -> Option<Span<'static>> {
    if let Some(notice) = &app.notice {
        return Some(notice.clone().fg(theme::WARNING));
    }
    let records = app.records();
    let root = records.get(&None);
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
