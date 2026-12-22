//! How the session is set up, as the agent last told it: its model, its effort, its mode.

use agent_client_protocol::v1::schema::{
    SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory as Category, SessionConfigOptionValue,
    SessionConfigSelectOptions,
};

use crate::text;

/// The agent always tells of all of it at once: one choice may change what the others are.
#[derive(Debug, Default)]
pub struct Settings(Vec<SessionConfigOption>);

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
    pub fn new(options: Vec<SessionConfigOption>) -> Self {
        Self(options)
    }

    pub fn iter(&self) -> impl Iterator<Item = &SessionConfigOption> {
        self.0.iter()
    }

    /// The setting that `/{name}` is the command of.
    pub fn named(&self, name: &str) -> Option<&SessionConfigOption> {
        self.0.iter().find(|option| command(option) == name)
    }

    /// The name of what the setting of this category is set to.
    pub fn current(&self, category: &Category) -> Option<String> {
        current(self.0.iter().find(|option| option.category.as_ref() == Some(category))?)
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
        let settings = Settings::new(serde_json::from_value(options).unwrap());
        assert_eq!(settings.iter().map(command).collect::<Vec<_>>(), ["model", "web-search"]);
        assert_eq!(settings.current(&Category::Model).as_deref(), Some("B 2"));
        assert_eq!(settings.current(&Category::ThoughtLevel), None);
        let search = choices(settings.named("web-search").unwrap());
        assert_eq!(
            search.iter().map(|choice| (&*choice.name, choice.is_current)).collect::<Vec<_>>(),
            [("On", true), ("Off", false)]
        );
    }
}
