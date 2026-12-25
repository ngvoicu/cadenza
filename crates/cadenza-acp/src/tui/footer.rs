//! What stands beneath the draft: where the work is, what it has used, and which model does it.

use std::path::{Path, PathBuf};

use cadenza_core::agent::Usage;
use cadenza_core::settings::{self, About, Setting};
use cadenza_core::text;
use ratatui::style::{Color, Stylize as _};
use ratatui::text::{Line, Span};

use super::theme;
use crate::git;

#[derive(Debug)]
pub struct Footer {
    cwd: PathBuf,
    /// The folder as the person knows it.
    place: String,
    branch: Option<String>,
}

impl Footer {
    pub fn new(cwd: PathBuf) -> Self {
        let home = std::env::home_dir();
        let place = match home.as_deref().and_then(|home| cwd.strip_prefix(home).ok()) {
            Some(within) => Path::new("~").join(within),
            None => cwd.clone(),
        };
        let place = text::line(place.to_string_lossy().trim_end_matches('/'));
        let mut footer = Self { cwd, place, branch: None };
        footer.look_up_branch();
        footer
    }

    /// The agent may have changed it, and so may the person elsewhere.
    pub fn look_up_branch(&mut self) {
        self.branch = git::branch(&self.cwd);
    }

    /// The folder the work is in, and its branch.
    pub fn place(&self) -> Line<'static> {
        let branch = self.branch.as_ref().map(|branch| format!(" ({branch})")).unwrap_or_default();
        format!("{}{branch}", self.place).fg(theme::DIM).into()
    }

    /// It in `width` columns, for the agent called `name` that is set up as `settings` say.
    pub fn lines(&self, name: &str, settings: &[Setting], usage: Option<&Usage>, width: u16) -> Vec<Line<'static>> {
        let mut used = Line::from(usage.map(used).unwrap_or_default());
        let current = |about: &About| settings::of(settings, *about).and_then(Setting::current);
        let model = current(&About::Model).map(|model| format!(" {model}")).unwrap_or_default();
        let others = [About::Effort, About::Mode].iter().filter_map(current);
        let facts = [format!("({name}){model}")].into_iter().chain(others).collect::<Vec<_>>().join(" • ");
        let facts = Span::from(facts);
        if let Some(gap) = usize::from(width).checked_sub(used.width() + facts.width()) {
            used.spans.extend([" ".repeat(gap).into(), facts]);
        }
        vec![self.place(), used.fg(theme::DIM)]
    }
}

fn used(usage: &Usage) -> Vec<Span<'static>> {
    let cost = usage.cost.as_ref().map(|cost| match cost.currency.as_str() {
        "USD" => format!("${:.3} ", cost.amount),
        other => format!("{:.3} {} ", cost.amount, text::line(other)),
    });
    #[expect(clippy::cast_precision_loss, reason = "it is shown to a tenth of a percent")]
    let percent = (usage.size > 0).then_some(usage.used as f64 / usage.size as f64 * 100.0);
    let context = percent.map(|percent| {
        let color = match percent {
            90.0.. => theme::ERROR,
            70.0.. => theme::WARNING,
            _ => Color::Reset,
        };
        let shown = Span::from(format!("{percent:.1}%/{}", tokens(usage.size)));
        if color == Color::Reset { shown } else { shown.fg(color) }
    });
    cost.map(Span::from).into_iter().chain(context).collect()
}

fn tokens(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}k", count / 1_000),
        _ => format!("{}.{}M", count / 1_000_000, count / 100_000 % 10),
    }
}

#[cfg(test)]
mod tests {
    use cadenza_core::agent::Cost;
    use cadenza_core::settings::{Choice, Value};

    use super::*;

    fn shown(footer: &Footer, usage: Option<&Usage>, width: u16) -> Vec<String> {
        let setting = |id: &str, about, name: &str| {
            let choice = |name: &str, is_current| Choice {
                value: Value::Named(name.to_lowercase()),
                name: name.to_owned(),
                detail: String::new(),
                is_current,
            };
            let choices = vec![choice("Other", false), choice(name, true)];
            Setting { id: id.into(), name: id.to_owned(), about, choices }
        };
        let settings = [setting("t", About::Effort, "High"), setting("m", About::Model, "Fast 2")];
        footer.lines("devin", &settings, usage, width).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn it_says_what_the_agent_told_and_no_more() {
        // There is no such folder, and so no branch in it.
        let footer = Footer::new(std::env::home_dir().unwrap().join("no-such/work"));
        assert_eq!(shown(&footer, None, 24)[1], "   (devin) Fast 2 • High");
        assert!(shown(&footer, None, 24)[0].starts_with("~/no-such/work"));
        let cost = Some(Cost { amount: 0.0761, currency: "USD".to_owned() });
        let usage = Usage { used: 26_400, size: 272_000, cost };
        assert_eq!(shown(&footer, Some(&usage), 40)[1], "$0.076 9.7%/272k   (devin) Fast 2 • High");
        assert_eq!(shown(&footer, Some(&usage), 30)[1], "$0.076 9.7%/272k", "what does not fit is left out");
    }

    #[test]
    fn tokens_are_rounded_to_what_can_be_read_at_a_glance() {
        assert_eq!([999, 272_000, 1_050_000].map(tokens), ["999", "272k", "1.0M"]);
    }
}
