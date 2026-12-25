//! What another program that drives the session wants of it, and what came of each part of that.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::settings::About;

/// All of it may be left out: what is not asked for stays as the agent has it. What is written in
/// it and not known here is a mistake, and not passed over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub system_prompt: Option<SystemPrompt>,
    pub model: Option<Fixed>,
    pub effort: Option<Fixed>,
    pub mode: Option<Fixed>,
    pub commands: Option<Commands>,
    pub tools: Option<Tools>,
    pub approve: Option<Approve>,
    pub inherit: Option<Inherit>,
    /// What the agent can do by itself that it is to go without. A server that does the same stays.
    pub turn_off: BTreeMap<Function, Need>,
    pub requests: Routes,
    pub on_disconnect: OnDisconnect,
}

/// Whether the session may begin without it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    #[default]
    Required,
    Preferred,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemPrompt {
    pub mode: PromptMode,
    pub text: String,
    #[serde(default)]
    pub need: Need,
}

/// What becomes of the agent's own instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptMode {
    Append,
    Override,
}

/// What a setting is to be, by the agent's own value for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    pub value: String,
    /// The person may not change it.
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub need: Need,
}

/// The agent's commands there may be, by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commands {
    pub allow: Vec<String>,
}

/// The only tools there are to be: those of the servers the agent is given, by server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tools {
    /// Run without a question.
    pub allow: BTreeMap<String, Vec<String>>,
    /// Run only once each time is allowed.
    pub ask: BTreeMap<String, Vec<String>>,
    pub need: Need,
}

/// Tools that are let run whenever the agent asks for one of them, once each time. All the others are asked
/// for as they are without this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approve {
    /// Those of the servers the agent is given, by server.
    pub tools: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub need: Need,
}

/// Something that an agent may be able to do with tools of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Function {
    WebSearch,
    /// Reading a page by its address.
    WebFetch,
    Browser,
    /// Seeing the screen, and the mouse and the keys.
    Screen,
    /// Starting other agents.
    Subagents,
}

/// What the session has of the person's besides what they sign in with. What is not named is left
/// out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Inherit {
    /// The agent's own configuration and the person's rules for it.
    pub settings: bool,
    /// The configuration and the rules that are in the project.
    pub project: bool,
    /// The servers the person gives every agent here.
    pub servers: bool,
    pub need: Need,
}

/// Who is asked, where it is said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Routes {
    pub permissions: Option<To>,
    pub forms: Option<To>,
    pub sign_in: Option<To>,
    /// How many seconds one waits for the program that drives the session, before it is refused.
    pub timeout: Option<NonZeroU32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum To {
    /// The person who has the terminal.
    Terminal,
    /// The program that drives the session.
    Host,
    /// Nobody: the answer is no.
    Refuse,
    /// Nobody: the answer is yes, as the tool is one to approve. No policy sends all that is asked here.
    #[serde(skip)]
    Approve,
}

/// What happens once the program that drives the session is gone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnDisconnect {
    #[default]
    End,
    /// The person goes on, and what it would have been asked is refused.
    Refuse,
    /// The session waits this many seconds for it to come back, and then ends.
    Wait(NonZeroU32),
}

/// A part of what is wanted, that is met or not by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    SystemPrompt,
    Tools,
    /// That the agent says which tool it asks for, so that the ones to approve can be told.
    Approve,
    /// That the agent goes without this.
    Off(Function),
    Commands,
    /// That nothing is inherited of the agent's own configuration, of the project's, or of the
    /// servers the person gives every agent.
    Settings,
    Project,
    OwnServers,
    /// The servers the session is given work.
    Servers,
    /// The session that is gone on with was made under the same policy.
    Session,
    Model,
    Effort,
    Mode,
}

const PARTS: [(Part, &str); 17] = [
    (Part::SystemPrompt, "system_prompt"),
    (Part::Tools, "tools"),
    (Part::Approve, "approve"),
    (Part::Off(Function::WebSearch), "turn_off.web_search"),
    (Part::Off(Function::WebFetch), "turn_off.web_fetch"),
    (Part::Off(Function::Browser), "turn_off.browser"),
    (Part::Off(Function::Screen), "turn_off.screen"),
    (Part::Off(Function::Subagents), "turn_off.subagents"),
    (Part::Commands, "commands"),
    (Part::Settings, "inherit.settings"),
    (Part::Project, "inherit.project"),
    (Part::OwnServers, "inherit.servers"),
    (Part::Servers, "servers"),
    (Part::Session, "session"),
    (Part::Model, "model"),
    (Part::Effort, "effort"),
    (Part::Mode, "mode"),
];

