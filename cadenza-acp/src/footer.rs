//! What stands beneath the draft: where the work is, what it has used, and which model does it.

use std::fs;
use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema::{SessionConfigOptionCategory as Category, SessionUpdate, UsageUpdate};
use ratatui::style::{Color, Stylize as _};
use ratatui::text::{Line, Span};

use crate::settings::Settings;
use crate::{text, theme};

#[derive(Debug)]
pub struct Footer {
    cwd: PathBuf,
    branch: Option<String>,
    usage: Option<UsageUpdate>,
}

impl Footer {
    pub fn new(cwd: PathBuf) -> Self {
        let mut footer = Self { cwd, branch: None, usage: None };
        footer.look_up_branch();
        footer
    }

    /// The agent may have changed it, and so may the person elsewhere.
    pub fn look_up_branch(&mut self) {
        self.branch = branch(&self.cwd);
    }

    pub fn apply(&mut self, update: &SessionUpdate) {
        if let SessionUpdate::UsageUpdate(usage) = update {
            self.usage = Some(usage.clone());
        }
    }

    /// What was used is another session's.
    pub fn begin(&mut self) {
        self.usage = None;
    }

    /// The folder the work is in, and its branch.
    pub fn place(&self) -> Line<'static> {
        let home = std::env::home_dir();
        let place = match home.as_deref().and_then(|home| self.cwd.strip_prefix(home).ok()) {
            Some(within) => Path::new("~").join(within),
            None => self.cwd.clone(),
        };
        let place = text::line(place.to_string_lossy().trim_end_matches('/'));
        let branch = self.branch.as_ref().map(|branch| format!(" ({branch})")).unwrap_or_default();
        format!("{place}{branch}").fg(theme::DIM).into()
    }

    /// It in `width` columns, for the agent called `name` that is set up as `settings` say.
    pub fn lines(&self, name: &str, settings: &Settings, width: u16) -> Vec<Line<'static>> {
        let mut used = Line::from(self.used());
        let model = settings.current(&Category::Model).map(|model| format!(" {model}")).unwrap_or_default();
        let others = [Category::ThoughtLevel, Category::Mode].iter().filter_map(|category| settings.current(category));
        let facts = [format!("({name}){model}")].into_iter().chain(others).collect::<Vec<_>>().join(" • ");
        let facts = Span::from(facts);
        if let Some(gap) = usize::from(width).checked_sub(used.width() + facts.width()) {
            used.spans.extend([" ".repeat(gap).into(), facts]);
        }
        vec![self.place(), used.fg(theme::DIM)]
    }

    fn used(&self) -> Vec<Span<'static>> {
        let Some(usage) = &self.usage else { return Vec::new() };
        let cost = usage.cost.as_ref().map(|cost| match cost.currency.as_str() {
            "USD" => format!("${:.3} ", cost.amount),
            other => format!("{:.3} {} ", cost.amount, text::line(other)),
        });
        #[expect(clippy::cast_precision_loss, reason = "it is shown to a tenth of a percent")]
        let percent = (usage.size > 0).then(|| usage.used as f64 / usage.size as f64 * 100.0);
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
}

/// The Git branch that is checked out in `cwd`. It is read, and not asked of Git: a process started
/// while the agent is may leave its pipe to the agent on macOS, and would be waited for with it.
fn branch(cwd: &Path) -> Option<String> {
    let git = cwd.ancestors().map(|folder| folder.join(".git")).find(|git| git.exists())?;
    // In a worktree it is a file that says where the folder is.
    let folder = match fs::read_to_string(&git) {
        Ok(place) => git.parent()?.join(place.strip_prefix("gitdir:")?.trim()),
        Err(_) => git,
    };
    let head = fs::read_to_string(folder.join("HEAD")).ok()?;
    let branch = text::line(head.strip_prefix("ref: refs/heads/")?);
    // Git writes this one where it keeps the branch elsewhere.
    (branch != ".invalid").then_some(branch)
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
    use serde_json::json;

    use super::*;

    fn shown(footer: &Footer, width: u16) -> Vec<String> {
        let select = |id: &str, category: &str, name: &str| {
            json!({"id": id, "name": id, "category": category, "type": "select", "currentValue": "x",
                "options": [{"value": "w", "name": "Other"}, {"value": "x", "name": name}]})
        };
        let options = json!([select("m", "model", "Fast 2"), select("t", "thought_level", "High")]);
        let settings = Settings::new(serde_json::from_value(options).unwrap(), None);
        footer.lines("devin", &settings, width).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn it_says_what_the_agent_told_and_no_more() {
        let mut footer = Footer::new("/".into());
        footer.cwd = std::env::home_dir().unwrap().join("work");
        assert_eq!(shown(&footer, 24), ["~/work", "   (devin) Fast 2 • High"]);
        let usage = json!({"sessionUpdate": "usage_update", "used": 26_400, "size": 272_000,
            "cost": {"amount": 0.0761, "currency": "USD"}});
        footer.apply(&serde_json::from_value(usage).unwrap());
        assert_eq!(shown(&footer, 40)[1], "$0.076 9.7%/272k   (devin) Fast 2 • High");
        assert_eq!(shown(&footer, 30)[1], "$0.076 9.7%/272k", "what does not fit is left out");
    }

    #[test]
    fn the_branch_is_found_from_within_a_repository_and_a_worktree() {
        let root = std::env::temp_dir().join(format!("cadenza-acp-{}", std::process::id()));
        for (path, content) in [
            ("repo/.git/HEAD", "ref: refs/heads/feature/x\n"),
            ("repo/.git/worktrees/w/HEAD", "ref: refs/heads/other\n"),
            ("repo/src/main.rs", ""),
            ("w/.git", "gitdir: ../repo/.git/worktrees/w\n"),
            ("detached/.git/HEAD", "64c0efd6\n"),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let found = ["repo/src", "w", "detached"].map(|folder| branch(&root.join(folder)));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [Some("feature/x".to_owned()), Some("other".to_owned()), None]);
    }

    #[test]
    fn tokens_are_rounded_to_what_can_be_read_at_a_glance() {
        assert_eq!([999, 272_000, 1_050_000].map(tokens), ["999", "272k", "1.0M"]);
    }
}
