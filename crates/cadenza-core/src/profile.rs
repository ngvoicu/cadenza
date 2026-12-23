//! What some agents have to be told in their own way, since the protocol has no word for it.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value as Json, json};

use crate::config::AgentProfile;
use crate::policy::{Fixed, Inherit, Need, Part, Policy, PromptMode, SystemPrompt, Tools, fingerprint};
use crate::tool::ToolCall;

/// How an agent is told of a policy, besides the protocol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Native {
    /// What it finds in its environment besides what is there.
    pub env: BTreeMap<String, String>,
    /// What it is started with after its own arguments.
    pub args: Vec<String>,
    /// What goes along when a session is opened, in the place the protocol leaves for it.
    pub meta: Map<String, Json>,
    /// What it reads, by the name of each file in the folder made for it.
    pub files: Vec<(&'static str, String)>,
    /// The parts of the policy that this sees to, each with what is to be known of how.
    pub parts: Vec<(Part, &'static str)>,
    /// The parts that it would see to under another policy, each with what stands in the way.
    pub amiss: Vec<(Part, &'static str)>,
    /// What is to be known of a system prompt it is given by the protocol.
    pub aside: &'static str,
    /// How the agent names itself, and the versions in which this is known to work.
    pub tested: (&'static str, &'static [&'static str]),
    /// The value that one of its settings has once the agent has taken this in, and is to keep.
    pub own: Option<&'static str>,
    /// The mode in which it asks before each tool that it was not told to run.
    pub asks_in: Option<&'static str>,
    /// Where it offers more tools than there are to be, the names of those that there are: it asks
    /// before the others, and says which one it is.
    pub listed: Option<Vec<String>>,
}

/// The agent, the mode or the file that is the host's.
const HOST: &str = "cadenza-host";
const ASIDE: &str = "what it asks a model besides, such as a title for the session, goes without it";
const OFFERED: &str = "the other tools of the servers are offered to the model, and refused";

/// How the agent known here as `agent` is told of `policy`. What this does not see to is for the
/// protocol, or cannot be had. `folder` is where its files will be, and nothing else.
pub fn native(agent: &str, policy: &Policy, folder: &Path) -> Native {
    match agent {
        "agy" => antigravity(policy),
        "claude" => claude(policy),
        "codex" => codex(policy, folder),
        "grok" => grok(policy),
        "opencode" => opencode(policy, folder),
        "qwen" => qwen(policy, folder),
        "vibe" => vibe(policy, folder),
        _ => Native::default(),
    }
}

/// Tells one way of telling `agent` of policies from another. What was tried with one says nothing of
/// the next. None where there is none but the protocol.
pub fn way(agent: &str) -> Option<String> {
    let tools = Tools {
        allow: BTreeMap::from([("a".to_owned(), vec!["b".to_owned()])]),
        ask: BTreeMap::from([("a".to_owned(), vec!["c".to_owned()])]),
        ..Tools::default()
    };
    let of = |mode: PromptMode, tools: Option<Tools>, inherit: Option<Inherit>| {
        let system_prompt = Some(SystemPrompt { mode, text: "d".to_owned(), need: Need::Required });
        let native = native(agent, &Policy { system_prompt, tools, inherit, ..Policy::default() }, Path::new("/"));
        json!([native.env, native.args, native.meta, native.files])
    };
    let modes = [PromptMode::Append, PromptMode::Override];
    let ways = modes.map(|mode| [of(mode, None, None), of(mode, Some(tools.clone()), Some(Inherit::default()))]);
    (native(agent, &Policy::default(), Path::new("/")).tested != Native::default().tested)
        .then(|| fingerprint(&json!(ways).to_string()))
}

/// Its other parts cannot be had: what the person has allowed for good runs whatever it is told.
fn antigravity(policy: &Policy) -> Native {
    let mut native = Native { tested: ("Antigravity ACP Server", &["1.6.3"]), ..Native::default() };
    if let Some(text) = prompt(policy, PromptMode::Append) {
        native.say("antigravity", json!({"systemPrompt": {"append": text}}));
        native.sees_to(Part::SystemPrompt, ASIDE);
    }
    native
}

fn claude(policy: &Policy) -> Native {
    let tested = ("@agentclientprotocol/claude-agent-acp", &["0.119.2"][..]);
    let mut native = Native { aside: ASIDE, tested, ..Native::default() };
    let mut options = json!({});
    if let Some(inherit) = policy.inherit {
        let mut sources = Vec::new();
        match inherit.settings {
            true => sources.push("user"),
            // It takes the rules in each folder above the project for the project's own.
            false if inherit.project => {
                let above = "a project under the person's folder brings their rules with it: leave out the project too";
                native.amiss.push((Part::Settings, above));
            }
            false => {
                let gone =
                    "a key that is written in its settings and the connectors of the account are left out with them";
                native.sees_to(Part::Settings, gone);
            }
        }
        if !inherit.settings {
            // They come with the account, and not with the settings.
            native.set("ENABLE_CLAUDEAI_MCP_SERVERS", "false");
        }
        match inherit.project {
            true => sources.extend(["project", "local"]),
            false => native.sees_to(Part::Project, ""),
        }
        options["settingSources"] = json!(sources);
    }
    if let Some(tools) = native.tools_alone(policy) {
        options["tools"] = json!([]);
        options["allowedTools"] = json!(names(&tools.allow).collect::<Vec<_>>());
        native.keeps_to(tools, "default");
    }
    if options != json!({}) {
        native.say("claudeCode", json!({"options": options}));
        // The one that comes with the adapter runs, and not another the person has named.
        native.set("CLAUDE_CODE_EXECUTABLE", "");
    }
    native
}

/// Its other parts cannot be had: it reads the person's rules and starts their servers whatever it
/// is told.
fn codex(policy: &Policy, folder: &Path) -> Native {
    let tested = ("@agentclientprotocol/codex-acp", &["2.17.0"][..]);
    let aside = "its notes on skills and permissions stay beside it; what it asks a model besides, such as a title or \
                 whether a tool may run, goes without it";
    let mut native = Native { aside, tested, ..Native::default() };
    if let Some(text) = prompt(policy, PromptMode::Override) {
        let file = native.write(folder, "system.md", text.to_owned());
        native.set("CODEX_CONFIG", json!({"model_instructions_file": file}).to_string());
        // The one that comes with the adapter runs, and not another the person has named.
        native.set("CODEX_PATH", "");
        native.sees_to(Part::SystemPrompt, aside);
    }
    native
}

/// Its other parts cannot be had: it reads the person's rules and offers their servers whatever it
/// is told. It gives its version, and no name.
fn grok(policy: &Policy) -> Native {
    let mut native = Native { tested: ("", &["2.0.25"]), ..Native::default() };
    if let Some(text) = prompt(policy, PromptMode::Override) {
        native.say("systemPromptOverride", json!(text));
        let seen = "a title for the session is asked for without it; tried with a key, and not with an account";
        native.sees_to(Part::SystemPrompt, seen);
    }
    native
}

/// An agent of its own, the only one there is: that it is there is the sign that all this was read.
fn opencode(policy: &Policy, folder: &Path) -> Native {
    let prompt = prompt(policy, PromptMode::Override);
    let inherit = policy.inherit.as_ref();

    let mut native = Native { tested: ("OpenCode", &["2.6.7"]), ..Native::default() };
    let rule = |action: &str, effect: &str| json!({"action": action, "resource": "*", "effect": effect});
    let mut config = json!({});
    if prompt.is_some() || policy.tools.is_some() {
        let mut agent = json!({"mode": "primary"});
        if let Some(text) = prompt {
            agent["system"] = json!(text);
            native.sees_to(Part::SystemPrompt, "");
        }
        if let Some(tools) = &policy.tools {
            // The last one that fits is the one that counts.
            let mut rules = vec![rule("*", "deny")];
            for (tools, effect) in [(&tools.allow, "allow"), (&tools.ask, "ask")] {
                rules.extend(each(tools).map(|(server, name)| rule(&format!("{server}_{name}"), effect)));
            }
            agent["permissions"] = Json::Array(rules);
            native.sees_to(Part::Tools, "");
        }
        // The one that gives a session its title asks the model by itself, with a prompt of its own.
        let off = json!({"disabled": true});
        config["default_agent"] = json!(HOST);
        config["agents"] = json!({HOST: agent, "build": off, "plan": off, "title": off});
        native.own = Some(HOST);
    }
    if inherit.is_some_and(|inherit| !inherit.settings) {
        native.set("OPENCODE_CONFIG_DIR", folder.to_string_lossy());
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

/// What it reads of the person's and of the project's is left out together or not at all.
fn qwen(policy: &Policy, folder: &Path) -> Native {
    /// Those it has even so.
    const BUILT_IN: [&str; 6] = ["edit", "get_goal", "notebook_edit", "read_file", "run_shell_command", "update_goal"];
    let mut native = Native { tested: ("qwen-code", &["0.21.10", "0.31.0"]), ..Native::default() };
    if let Some(text) = prompt(policy, PromptMode::Override) {
        let file = native.write(folder, "system.md", text.to_owned());
        native.set("QWEN_SYSTEM_MD", file);
        native.sees_to(Part::SystemPrompt, ASIDE);
    }
    if is_bare(policy) {
        native.args.push("--bare".to_owned());
        native.sees_to(Part::Settings, "of its own tools it keeps only those for files, commands and goals");
        native.sees_to(Part::Project, "");
    } else {
        let together = "the person's settings and the project's are left out together or not at all";
        native.amiss.extend([(Part::Settings, together), (Part::Project, together)]);
    }
    if let Some(tools) = native.tools_alone(policy) {
        native.args.push("--exclude-tools".to_owned());
        native.args.extend(BUILT_IN.map(str::to_owned));
        if each(&tools.allow).next().is_some() {
            native.args.push("--allowed-tools".to_owned());
            native.args.extend(names(&tools.allow));
        }
        native.keeps_to(tools, "default");
    }
    native
}

/// An agent of its own: that it is the one there is, is the sign that all this was read. The
/// person's rules could be left out, and the commands they have it run at each step could not.
fn vibe(policy: &Policy, folder: &Path) -> Native {
    let mut native = Native { tested: ("@mistralai/mistral-vibe", &["3.2.7"]), ..Native::default() };
    let prompt = prompt(policy, PromptMode::Append);
    if prompt.is_none() && policy.tools.is_none() {
        return native;
    }
    // A string is written in TOML as it is in JSON.
    let instructions = json!(prompt.unwrap_or_default());
    let agent = format!("display_name = \"Host\"\ndescription = \"Host\"\ninstructions = {instructions}\n");
    native.write(folder, "cadenza-host.toml", agent);
    native.set("VIBE_AGENT_PATHS", json!([folder.to_string_lossy()]).to_string());
    native.set("VIBE_DEFAULT_AGENT", HOST);
    native.own = Some(HOST);
    if prompt.is_some() {
        native.sees_to(Part::SystemPrompt, ASIDE);
    }
    if let Some(tools) = &policy.tools {
        let named = |tools| each(tools).map(|(server, name)| format!("{server}_{name}"));
        // It looks for a tool by its name, and by what that is in a program.
        let enabled = named(&tools.allow).chain(named(&tools.ask)).flat_map(|name| [name.replace('-', "_"), name]);
        let mut permissions = json!({});
        for (names, permission) in [
            (["bash", "edit", "read_file", "write_file"].map(str::to_owned).to_vec(), "never"),
            (named(&tools.allow).collect(), "always"),
            (named(&tools.ask).collect(), "ask"),
        ] {
            names.into_iter().for_each(|name| permissions[name] = json!({"permission": permission}));
        }
        native.set("VIBE_ENABLED_TOOLS", json!(enabled.collect::<Vec<_>>()).to_string());
        native.set("VIBE_TOOLS", permissions.to_string());
        native.set("VIBE_DISABLED_SKILLS", r#"["*"]"#);
        native.set("VIBE_MCP_SERVERS", "[]");
        native.set("VIBE_DEFAULT_APPROVAL_POLICY", "ask");
        native.asks_in = Some("ask");
        native.sees_to(Part::Tools, "its own tools are offered to the model, and refused");
    }
    native
}

/// What the agent's instructions are to be, when it is by `mode`.
fn prompt(policy: &Policy, mode: PromptMode) -> Option<&str> {
    policy.system_prompt.as_ref().filter(|prompt| prompt.mode == mode).map(|prompt| &*prompt.text)
}

/// Whether nothing of the person's and nothing of the project's is to be read.
fn is_bare(policy: &Policy) -> bool {
    policy.inherit.is_some_and(|inherit| !inherit.settings && !inherit.project)
}

/// The server and the name of each of `tools`.
fn each(tools: &BTreeMap<String, Vec<String>>) -> impl Iterator<Item = (&String, &String)> {
    tools.iter().flat_map(|(server, names)| names.iter().map(move |name| (server, name)))
}

/// What many agents call each of `tools`.
fn names(tools: &BTreeMap<String, Vec<String>>) -> impl Iterator<Item = String> {
    each(tools).map(|(server, name)| format!("mcp__{server}__{name}"))
}

fn of(part: Part, said: &[(Part, &'static str)]) -> Option<&'static str> {
    said.iter().find(|(about, _)| *about == part).map(|(_, what)| *what)
}

impl Native {
    /// `agent`, started so that it is told.
    pub fn start(&self, agent: &AgentProfile) -> AgentProfile {
        let mut agent = agent.clone();
        agent.env.extend(self.env.clone());
        agent.args.extend(self.args.iter().cloned());
        agent
    }

    fn sees_to(&mut self, part: Part, remark: &'static str) {
        self.parts.push((part, remark));
    }

    /// The tools there are to be, where nothing that the person or the project has allowed counts too.
    fn tools_alone<'a>(&mut self, policy: &'a Policy) -> Option<&'a Tools> {
        if !is_bare(policy) {
            let allowed = "what the person or the project has allowed would run too: leave both out with \"inherit\"";
            self.amiss.push((Part::Tools, allowed));
            return None;
        }
        policy.tools.as_ref()
    }

    /// It has no tools but those of its servers, and asks in the mode `asks_in` before any that is
    /// not allowed.
    fn keeps_to(&mut self, tools: &Tools, asks_in: &'static str) {
        self.asks_in = Some(asks_in);
        self.listed = Some(names(&tools.allow).chain(names(&tools.ask)).collect());
        self.sees_to(Part::Tools, OFFERED);
    }

    fn set(&mut self, name: &str, value: impl Into<String>) {
        self.env.insert(name.to_owned(), value.into());
    }

    fn say(&mut self, name: &str, value: Json) {
        self.meta.insert(name.to_owned(), value);
    }

    /// Gives where the file will be.
    fn write(&mut self, folder: &Path, name: &'static str, text: String) -> String {
        self.files.push((name, text));
        folder.join(name).to_string_lossy().into_owned()
    }

    /// What is to be known of how it sees to `part`, if it does.
    pub fn remark(&self, part: Part) -> Option<&'static str> {
        of(part, &self.parts)
    }

    /// What stands in the way of its seeing to `part`, if that can be helped.
    pub fn hindrance(&self, part: Part) -> Option<&'static str> {
        of(part, &self.amiss)
    }

    /// Whether `call` is of a tool that there is not to be.
    pub fn is_unlisted(&self, call: &ToolCall) -> bool {
        let is_listed = |listed: &Vec<String>| call.name.as_ref().is_some_and(|name| listed.contains(name));
        self.listed.as_ref().is_some_and(|listed| !is_listed(listed))
    }

    /// Has `policy` keep the session in the mode in which the agent asks.
    pub fn hold_mode(&self, policy: &mut Policy) -> Result<(), String> {
        let (Some(asks_in), Some(tools)) = (self.asks_in, &policy.tools) else { return Ok(()) };
        let mode = policy.mode.get_or_insert(Fixed { value: asks_in.to_owned(), locked: true, need: tools.need });
        if mode.value != asks_in {
            return Err(format!("mode: with \"tools\" it has to be \"{asks_in}\", in which the agent asks"));
        }
        mode.locked = true;
        if tools.need == Need::Required {
            mode.need = Need::Required;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(written: Json) -> Policy {
        serde_json::from_value(written).unwrap()
    }

    /// Every part there is, with the prompt by `mode`.
    fn strict(mode: &str) -> Policy {
        policy(json!({
            "system_prompt": {"mode": mode, "text": "Be \"brief\""},
            "tools": {"allow": {"host": ["read"]}, "ask": {"host": ["re-write"]}},
            "inherit": {},
        }))
    }

    fn told(agent: &str, policy: &Policy) -> Native {
        native(agent, policy, Path::new("/folder"))
    }

    fn parts(native: &Native) -> Vec<Part> {
        native.parts.iter().map(|(part, _)| *part).collect()
    }

    fn json_in(native: &Native, name: &str) -> Json {
        serde_json::from_str(&native.env[name]).unwrap()
    }

    #[test]
    fn opencode_is_given_an_agent_with_the_tools_there_are_to_be_and_no_other() {
        let native = told("opencode", &strict("override"));
        assert_eq!(parts(&native), [Part::SystemPrompt, Part::Tools, Part::Settings, Part::Project]);
        assert_eq!(native.own, Some("cadenza-host"));
        let config = json_in(&native, "OPENCODE_CONFIG_CONTENT");
        let rule = |action: &str, effect: &str| json!({"action": action, "resource": "*", "effect": effect});
        let expected = json!({
            "mode": "primary",
            "system": "Be \"brief\"",
            "permissions": [rule("*", "deny"), rule("host_read", "allow"), rule("host_re-write", "ask")],
        });
        assert_eq!((&config["default_agent"], &config["agents"]["cadenza-host"]), (&json!("cadenza-host"), &expected));
        assert_eq!(config["permissions"], json!([rule("skill", "deny")]));
        let others = [
            "OPENCODE_CONFIG_DIR",
            "OPENCODE_CONFIG",
            "OPENCODE_DISABLE_CLAUDE_CODE",
            "OPENCODE_DISABLE_PROJECT_CONFIG",
        ];
        assert_eq!(others.map(|name| &*native.env[name]), ["/folder", "", "1", "1"]);
        assert_eq!(native.files, [], "the folder is to be empty");
    }

    #[test]
    fn claude_is_told_with_the_session_and_its_prompt_goes_by_the_protocol() {
        let native = told("claude", &strict("override"));
        assert_eq!(parts(&native), [Part::Settings, Part::Project, Part::Tools]);
        let options = json!({"settingSources": [], "tools": [], "allowedTools": ["mcp__host__read"]});
        assert_eq!(Json::Object(native.meta.clone()), json!({"claudeCode": {"options": options}}));
        assert_eq!((&*native.env["CLAUDE_CODE_EXECUTABLE"], native.asks_in), ("", Some("default")));
        assert_eq!(native.env["ENABLE_CLAUDEAI_MCP_SERVERS"], "false");

        let project = told("claude", &policy(json!({"inherit": {"project": true}, "tools": {}})));
        assert_eq!(parts(&project), [], "it finds the person's rules above it, and what it allows would run");
        assert!([Part::Settings, Part::Tools].iter().all(|part| project.hindrance(*part).is_some()));
        assert_eq!(project.meta["claudeCode"]["options"], json!({"settingSources": ["project", "local"]}));
        let person = told("claude", &policy(json!({"inherit": {"settings": true}})));
        assert_eq!(parts(&person), [Part::Project]);
        assert_eq!(person.meta["claudeCode"]["options"], json!({"settingSources": ["user"]}));
        assert_eq!(person.env.get("ENABLE_CLAUDEAI_MCP_SERVERS"), None, "they are the person's too");
    }

    #[test]
    fn qwen_leaves_out_what_there_is_of_the_person_and_of_the_project_together() {
        let native = told("qwen", &strict("override"));
        assert_eq!(parts(&native), [Part::SystemPrompt, Part::Settings, Part::Project, Part::Tools]);
        let args = "--bare --exclude-tools edit get_goal notebook_edit read_file run_shell_command update_goal \
                    --allowed-tools mcp__host__read";
        assert_eq!(native.args.join(" "), args);
        assert_eq!(native.files, [("system.md", "Be \"brief\"".to_owned())]);
        assert_eq!(native.env["QWEN_SYSTEM_MD"], "/folder/system.md");
        let none_allowed = told("qwen", &policy(json!({"inherit": {}, "tools": {}})));
        assert_eq!(none_allowed.args.last().map(String::as_str), Some("update_goal"));
        let half = told("qwen", &policy(json!({"inherit": {"settings": true}, "tools": {}})));
        assert_eq!((parts(&half), half.args.len()), (vec![], 0));
        assert!([Part::Project, Part::Tools].iter().all(|part| half.hindrance(*part).is_some()));
    }

    #[test]
    fn vibe_is_given_an_agent_and_what_each_tool_may_do() {
        let native = told("vibe", &strict("append"));
        assert_eq!((parts(&native), native.own), (vec![Part::SystemPrompt, Part::Tools], Some("cadenza-host")));
        assert!(native.files[0].1.ends_with("instructions = \"Be \\\"brief\\\"\"\n"), "{:?}", native.files);
        let enabled = json!(["host_read", "host_read", "host_re_write", "host_re-write"]);
        assert_eq!(json_in(&native, "VIBE_ENABLED_TOOLS"), enabled);
        let permissions = json_in(&native, "VIBE_TOOLS");
        let permission = |name: &str| permissions[name]["permission"].clone();
        assert_eq!(["bash", "host_read", "host_re-write"].map(permission), ["never", "always", "ask"]);
        assert_eq!(told("vibe", &strict("override")).remark(Part::SystemPrompt), None);
        assert_eq!(told("vibe", &policy(json!({"inherit": {}}))).env, BTreeMap::new());
    }

    #[test]
    fn some_take_only_a_prompt_each_in_its_own_place() {
        let codex = told("codex", &strict("override"));
        assert_eq!(json_in(&codex, "CODEX_CONFIG"), json!({"model_instructions_file": "/folder/system.md"}));
        assert_eq!((codex.files.len(), &*codex.env["CODEX_PATH"]), (1, ""));
        let grok = told("grok", &strict("override"));
        assert_eq!(grok.meta["systemPromptOverride"], "Be \"brief\"");
        let antigravity = told("agy", &strict("append"));
        assert_eq!(antigravity.meta["antigravity"]["systemPrompt"], json!({"append": "Be \"brief\""}));
        for native in [codex, grok, antigravity] {
            assert_eq!((parts(&native), native.asks_in), (vec![Part::SystemPrompt], None));
        }
        for (agent, mode) in [("codex", "append"), ("grok", "append"), ("agy", "override")] {
            assert_eq!(parts(&told(agent, &strict(mode))), [], "{agent}");
        }
    }

    #[test]
    fn nothing_is_changed_that_is_not_asked_for() {
        for agent in ["agy", "claude", "codex", "devin", "grok", "kimi", "muse", "opencode", "qwen", "vibe"] {
            let Native { env, args, meta, files, parts, .. } = told(agent, &Policy::default());
            assert!(env.is_empty() && args.is_empty() && meta.is_empty() && files.is_empty(), "{agent}");
            assert_eq!(parts, [], "{agent}");
        }
        // It takes no prompt beside its own, and is not said to.
        let beside = policy(json!({"system_prompt": {"mode": "append", "text": "a"}, "inherit": {"settings": true}}));
        let native = told("opencode", &beside);
        assert_eq!((native.parts, native.own, native.env.len()), (vec![(Part::Project, "")], None, 2));
        assert_eq!(told("another", &beside), Native::default());
    }

    #[test]
    fn a_tool_that_is_not_listed_is_told_by_its_name() {
        let call = |name: Option<&str>| ToolCall { name: name.map(str::to_owned), ..ToolCall::unknown("1".into()) };
        let native = told("claude", &strict("override"));
        for (name, is_unlisted) in
            [(Some("mcp__host__re-write"), false), (Some("mcp__host__other"), true), (Some("Bash"), true), (None, true)]
        {
            assert_eq!(native.is_unlisted(&call(name)), is_unlisted, "{name:?}");
            assert!(!told("opencode", &strict("override")).is_unlisted(&call(name)), "it is refused there");
        }
    }

    #[test]
    fn the_mode_is_one_in_which_the_agent_asks() {
        let native = told("claude", &strict("override"));
        let held = |mode: Json| {
            let mut policy = Policy { mode: serde_json::from_value(mode).unwrap(), ..strict("override") };
            native.hold_mode(&mut policy).map(|()| policy.mode.unwrap())
        };
        let expected = Fixed { value: "default".to_owned(), locked: true, need: Need::Required };
        assert_eq!(held(json!(null)), Ok(expected.clone()));
        assert_eq!(held(json!({"value": "default", "need": "preferred"})), Ok(expected));
        assert!(held(json!({"value": "auto"})).unwrap_err().starts_with("mode: with \"tools\" it has to be"));
        let mut plain = Policy::default();
        assert_eq!((native.hold_mode(&mut plain), plain.mode), (Ok(()), None));
    }
}
