//! How the session is set up, as the agent last told it: its model, its effort, its mode.

use agent_client_protocol::v1::schema::{
    SessionConfigId, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory as Category,
    SessionConfigOptionValue, SessionConfigSelectOption, SessionConfigSelectOptions, SessionModeId, SessionModeState,
};

use crate::text;

#[derive(Debug, Default)]
pub struct Settings {
    options: Vec<SessionConfigOption>,
    /// The mode, of an agent that tells of it in the protocol's older way: apart from the options.
    mode: Option<SessionConfigOption>,
}

/// One of the values a setting can have.
#[derive(Debug, PartialEq)]
pub struct Choice {
    pub value: SessionConfigOptionValue,
    /// The value as the agent writes it, which tells apart two of one name.
    pub id: String,
    pub name: String,
    pub detail: String,
    pub is_current: bool,
}

impl Settings {
    pub fn new(options: Vec<SessionConfigOption>, modes: Option<SessionModeState>) -> Self {
        let mode = modes.map(|modes| {
            let choices = modes.available_modes.into_iter().map(|mode| {
                SessionConfigSelectOption::new(mode.id.to_string(), mode.name).description(mode.description)
            });
            SessionConfigOption::select("mode", "Mode", modes.current_mode_id.to_string(), choices.collect::<Vec<_>>())
                .category(Category::Mode)
        });
        Self { options, mode }
    }

    /// The agent always tells of all the options at once: one choice may change what the others are.
    pub fn configured(&mut self, options: Vec<SessionConfigOption>) {
        self.options = options;
    }

    /// The agent is in this mode now, it says in the older way.
    pub fn mode_changed(&mut self, now: &SessionModeId) {
        if let Some(SessionConfigKind::Select(select)) = self.mode.as_mut().map(|mode| &mut mode.kind) {
            select.current_value = now.to_string().into();
        }
    }

    /// An option for the mode is the one that counts, when there is one.
    pub fn iter(&self) -> impl Iterator<Item = &SessionConfigOption> {
        let mode = self.mode.iter().filter(|mode| self.options.iter().all(|option| command(option) != command(mode)));
        self.options.iter().chain(mode)
    }

    /// The mode that this choice stands for, when it is to be set in the older way.
    pub fn older_mode(&self, setting: &SessionConfigId, value: &SessionConfigOptionValue) -> Option<SessionModeId> {
        let is_mode = self.mode.as_ref().is_some_and(|mode| mode.id == *setting);
        let is_option = self.options.iter().any(|option| option.id == *setting);
        value.as_value_id().filter(|_| is_mode && !is_option).map(|value| SessionModeId::new(value.to_string()))
    }

    /// The setting that `/{name}` is the command of.
    pub fn named(&self, name: &str) -> Option<&SessionConfigOption> {
        self.iter().find(|option| command(option) == name)
    }

    /// The name of what the setting of this category is set to.
    pub fn current(&self, category: &Category) -> Option<String> {
        current(self.iter().find(|option| option.category.as_ref() == Some(category))?)
    }
}

/// The name of the command that changes it.
pub fn command(option: &SessionConfigOption) -> String {
    match &option.category {
        Some(Category::Model) => "model".to_owned(),
        Some(Category::ThoughtLevel) => "effort".to_owned(),
        Some(Category::Mode) => "mode".to_owned(),
        _ => text::line(&option.id.to_string()).replace(' ', "-"),
    }
}

pub fn current(option: &SessionConfigOption) -> Option<String> {
    choices(option).into_iter().find(|choice| choice.is_current).map(|choice| choice.name)
}

pub fn choices(option: &SessionConfigOption) -> Vec<Choice> {
    match &option.kind {
        SessionConfigKind::Select(select) => {
            let options: Vec<_> = match &select.options {
                SessionConfigSelectOptions::Ungrouped(options) => options.iter().collect(),
                SessionConfigSelectOptions::Grouped(groups) => groups.iter().flat_map(|group| &group.options).collect(),
                _ => Vec::new(),
            };
            let choices = options.into_iter().map(|option| Choice {
                value: SessionConfigOptionValue::value_id(option.value.clone()),
                id: text::line(&option.value.to_string()),
                name: text::line(&option.name),
                detail: text::line(option.description.as_deref().unwrap_or_default()),
                is_current: option.value == select.current_value,
            });
            choices.collect()
        }
        SessionConfigKind::Boolean(boolean) => [("On", true), ("Off", false)]
            .map(|(name, value)| Choice {
                value: SessionConfigOptionValue::boolean(value),
                id: value.to_string(),
                name: name.to_owned(),
                detail: String::new(),
                is_current: boolean.current_value == value,
            })
            .into(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_setting_has_a_command_and_its_choices() {
        let options = json!([
            {"id": "m", "name": "Model", "category": "model", "type": "select", "currentValue": "b", "options": [
                {"group": "g", "name": "All", "options": [{"value": "a", "name": "A 1"}, {"value": "b", "name": "B 2"}]}]},
            {"id": "web search", "name": "Web search", "type": "boolean", "currentValue": true},
        ]);
        let settings = Settings::new(serde_json::from_value(options).unwrap(), None);
        assert_eq!(settings.iter().map(command).collect::<Vec<_>>(), ["model", "web-search"]);
        assert_eq!(settings.current(&Category::Model).as_deref(), Some("B 2"));
        assert_eq!(settings.current(&Category::ThoughtLevel), None);
        let search = choices(settings.named("web-search").unwrap());
        assert_eq!(
            search.iter().map(|choice| (&*choice.name, choice.is_current)).collect::<Vec<_>>(),
            [("On", true), ("Off", false)]
        );
    }

    #[test]
    fn a_mode_told_of_apart_is_a_setting_unless_an_option_is_the_mode() {
        let modes = json!({"currentModeId": "a", "availableModes": [{"id": "a", "name": "Agent"}, {"id": "p", "name": "Plan"}]});
        let mut settings = Settings::new(Vec::new(), serde_json::from_value(modes).unwrap());
        assert_eq!(settings.current(&Category::Mode).as_deref(), Some("Agent"));
        settings.mode_changed(&SessionModeId::new("p"));
        assert_eq!(settings.current(&Category::Mode).as_deref(), Some("Plan"));
        let value = SessionConfigOptionValue::value_id("a");
        assert_eq!(settings.older_mode(&"mode".into(), &value), Some(SessionModeId::new("a")));
        assert_eq!(settings.older_mode(&"effort".into(), &value), None);

        let option = json!([{"id": "mode", "name": "Session Mode", "category": "mode", "type": "select",
            "currentValue": "c", "options": [{"value": "c", "name": "Code"}]}]);
        settings.configured(serde_json::from_value(option).unwrap());
        assert_eq!(settings.iter().count(), 1);
        assert_eq!(settings.current(&Category::Mode).as_deref(), Some("Code"));
        assert_eq!(settings.older_mode(&"mode".into(), &value), None);
    }
}
