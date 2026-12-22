//! How each session is set up, as the agent last told it.
//!
//! An agent may tell of its modes in the protocol's older way, apart from the options. Then the mode
//! is made a setting like the others, unless there is an option for it: that is the one that counts.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use agent_client_protocol::v1::schema::{
    SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory as Category, SessionConfigSelectOptions,
    SessionId, SessionModeId, SessionModeState, SessionUpdate,
};
use cadenza_core::agent::Update;
use cadenza_core::settings::{About, Choice, Setting, SettingId, Value};

/// The id of the setting that the older modes are made into.
const MODE: &str = "mode";

#[derive(Default)]
pub struct Setups(Mutex<HashMap<SessionId, Setup>>);

#[derive(Default)]
struct Setup {
    options: Vec<SessionConfigOption>,
    modes: Option<SessionModeState>,
}

impl Setups {
    /// `session` is open, and set up so.
    pub fn opened(
        &self,
        session: &SessionId,
        options: Vec<SessionConfigOption>,
        modes: Option<SessionModeState>,
    ) -> Vec<Setting> {
        self.change(session, |setup| *setup = Setup { options, modes })
    }

    /// The agent always tells of all the options at once: one choice may change what the others are.
    pub fn configured(&self, session: &SessionId, options: Vec<SessionConfigOption>) -> Vec<Setting> {
        self.change(session, |setup| setup.options = options)
    }

    pub fn mode_set(&self, session: &SessionId, mode: SessionModeId) -> Vec<Setting> {
        self.change(session, |setup| {
            if let Some(modes) = &mut setup.modes {
                modes.current_mode_id = mode;
            }
        })
    }

    /// The settings after `update`, when it is about them.
    pub fn follow(&self, session: &SessionId, update: &SessionUpdate) -> Option<Update> {
        let settings = match update {
            SessionUpdate::ConfigOptionUpdate(update) => self.configured(session, update.config_options.clone()),
            SessionUpdate::CurrentModeUpdate(update) => self.mode_set(session, update.current_mode_id.clone()),
            _ => return None,
        };
        Some(Update::Settings(settings))
    }

    /// The mode that this choice stands for, when it is to be set in the older way.
    pub fn older_mode(&self, session: &SessionId, setting: &SettingId, value: &Value) -> Option<SessionModeId> {
        let Value::Named(mode) = value else { return None };
        let all = self.all();
        let setup = all.get(session)?;
        let is_option = setup.options.iter().any(|option| option.id.to_string() == setting.to_string());
        (setup.modes.is_some() && setting.to_string() == MODE && !is_option).then(|| SessionModeId::new(mode.as_str()))
    }

    fn change(&self, session: &SessionId, change: impl FnOnce(&mut Setup)) -> Vec<Setting> {
        let mut all = self.all();
        let setup = all.entry(session.clone()).or_default();
        change(setup);
        setup.settings()
    }

    fn all(&self) -> MutexGuard<'_, HashMap<SessionId, Setup>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Setup {
    fn settings(&self) -> Vec<Setting> {
        let mut settings: Vec<Setting> = self.options.iter().map(setting).collect();
        let mode = self.modes.iter().map(mode).find(|mode| settings.iter().all(|it| it.command() != mode.command()));
        settings.extend(mode);
        settings
    }
}

fn mode(modes: &SessionModeState) -> Setting {
    let choices = modes.available_modes.iter().map(|mode| Choice {
        value: Value::Named(mode.id.to_string()),
        name: mode.name.clone(),
        detail: mode.description.clone().unwrap_or_default(),
        is_current: mode.id == modes.current_mode_id,
    });
    Setting { id: MODE.into(), name: "Mode".to_owned(), about: About::Mode, choices: choices.collect() }
}

fn setting(option: &SessionConfigOption) -> Setting {
    let about = match &option.category {
        Some(Category::Model) => About::Model,
        Some(Category::ThoughtLevel) => About::Effort,
        Some(Category::Mode) => About::Mode,
        _ => About::Other,
    };
    Setting { id: (&*option.id.to_string()).into(), name: option.name.clone(), about, choices: choices(option) }
}