impl Part {
    pub fn named(name: &str) -> Option<Self> {
        PARTS.iter().find(|(_, known)| *known == name).map(|(part, _)| *part)
    }

    pub fn name(self) -> &'static str {
        PARTS.iter().find(|(part, _)| *part == self).map_or("", |(_, name)| name)
    }
}

/// Who says that a part is so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// This client sees to it.
    Cadenza,
    /// The agent gave the value back, or took one that the protocol has it refuse when it cannot.
    Agent,
    /// It was asked for in the agent's own way, of a version in which that is known to work.
    Profile,
    /// It was asked for in the agent's own way, of a version that was not tried yet.
    Expected,
    /// It was asked for, and nothing says that it works.
    Given,
    /// It is not so.
    None,
}

/// What a part of the policy came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub part: Part,
    pub need: Need,
    pub source: Source,
    /// Why it is not so, or what is to be known of how it is.
    pub why: String,
}

impl Applied {
    /// The session may not begin as it is.
    pub fn is_unmet(&self) -> bool {
        self.need == Need::Required && self.source == Source::None
    }
}

impl Policy {
    /// The settings it says something of, in the order they are to be set: which efforts there are
    /// depends on the model.
    pub fn fixed(&self) -> [(About, Part, Option<&Fixed>); 3] {
        [
            (About::Mode, Part::Mode, self.mode.as_ref()),
            (About::Model, Part::Model, self.model.as_ref()),
            (About::Effort, Part::Effort, self.effort.as_ref()),
        ]
    }

    /// Who is asked for a permission. Where tools run without a question or not at all, a question
    /// is about one that is not to run.
    pub fn permissions(&self) -> Option<To> {
        let asks = self.tools.as_ref().is_none_or(|tools| tools.ask.values().any(|names| !names.is_empty()));
        if asks { self.requests.permissions } else { Some(To::Refuse) }
    }

    /// Whether a session made under another policy could still have in it what this one leaves out.
    pub fn shapes_a_session(&self) -> bool {
        self.system_prompt.is_some() || self.tools.is_some() || self.inherit.is_some() || !self.turn_off.is_empty()
    }

    /// What is wrong with it by itself, for a session that has `servers`. Some agents know a tool by
    /// the name of its server and its own in one, and take a name for a pattern.
    pub fn check(&self, servers: &[&str], has_terminal: bool) -> Result<(), String> {
        let Routes { permissions, forms, sign_in, .. } = self.requests;
        if !has_terminal && [permissions, forms, sign_in].contains(&Some(To::Terminal)) {
            return Err("requests: there is no terminal here to ask in".to_owned());
        }
        if !has_terminal && self.on_disconnect == OnDisconnect::Refuse {
            return Err("on_disconnect: without a terminal nobody would be left to go on".to_owned());
        }
        let Some(tools) = &self.tools else {
            return self.approve.as_ref().map_or(Ok(()), |approve| approve.check(servers));
        };
        if self.approve.is_some() {
            return Err("approve: with \"tools\", those that run without a question are in its \"allow\"".to_owned());
        }
        if let Some(name) = servers.iter().find(|name| !is_plain(name)) {
            return Err(format!("servers: \"{name}\" may have only letters, digits, _ and - in it, with \"tools\""));
        }
        let starts_another = |name: &&&str| servers.iter().any(|other| other.starts_with(&format!("{name}_")));
        if let Some(name) = servers.iter().find(starts_another) {
            return Err(format!(
                "servers: the tools of \"{name}\" cannot be told from those of one that is \"{name}_…\""
            ));
        }
        for (server, names) in tools.allow.iter().chain(&tools.ask) {
            if !servers.contains(&&**server) {
                return Err(format!("tools: there is no server \"{server}\""));
            }
            if let Some(name) = names.iter().find(|name| !is_plain(name)) {
                return Err(format!("tools: \"{name}\" may have only letters, digits, _ and - in it"));
            }
            let is_in =
                |list: &BTreeMap<String, Vec<String>>, name| list.get(server).is_some_and(|it| it.contains(name));
            if let Some(name) = names.iter().find(|name| is_in(&tools.allow, name) && is_in(&tools.ask, name)) {
                return Err(format!("tools: \"{name}\" is both allowed and to be asked for"));
            }
        }
        Ok(())
    }

