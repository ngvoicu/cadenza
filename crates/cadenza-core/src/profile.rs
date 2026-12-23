//! What some agents have to be told in their own way, since the protocol has no word for it.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value as Json, json};

use crate::policy::{Part, Policy, PromptMode};

/// How an agent is told of a policy, besides the protocol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Native {
    /// What it finds in its environment besides what is there.
    pub env: BTreeMap<String, String>,
    /// The parts of the policy that this sees to, each with what is to be known of how.
    pub parts: Vec<(Part, &'static str)>,
    /// How the agent names itself, and the version in which this is known to work.
    pub tested: (&'static str, &'static str),
    /// The only mode there is once the agent has taken this in.
    pub only_mode: Option<&'static str>,
}

/// How the agent known here as `agent` is told of `policy`. What this does not see to is for the
/// protocol, or cannot be had. `empty` is a folder with nothing in it, there when the person's own
/// configuration is to be left out.
pub fn native(agent: &str, policy: &Policy, empty: Option<&Path>) -> Native {
    match agent {
        "opencode" => opencode(policy, empty),
        _ => Native::default(),
    }
}

/// An agent of its own, the only one there is: that it is there is the sign that all this was read.
fn opencode(policy: &Policy, empty: Option<&Path>) -> Native {
    const HOST: &str = "cadenza-host";
    let prompt = policy.system_prompt.as_ref().filter(|prompt| prompt.mode == PromptMode::Override);
    let inherit = policy.inherit.as_ref();

    let mut native = Native { tested: ("OpenCode", "2.6.7"), ..Native::default() };
    let rule = |action: &str, effect: &str| json!({"action": action, "resource": "*", "effect": effect});
    let mut config = json!({});
    if prompt.is_some() || policy.tools.is_some() {
        let mut agent = json!({"mode": "primary"});
        if let Some(prompt) = prompt {
            agent["system"] = json!(prompt.text);
            native.sees_to(Part::SystemPrompt, "");
        }
        if let Some(tools) = &policy.tools {
            // The last one that fits is the one that counts.
            let mut rules = vec![rule("*", "deny")];
            for (names, effect) in [(&tools.allow, "allow"), (&tools.ask, "ask")] {
                let names = names.iter().flat_map(|(server, names)| names.iter().map(move |name| (server, name)));
                rules.extend(names.map(|(server, name)| rule(&format!("{server}_{name}"), effect)));
            }
            agent["permissions"] = Json::Array(rules);
            native.sees_to(Part::Tools, "");
        }
        // The one that gives a session its title asks the model by itself, with a prompt of its own.
        let off = json!({"disabled": true});
        config["default_agent"] = json!(HOST);
        config["agents"] = json!({HOST: agent, "build": off, "plan": off, "title": off});
        native.only_mode = Some(HOST);
    }
    if let Some(empty) = empty {
        native.set("OPENCODE_CONFIG_DIR", empty.to_string_lossy());
        // A file of it that the person has named besides.
        native.set("OPENCODE_CONFIG", "");
        // It looks for skills in the person's folder whatever it is told.
        config["permissions"] = json!([rule("skill", "deny")]);
        native.sees_to(Part::Settings, "it has no skills at all: the person's own could not be left out by themselves");
    }
    if inherit.is_some_and(|inherit| !inherit.project) {
        native.set("OPENCODE_DISABLE_PROJECT_CONFIG", "1");
        native.sees_to(Part::Project, "");
    }
    if inherit.is_some_and(|inherit| !inherit.settings || !inherit.project) {
        // It reads the rules written for Claude Code too, both the person's and the project's.
        native.set("OPENCODE_DISABLE_CLAUDE_CODE", "1");
    }
    if config != json!({}) {
        native.set("OPENCODE_CONFIG_CONTENT", config.to_string());
    }
    native
}

impl Native {
    fn sees_to(&mut self, part: Part, remark: &'static str) {
        self.parts.push((part, remark));
    }

    fn set(&mut self, name: &str, value: impl Into<String>) {
        self.env.insert(name.to_owned(), value.into());
    }

    /// What is to be known of how it sees to `part`, if it does.
    pub fn remark(&self, part: Part) -> Option<&'static str> {
        self.parts.iter().find(|(seen_to, _)| *seen_to == part).map(|(_, remark)| *remark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(written: Json) -> Policy {
        serde_json::from_value(written).unwrap()
    }

    #[test]
    fn opencode_is_given_an_agent_with_the_tools_there_are_to_be_and_no_other() {
        let strict = policy(json!({
            "system_prompt": {"mode": "override", "text": "Be \"brief\""},
            "tools": {"allow": {"host": ["read"]}, "ask": {"host": ["write"]}},
            "inherit": {},
        }));
        let native = native("opencode", &strict, Some(Path::new("/empty")));
        let parts: Vec<_> = native.parts.iter().map(|(part, _)| *part).collect();
        assert_eq!(parts, [Part::SystemPrompt, Part::Tools, Part::Settings, Part::Project]);
        assert_eq!(native.only_mode, Some("cadenza-host"));
        let config: Json = serde_json::from_str(&native.env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        let rule = |action: &str, effect: &str| json!({"action": action, "resource": "*", "effect": effect});
        let expected = json!({
            "mode": "primary",
            "system": "Be \"brief\"",
            "permissions": [rule("*", "deny"), rule("host_read", "allow"), rule("host_write", "ask")],
        });
        assert_eq!((&config["default_agent"], &config["agents"]["cadenza-host"]), (&json!("cadenza-host"), &expected));
        assert_eq!(config["permissions"], json!([rule("skill", "deny")]));
        let others = [
            "OPENCODE_CONFIG_DIR",
            "OPENCODE_CONFIG",
            "OPENCODE_DISABLE_CLAUDE_CODE",
            "OPENCODE_DISABLE_PROJECT_CONFIG",
        ];
        assert_eq!(others.map(|name| &*native.env[name]), ["/empty", "", "1", "1"]);
    }

    #[test]
    fn nothing_is_changed_that_is_not_asked_for() {
        assert_eq!(native("opencode", &Policy::default(), None).env, BTreeMap::new());
        // It takes no prompt beside its own, and is not said to.
        let beside = policy(json!({"system_prompt": {"mode": "append", "text": "a"}, "inherit": {"settings": true}}));
        let native = native("opencode", &beside, None);
        assert_eq!((native.parts, native.only_mode, native.env.len()), (vec![(Part::Project, "")], None, 2));
        assert_eq!(super::native("another", &beside, None), Native::default());
    }
}