fn choices(option: &SessionConfigOption) -> Vec<Choice> {
    match &option.kind {
        SessionConfigKind::Select(select) => {
            let options: Vec<_> = match &select.options {
                SessionConfigSelectOptions::Ungrouped(options) => options.iter().collect(),
                SessionConfigSelectOptions::Grouped(groups) => groups.iter().flat_map(|group| &group.options).collect(),
                _ => Vec::new(),
            };
            let choices = options.into_iter().map(|option| Choice {
                value: Value::Named(option.value.to_string()),
                name: option.name.clone(),
                detail: option.description.clone().unwrap_or_default(),
                is_current: option.value == select.current_value,
            });
            choices.collect()
        }
        SessionConfigKind::Boolean(boolean) => [("On", true), ("Off", false)]
            .map(|(name, value)| Choice {
                value: Value::Switch(value),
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
    use cadenza_core::settings;
    use serde_json::{Value as Json, json};

    use super::*;

    fn opened(setups: &Setups, options: Json, modes: Json) -> Vec<Setting> {
        setups.opened(&"s".into(), serde_json::from_value(options).unwrap(), serde_json::from_value(modes).unwrap())
    }

    /// The settings after an update as an agent sends it.
    fn after(setups: &Setups, update: Json) -> Option<Vec<Setting>> {
        match setups.follow(&"s".into(), &serde_json::from_value(update).unwrap()) {
            Some(Update::Settings(settings)) => Some(settings),
            _ => None,
        }
    }

    fn current(settings: &[Setting], about: About) -> Option<String> {
        settings::of(settings, about).and_then(Setting::current)
    }

    #[test]
    fn an_option_is_a_setting_with_its_choices() {
        let options = json!([
            {"id": "m", "name": "Model", "category": "model", "type": "select", "currentValue": "b", "options": [
                {"group": "g", "name": "All", "options": [{"value": "a", "name": "A 1"}, {"value": "b", "name": "B 2"}]}]},
            {"id": "web search", "name": "Web search", "type": "boolean", "currentValue": true},
        ]);
        let settings = opened(&Setups::default(), options, Json::Null);
        assert_eq!(settings.iter().map(Setting::command).collect::<Vec<_>>(), ["model", "web-search"]);
        assert_eq!(current(&settings, About::Model).as_deref(), Some("B 2"));
        assert_eq!(current(&settings, About::Effort), None);
        let search = settings::named(&settings, "web-search").unwrap();
        let choices: Vec<_> = search.choices.iter().map(|it| (&*it.name, it.value.clone(), it.is_current)).collect();
        assert_eq!(choices, [("On", Value::Switch(true), true), ("Off", Value::Switch(false), false)]);
    }

    #[test]
    fn a_mode_told_of_apart_is_a_setting_unless_an_option_is_the_mode() {
        let setups = Setups::default();
        let modes = json!({"currentModeId": "a", "availableModes": [{"id": "a", "name": "Agent"}, {"id": "p", "name": "Plan"}]});
        let settings = opened(&setups, json!([]), modes);
        assert_eq!(current(&settings, About::Mode).as_deref(), Some("Agent"));
        let settings = after(&setups, json!({"sessionUpdate": "current_mode_update", "currentModeId": "p"})).unwrap();
        assert_eq!(current(&settings, About::Mode).as_deref(), Some("Plan"));
        let is_older = |setting: &str| setups.older_mode(&"s".into(), &setting.into(), &Value::Named("a".to_owned()));
        assert_eq!(is_older("mode"), Some(SessionModeId::new("a")));
        assert_eq!(is_older("effort"), None);

        // What the options are says nothing of a mode that is told of apart.
        let effort = json!({"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
            "currentValue": "h", "options": [{"value": "h", "name": "High"}]});
        let update = |option: &Json| json!({"sessionUpdate": "config_option_update", "configOptions": [option]});
        let settings = after(&setups, update(&effort)).unwrap();
        assert_eq!(settings.iter().map(Setting::command).collect::<Vec<_>>(), ["effort", "mode"]);
        assert_eq!(current(&settings, About::Mode).as_deref(), Some("Plan"));

        let option = json!({"id": "mode", "name": "Session Mode", "category": "mode", "type": "select",
            "currentValue": "c", "options": [{"value": "c", "name": "Code"}]});
        let settings = after(&setups, update(&option)).unwrap();
        assert_eq!(settings.len(), 1);
        assert_eq!(current(&settings, About::Mode).as_deref(), Some("Code"));
        assert_eq!(is_older("mode"), None);
    }
}