    /// The same for every policy that makes a session of `agent` the same. What was made under one
    /// may still have in it what another leaves out.
    pub fn fingerprint(&self, agent: &str) -> String {
        let mut shaping = vec![
            serde_json::json!(agent),
            serde_json::json!(self.system_prompt),
            serde_json::json!(self.tools),
            serde_json::json!(self.inherit),
        ];
        // One that has none of it is as it was before there was such a thing.
        shaping.extend((!self.turn_off.is_empty()).then(|| serde_json::json!(self.turn_off)));
        fingerprint(&serde_json::json!(shaping).to_string())
    }
}

impl Approve {
    /// Agents write a server and its tool in one, with `__` between them. Where that could be read in two
    /// ways, nothing would tell what is asked for.
    fn check(&self, servers: &[&str]) -> Result<(), String> {
        for (server, names) in &self.tools {
            if !servers.contains(&&**server) {
                return Err(format!("approve: there is no server \"{server}\""));
            }
            if !is_plain(server) || server.contains("__") || server.ends_with('_') {
                return Err(format!("approve: \"{server}\" may have only letters, digits, - and single _ in it"));
            }
            if let Some(other) = servers.iter().find(|other| other.starts_with(&format!("{server}__"))) {
                return Err(format!("approve: the tools of \"{server}\" cannot be told from those of \"{other}\""));
            }
            if let Some(name) = names.iter().find(|name| !is_plain(name) || name.starts_with('_')) {
                return Err(format!(
                    "approve: \"{name}\" may have only letters, digits, - and, but at its start, _ in it"
                ));
            }
        }
        Ok(())
    }
}

fn is_plain(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
}

