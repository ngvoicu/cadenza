//! How the session is set up, as the agent last told it: its model, its effort, its mode.

use crate::agent::ids;
use crate::text;

ids!(SettingId);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    pub id: SettingId,
    pub name: String,
    pub about: About,
    pub choices: Vec<Choice>,
}

/// What a setting is of, where that is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    Model,
    Effort,
    Mode,
    Other,
}

/// One of the values a setting can have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: Value,
    pub name: String,
    pub detail: String,
    pub is_current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// One of those the agent has a name for.
    Named(String),
    Switch(bool),
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::Switch(is_on) => write!(f, "{is_on}"),
        }
    }
}

impl Setting {
    /// The name of the command that changes it.
    pub fn command(&self) -> String {
        match self.about {
            About::Model => "model".to_owned(),
            About::Effort => "effort".to_owned(),
            About::Mode => "mode".to_owned(),
            About::Other => text::line(&self.id.to_string()).replace(' ', "-"),
        }
    }

    /// Whether it is set to `value`, by the agent's own name for it.
    pub fn is_at(&self, value: &str) -> bool {
        self.choices.iter().any(|choice| choice.is_current && choice.value.to_string() == value)
    }

    /// The one that is `value`, by the agent's own name for it.
    pub fn choice(&self, value: &str) -> Option<&Choice> {
        self.choices.iter().find(|choice| choice.value.to_string() == value)
    }

    /// The agent's own name for what it is set to.
    pub fn value(&self) -> Option<String> {
        self.choices.iter().find(|choice| choice.is_current).map(|choice| choice.value.to_string())
    }

    /// The name of what it is set to.
    pub fn current(&self) -> Option<String> {
        self.choices.iter().find(|choice| choice.is_current).map(|choice| text::line(&choice.name))
    }
}

/// The setting that `/{command}` changes.
pub fn named<'a>(settings: &'a [Setting], command: &str) -> Option<&'a Setting> {
    settings.iter().find(|setting| setting.command() == command)
}

/// The setting of the model, for one.
pub fn of(settings: &[Setting], about: About) -> Option<&Setting> {
    settings.iter().find(|setting| setting.about == about)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(id: &str, about: About, choices: &[&str], current: &str) -> Setting {
        let choice = |name: &&str| Choice {
            value: Value::Named(name.to_lowercase()),
            name: (*name).to_owned(),
            detail: String::new(),
            is_current: *name == current,
        };
        Setting { id: id.into(), name: id.to_owned(), about, choices: choices.iter().map(choice).collect() }
    }

    #[test]
    fn a_setting_has_a_command_and_a_current_value() {
        let settings = [
            setting("m", About::Model, &["A 1", "B\u{7} 2"], "B\u{7} 2"),
            setting("web search", About::Other, &["On", "Off"], ""),
        ];
        assert_eq!(settings.iter().map(Setting::command).collect::<Vec<_>>(), ["model", "web-search"]);
        assert_eq!(of(&settings, About::Model).and_then(Setting::current).as_deref(), Some("B 2"));
        assert_eq!(of(&settings, About::Effort), None);
        assert_eq!(named(&settings, "web-search").map(Setting::current), Some(None));
    }
}