/// The same for the same text in every build. It guards against a mistake alone.
pub(crate) fn fingerprint(text: &str) -> String {
    // FNV-1a.
    let hash = text
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(written: &str) -> Result<Policy, String> {
        serde_json::from_str(written).map_err(|error| error.to_string())
    }

    #[test]
    fn what_is_not_known_in_it_is_a_mistake() {
        let whole = policy(
            r#"{"system_prompt": {"mode": "override", "text": "a"}, "model": {"value": "m", "locked": true},
            "effort": {"value": "high", "need": "preferred"}, "commands": {"allow": ["compact"]},
            "tools": {"allow": {"host": ["read"]}, "ask": {"host": ["write"]}}, "inherit": {"project": true},
            "requests": {"permissions": "host", "forms": "refuse"}, "on_disconnect": "refuse"}"#,
        )
        .unwrap();
        assert_eq!(whole.effort.map(|effort| (effort.locked, effort.need)), Some((false, Need::Preferred)));
        assert_eq!(whole.inherit, Some(Inherit { project: true, ..Inherit::default() }));
        for wrong in
            [r#"{"sistem": 1}"#, r#"{"model": {"value": "m", "lock": true}}"#, r#"{"requests": {"all": "host"}}"#]
        {
            assert!(policy(wrong).unwrap_err().contains("unknown field"), "{wrong}");
        }
        assert!(policy(r#"{"turn_off": {"web": "required"}}"#).unwrap_err().contains("unknown variant"));
        for no_time in [r#"{"requests": {"timeout": 0}}"#, r#"{"on_disconnect": {"wait": 0}}"#] {
            assert!(policy(no_time).unwrap_err().contains("nonzero"), "{no_time}");
        }
    }

    #[test]
    fn a_question_about_a_tool_that_is_not_to_run_is_refused() {
        let asked = |tools: &str| policy(&format!(r#"{{{tools}"requests": {{"permissions": "host"}}}}"#)).unwrap();
        assert_eq!(asked("").permissions(), Some(To::Host));
        assert_eq!(asked(r#""tools": {"ask": {"host": ["write"]}},"#).permissions(), Some(To::Host));
        assert_eq!(asked(r#""tools": {"allow": {"host": ["read"]}},"#).permissions(), Some(To::Refuse));
    }

    #[test]
    fn what_cannot_be_is_found_before_anything_is_started() {
        let check = |written: &str, servers: &[&str], has_terminal| {
            policy(written).unwrap().check(servers, has_terminal).err().unwrap_or_default()
        };
        let all = r#"{"tools": {"allow": {"host": ["read"]}, "ask": {"host": ["write"], "own": []}}}"#;
        assert_eq!(check(all, &["host", "own"], false), "");
        assert_eq!(check(all, &["host"], false), "tools: there is no server \"own\"");
        let to_the_terminal = r#"{"requests": {"sign_in": "terminal"}}"#;
        assert_eq!(check(to_the_terminal, &[], false), "requests: there is no terminal here to ask in");
        assert_eq!(check(to_the_terminal, &[], true), "");
        assert!(check(r#"{"on_disconnect": "refuse"}"#, &[], false).starts_with("on_disconnect"));
        assert!(check(r#"{"tools": {"allow": {"host": ["*"]}}}"#, &["host"], true).contains("only letters"));
        assert!(check(r#"{"tools": {}}"#, &["ho st"], true).contains("only letters"));
        assert!(check(r#"{"tools": {}}"#, &["host", "host_two"], true).contains("cannot be told from"));
        let twice = r#"{"tools": {"allow": {"host": ["a"]}, "ask": {"host": ["a"]}}}"#;
        assert_eq!(check(twice, &["host"], true), "tools: \"a\" is both allowed and to be asked for");
    }

    #[test]
    fn a_tool_to_approve_is_one_that_no_other_is_taken_for() {
        let check = |written: &str, servers: &[&str]| {
            let policy = policy(&format!(r#"{{"approve": {{"tools": {written}}}}}"#)).unwrap();
            policy.check(servers, false).err().unwrap_or_default()
        };
        let read = r#"{"docs": ["read"]}"#;
        // What the person calls a server of theirs is no reason not to begin.
        assert_eq!(check(read, &["docs", "my server", "docs_two"]), "");
        assert_eq!(check(read, &["other"]), "approve: there is no server \"docs\"");
        assert!(check(read, &["docs", "docs__two"]).contains("cannot be told from"));
        for name in ["a__b", "a_", "a b"] {
            assert!(check(&format!(r#"{{"{name}": ["read"]}}"#), &[name]).contains("only letters"), "{name}");
        }
        for name in ["*", "_read"] {
            assert!(check(&format!(r#"{{"docs": ["{name}"]}}"#), &["docs"]).contains("only letters"), "{name}");
        }
        let both = policy(r#"{"tools": {}, "approve": {"tools": {}}}"#).unwrap().check(&[], false);
        assert!(both.unwrap_err().starts_with("approve: with \"tools\""));
        assert!(policy(r#"{"requests": {"permissions": "approve"}}"#).is_err(), "all of them at once");
    }

    #[test]
    fn a_fingerprint_is_of_what_shapes_a_session() {
        let of = |written: &str| policy(written).unwrap().fingerprint("a");
        let first = of(r#"{"system_prompt": {"mode": "append", "text": "a"}}"#);
        assert_eq!(first, of(r#"{"system_prompt": {"text": "a", "mode": "append"}, "model": {"value": "m"}}"#));
        assert_ne!(first, of(r#"{"system_prompt": {"mode": "append", "text": "b"}}"#));
        assert_ne!(first, of(r#"{"system_prompt": {"mode": "append", "text": "a"}, "inherit": {}}"#));
        assert_eq!(of("{}"), "03372386ff6e1759", "the same in every build");
        assert_eq!(of("{}"), of(r#"{"approve": {"tools": {"docs": ["read"]}}}"#), "it is of the process alone");
        let without = |need: &str| of(&format!(r#"{{"turn_off": {{"web_search": "{need}"}}}}"#));
        assert_ne!(of("{}"), without("required"));
    }

    #[test]
    fn every_part_has_a_name_of_its_own() {
        for (part, name) in PARTS {
            assert_eq!((Part::named(name), part.name()), (Some(part), name));
        }
        assert_eq!(Part::named("tool"), None);
    }
}
