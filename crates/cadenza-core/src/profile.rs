//! What some agents have to be told in their own way, since the protocol has no word for it.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value as Json, json};

use crate::config::AgentProfile;
use crate::policy::{
    Approve, Fixed, Function, Inherit, Need, Part, Policy, PromptMode, SystemPrompt, Tools, fingerprint,
};
use crate::tool::ToolCall;

/// How an agent is told of a policy, besides the protocol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Native {
    /// What it finds in its environment besides what is there.
    pub env: BTreeMap<String, String>,
    /// What it is started with after its own arguments.
    pub args: Vec<String>,
    /// What it is started with before the first of them that is its command `agent`.
    pub before: Vec<String>,
    /// What goes along when a session is opened, in the place the protocol leaves for it.
    pub meta: Map<String, Json>,
    /// What it reads, by the name of each file in the folder made for it.
    pub files: Vec<(&'static str, String)>,
    /// The parts of the policy that this sees to, each with what is to be known of how.
    pub parts: Vec<(Part, &'static str)>,
    /// The `_meta` extension that, when the agent announces it, vouches for a part.
    pub extensions: Vec<(Part, &'static str)>,
    /// Those of them that something of the person's or of the project's may undo.
    pub unsure: Vec<Part>,
    /// The parts that it would see to under another policy, each with what stands in the way.
    pub amiss: Vec<(Part, &'static str)>,
    /// What is to be known of a system prompt it is given by the protocol.
    pub aside: &'static str,
    /// What is to be known of a server that it is given by its address.
    pub far: &'static str,
    /// How the agent names itself, and the versions in which this is known to work.
    pub tested: (&'static str, &'static [&'static str]),
    /// The value that one of its settings has once the agent has taken this in, and is to keep.
    pub own: Option<&'static str>,
    /// The mode in which it asks before each tool that it was not told to run.
    pub asks_in: Option<&'static str>,
    /// Where it offers more tools than there are to be, the names of those that there are: it asks
    /// before the others, and says which one it is.
    pub listed: Option<Vec<String>>,
    /// The agent keeps the system prompt that a session was made with, and ignores a new one on resume.
    pub keeps_prompt: bool,
}

/// The `_meta` extension by which Antigravity announces that it appends a system prompt.
pub const ANTIGRAVITY_SYSTEM_PROMPT_APPEND: &str = "antigravity.systemPrompt.append";

/// The agent, the mode or the file that is the host's.
const HOST: &str = "cadenza-host";
const ASIDE: &str = "what it asks a model besides, such as a title for the session, goes without it";
const OFFERED: &str = "the other tools of the servers are offered to the model, and refused";
const FUNCTIONS: [Function; 5] =
    [Function::WebSearch, Function::WebFetch, Function::Browser, Function::Screen, Function::Subagents];

/// How the agent known here as `agent` is told of `policy`. What this does not see to is for the
/// protocol, or cannot be had. `folder` is where its files will be, and nothing else.
pub fn native(agent: &str, policy: &Policy, folder: &Path) -> Native {
    let mut native = match agent {
        "agy" => antigravity(policy),
        "claude" => claude(policy),
        "codex" => codex(policy, folder),
        // Devin gives no proof of whose server it is on any version.
        "devin" => Native { tested: ("affogato", &[]), ..Native::default() },
        "grok" => grok(policy),
        "muse" => Native { tested: ("muse", &["1.5.5"]), ..Native::default() },
        "opencode" => opencode(policy, folder),
        "qwen" => qwen(policy, folder),
        "vibe" => vibe(policy, folder),
        _ => Native::default(),
    };
    if let Some(approve) = &policy.approve {
        native.tells_tools(agent, approve);
    }
    if native.remark(Part::Tools).is_some() {
        native.parts.retain(|(part, _)| !matches!(part, Part::Off(_)));
        native.unsure.clear();
        for function in policy.turn_off.keys() {
            native.sees_to(Part::Off(*function), "with all that it has of its own, by \"tools\"");
        }
    }
    native
}

/// Tells one way of telling `agent` of policies from another. What was tried with one says nothing of
/// the next. None where there is none but the protocol.
pub fn way(agent: &str) -> Option<String> {
    let tools = Tools {
        allow: BTreeMap::from([("a".to_owned(), vec!["b".to_owned()])]),
        ask: BTreeMap::from([("a".to_owned(), vec!["c".to_owned()])]),
        ..Tools::default()
    };
    let of = |mode: PromptMode, others: Policy| {
        let system_prompt = Some(SystemPrompt { mode, text: "d".to_owned(), need: Need::Required });
        let native = native(agent, &Policy { system_prompt, ..others }, Path::new("/"));
        json!([native.env, native.args, native.before, native.meta, native.files])
    };
    let kept = Policy { tools: Some(tools), inherit: Some(Inherit::default()), ..Policy::default() };
    let turn_off = FUNCTIONS.map(|function| (function, Need::Required)).into();
    let without = Policy { turn_off, ..Policy::default() };
    let modes = [PromptMode::Append, PromptMode::Override];
    let ways = modes.map(|mode| [of(mode, kept.clone()), of(mode, without.clone())]);
    (native(agent, &Policy::default(), Path::new("/")).tested != Native::default().tested)
        .then(|| fingerprint(&json!(ways).to_string()))
}

/// Its other parts cannot be had: what the person has allowed for good runs whatever it is told.
fn antigravity(policy: &Policy) -> Native {
    let far = "by address, one that asks the agent something in the middle of a call, as a browser's does, may wait \
               for good (seen in 1.6.3): give such a server as a command";
    let mut native = Native { tested: ("Antigravity ACP Server", &["1.6.3", "1.6.4"]), far, ..Native::default() };
    if let Some(text) = prompt(policy, PromptMode::Append) {
        native.say("antigravity", json!({"systemPrompt": {"append": text}}));
        native.sees_to(Part::SystemPrompt, ASIDE);
        native.extensions.push((Part::SystemPrompt, ANTIGRAVITY_SYSTEM_PROMPT_APPEND));
    }
    native
}

fn claude(policy: &Policy) -> Native {
    let tested = ("@agentclientprotocol/claude-agent-acp", &["0.119.2", "0.120.1"][..]);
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
    let off = native.goes_without(
        policy,
        &[
            (Function::WebSearch, &["WebSearch"]),
            (Function::WebFetch, &["WebFetch"]),
            // A workflow is made of them.
            (Function::Subagents, &["Agent", "Workflow"]),
        ],
        "",
    );
    if !off.is_empty() {
        options["disallowedTools"] = json!(off);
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
    let tested = ("@agentclientprotocol/codex-acp", &["2.17.0", "2.18.0"][..]);
    let aside = "its notes on skills and permissions stay beside it; what it asks a model besides, such as a title or \
                 whether a tool may run, goes without it";
    let mut native = Native { aside, tested, ..Native::default() };
    let mut config = json!({});
    if let Some(text) = prompt(policy, PromptMode::Override) {
        config["model_instructions_file"] = json!(native.write(folder, "system.md", text.to_owned()));
        native.sees_to(Part::SystemPrompt, aside);
    }
    let pages = "its web search is what reads pages too";
    let fetch = Part::Off(Function::WebFetch);
    if policy.turn_off.contains_key(&Function::WebSearch) {
        config["web_search"] = json!("disabled");
        native.sees_to(Part::Off(Function::WebSearch), pages);
        if policy.turn_off.contains_key(&Function::WebFetch) {
            native.sees_to(fetch, pages);
        }
    } else if policy.turn_off.contains_key(&Function::WebFetch) {
        native.amiss.push((fetch, pages));
    }
    if policy.turn_off.contains_key(&Function::Subagents) {
        native.sees_to(
            Part::Off(Function::Subagents),
            "a title for the session is asked for by the person's own settings",
        );
        // The newer models start agents without the features, and the person may have turned those on.
        config["features"] = json!({"multi_agent": false, "multi_agent_v2": false});
        config["agents"] = json!({"enabled": false});
    }
    if config != json!({}) {
        native.set("CODEX_CONFIG", config.to_string());
        // The one that comes with the adapter runs, and not another the person has named.
        native.set("CODEX_PATH", "");
    }
    native
}

/// Its other parts cannot be had: it reads the person's rules and offers their servers whatever it
/// is told. It gives its version, and no name.
fn grok(policy: &Policy) -> Native {
    let mut native = Native { tested: ("", &["2.0.25"]), ..Native::default() };
    let seen = "a title for the session is asked for without it; tried with a key, and not with an account";
    if let Some(text) = prompt(policy, PromptMode::Append) {
        native.say("rules", json!(text));
        native.sees_to(Part::SystemPrompt, seen);
        native.keeps_prompt = true;
    }
    if let Some(text) = prompt(policy, PromptMode::Override) {
        native.say("systemPromptOverride", json!(text));
        native.sees_to(Part::SystemPrompt, seen);
    }
    if policy.turn_off.contains_key(&Function::WebSearch) {
        // --disable-web-search takes WebFetch away too.
        native.before.extend(["--deny", "web_search"].map(str::to_owned));
        native.sees_to(Part::Off(Function::WebSearch), "the search tool is offered to the model, and refused");
    }
    if policy.turn_off.contains_key(&Function::WebFetch) {
        native.set("GROK_WEB_FETCH", "0");
        native.sees_to(Part::Off(Function::WebFetch), "");
    }
    if policy.turn_off.contains_key(&Function::Subagents) {
        native.before.push("--no-subagents".to_owned());
        native.set("GROK_WORKFLOWS", "0");
        let gone = "its tool that runs code goes with them, since that starts agents too";
        native.sees_to(Part::Off(Function::Subagents), gone);
    }
    native
}

/// An agent of its own, the only one there is: that it is there is the sign that all this was read.
fn opencode(policy: &Policy, folder: &Path) -> Native {
    let replaced = prompt(policy, PromptMode::Override);
    let added = prompt(policy, PromptMode::Append);
    let inherit = policy.inherit.as_ref();

    let mut native = Native { tested: ("OpenCode", &["2.6.7"]), ..Native::default() };
    let rule = |action: &str, effect: &str| json!({"action": action, "resource": "*", "effect": effect});
    let mut config = json!({});
    let off = native.goes_without(
        policy,
        &[
            (Function::WebSearch, &["websearch"]),
            (Function::WebFetch, &["webfetch"]),
            // It starts a session of its own by code too, or at a time that it sets.
            (
                Function::Subagents,
                &[
                    "subagent",
                    "opencode_session_create",
                    "opencode_session_prompt",
                    "automation_create",
                    "automation_update",
                ],
            ),
        ],
        "an agent of its own that the person or the project has set up, and lets it by name, still has it",
    );
    let mut denied: Vec<Json> = off.iter().map(|action| rule(action, "deny")).collect();
    if let Some(text) = added {
        config["instructions"] = json!([native.write(folder, "instructions.md", text.to_owned())]);
        let remark = if policy.tools.is_some() { "" } else { ASIDE };
        native.sees_to(Part::SystemPrompt, remark);
    }
    if replaced.is_some() || policy.tools.is_some() {
        let mut agent = json!({"mode": "primary"});
        if let Some(text) = replaced {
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
        denied.push(rule("skill", "deny"));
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
    if !off.is_empty() && policy.tools.is_none() {
        // What an agent of its own is let do counts for more than what all of them are.
        let own: &[&str] = if replaced.is_some() { &[HOST] } else { &["build", "plan"] };
        for agent in own.iter().chain(&["general", "explore"]) {
            config["agents"][*agent]["permissions"] = json!(denied);
        }
    }
    if !off.is_empty() && !is_bare(policy) {
        native.unsure.extend(native.parts.iter().map(|(part, _)| *part).filter(|part| matches!(part, Part::Off(_))));
    }
    if !denied.is_empty() {
        config["permissions"] = json!(denied);
    }
    if config != json!({}) {
        native.set("OPENCODE_CONFIG_CONTENT", config.to_string());
    }
    native
}

/// What Qwen sees the screen with, and moves the mouse and the keys. It takes no pattern for them.
const SCREEN: [&str; 34] = [
    "computer_use__bring_to_front",
    "computer_use__check_for_update",
    "computer_use__check_permissions",
    "computer_use__click",
    "computer_use__double_click",
    "computer_use__drag",
    "computer_use__end_session",
    "computer_use__get_accessibility_tree",
    "computer_use__get_agent_cursor_state",
    "computer_use__get_config",
    "computer_use__get_cursor_position",
    "computer_use__get_recording_state",
    "computer_use__get_screen_size",
    "computer_use__get_window_state",
    "computer_use__hotkey",
    "computer_use__kill_app",
    "computer_use__launch_app",
    "computer_use__list_apps",
    "computer_use__list_windows",
    "computer_use__move_cursor",
    "computer_use__press_key",
    "computer_use__replay_trajectory",
    "computer_use__right_click",
    "computer_use__scroll",
    "computer_use__set_agent_cursor_enabled",
    "computer_use__set_agent_cursor_motion",
    "computer_use__set_agent_cursor_style",
    "computer_use__set_config",
    "computer_use__set_value",
    "computer_use__start_recording",
    "computer_use__start_session",
    "computer_use__stop_recording",
    "computer_use__type_text",
    "computer_use__zoom",
];

/// What it reads of the person's and of the project's is left out together or not at all.
fn qwen(policy: &Policy, folder: &Path) -> Native {
    /// Those it has even so.
    const BUILT_IN: [&str; 6] = ["edit", "get_goal", "notebook_edit", "read_file", "run_shell_command", "update_goal"];
    let mut native = Native { tested: ("qwen-code", &["0.21.10", "0.31.0", "0.31.1", "0.32.0"]), ..Native::default() };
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
    let mut excluded = native.goes_without(
        policy,
        &[
            (Function::WebSearch, &["web_search"]),
            (Function::WebFetch, &["web_fetch"]),
            (Function::Browser, &["computer_use__page"]),
            (Function::Screen, &SCREEN),
            (Function::Subagents, &["agent", "create_sub_session", "team_create", "workflow"]),
        ],
        "",
    );
    let tools = native.tools_alone(policy);
    if tools.is_some() {
        excluded.extend(BUILT_IN);
    }
    if !excluded.is_empty() {
        native.args.push("--exclude-tools".to_owned());
        native.args.extend(excluded.into_iter().map(str::to_owned));
    }
    if let Some(tools) = tools {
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
    let far = "by address, each call is a new session with the server (seen in 3.2.7): give one that has to remember \
               something, as a browser's does, as a command";
    let mut native = Native { tested: ("@mistralai/mistral-vibe", &["3.2.7", "3.2.9"]), far, ..Native::default() };
    let off = native.goes_without(
        policy,
        &[(Function::WebSearch, &["web_search"]), (Function::WebFetch, &["web_fetch"])],
        "",
    );
    if !off.is_empty() {
        native.set("VIBE_DISABLED_TOOLS", json!(off).to_string());
    }
    if policy.turn_off.contains_key(&Function::Subagents) {
        native.sees_to(Part::Off(Function::Subagents), "");
    }
    if policy.turn_off.contains_key(&Function::Subagents) || policy.tools.is_some() {
        // It starts them by code, and a list of tools has no word for that.
        native.set("VIBE_ENABLE_SUBAGENTS", "false");
    }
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
    each(tools).map(|(server, name)| full_name(server, name))
}

fn full_name(server: &str, name: &str) -> String {
    format!("mcp__{server}__{name}")
}

/// `more` beside what is in `all`. It is the last to be said, and so counts where both say something.
fn beside(mut all: Map<String, Json>, more: Map<String, Json>) -> Map<String, Json> {
    for (name, value) in more {
        let both = match (all.remove(&name), value) {
            (Some(Json::Object(before)), Json::Object(value)) => Json::Object(beside(before, value)),
            (Some(Json::Array(before)), Json::Array(value)) => Json::Array(before.into_iter().chain(value).collect()),
            (_, value) => value,
        };
        all.insert(name, both);
    }
    all
}

fn of(part: Part, said: &[(Part, &'static str)]) -> Option<&'static str> {
    said.iter().find(|(about, _)| *about == part).map(|(_, what)| *what)
}

/// Muse rewrites punctuation to underscores. Only these names cannot be another name rewritten.
pub fn muse_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|letter| letter.is_ascii_alphanumeric())
}

/// Devin first contacts the server after release, so the name is all the host can check before then.
pub(crate) fn server_check(agent: &str) -> &'static str {
    match agent {
        "devin" => "give each server a unique name and check that it was asked for its tools in the first turn",
        _ => "check that each server was asked for its tools",
    }
}

impl Native {
    /// `agent`, started so that it is told. What is there already of a configuration in `env`ironment
    /// stays beside it, unless the person's settings are to be left out.
    pub fn start(&self, agent: &AgentProfile, env: impl Fn(&str) -> Option<String>) -> AgentProfile {
        let mut agent = agent.clone();
        let is_kept = self.remark(Part::Settings).is_none();
        for (name, value) in &self.env {
            let before = agent.env.get(name).cloned().or_else(|| env(name)).filter(|_| is_kept);
            let both = before.and_then(|before| {
                let [before, value] = [&*before, value].map(serde_json::from_str::<Map<String, Json>>);
                Some(Json::Object(beside(before.ok()?, value.ok()?)).to_string())
            });
            agent.env.insert(name.clone(), both.unwrap_or_else(|| value.clone()));
        }
        let at = agent.args.iter().position(|arg| arg == "agent").unwrap_or_default();
        agent.args.splice(at..at, self.before.iter().cloned());
        agent.args.extend(self.args.iter().cloned());
        agent
    }

    fn sees_to(&mut self, part: Part, remark: &'static str) {
        self.parts.push((part, remark));
    }

    /// Sees to it that the agent goes without what is to be turned off, of what it has: gives the
    /// names of its tools for that.
    fn goes_without(
        &mut self,
        policy: &Policy,
        known: &[(Function, &[&'static str])],
        remark: &'static str,
    ) -> Vec<&'static str> {
        let off = known.iter().filter(|(function, _)| policy.turn_off.contains_key(function));
        let mut names = Vec::new();
        for (function, tools) in off {
            self.sees_to(Part::Off(*function), remark);
            names.extend(*tools);
        }
        names
    }

    /// Sees to it that a tool to approve is known when it is asked for, of the agents that say whose it is.
    fn tells_tools(&mut self, agent: &str, approve: &Approve) {
        let mut names = approve.tools.iter().flat_map(|(server, names)| names.iter().chain([server]));
        match agent {
            "agy" | "claude" | "grok" => self.sees_to(Part::Approve, ""),
            "devin" => {
                self.sees_to(Part::Approve, server_check(agent));
                self.unsure.push(Part::Approve);
            }
            "muse" if names.any(|name| !muse_name(name)) => {
                self.amiss.push((Part::Approve, "Muse can tell names apart only for ASCII letters and digits"));
            }
            "muse" => self.sees_to(Part::Approve, ""),
            "qwen" => {
                let review = "in its mode \"auto\", in which it begins, a model of its own decides. Where that cannot, it \
                              asks for a review, which is not approved here";
                self.sees_to(Part::Approve, review);
            }
            "codex" => {
                let twin = "in its mode \"agent\", in which it begins, a model of its own decides and nobody is asked. A \
                            server of the same name in the person's own settings takes the place of yours: accept this \
                            once yours was asked for its tools";
                self.sees_to(Part::Approve, twin);
                self.unsure.push(Part::Approve);
            }
            "vibe" if names.any(|name| name.contains('-')) => {
                self.amiss.push((Part::Approve, "it writes - in a name as _, so that another could be taken for it"));
            }
            "vibe" => self.sees_to(Part::Approve, ""),
            "kimi" => self.amiss.push((Part::Approve, "it names a tool only in the title, which is for people")),
            "opencode" => {
                let code = "it runs the tools of servers without asking, unless the person's or the project's rules \
                            have it ask, and then it asks for the code that calls them";
                self.amiss.push((Part::Approve, code));
            }
            _ => {}
        }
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

    /// The `_meta` extension that vouches for `part`, if one does.
    pub fn extension(&self, part: Part) -> Option<&'static str> {
        of(part, &self.extensions)
    }

    /// What stands in the way of its seeing to `part`, if that can be helped.
    pub fn hindrance(&self, part: Part) -> Option<&'static str> {
        of(part, &self.amiss)
    }

    /// Whether `call` is of a tool that there is not to be.
    pub fn is_unlisted(&self, call: &ToolCall) -> bool {
        let name = call.of_server().map(|(server, name)| full_name(server, name));
        self.listed.as_ref().is_some_and(|listed| name.is_none_or(|name| !listed.contains(&name)))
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
    use crate::tool::{Origin, Tool};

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
        assert_eq!((&grok.meta["systemPromptOverride"], grok.keeps_prompt), (&json!("Be \"brief\""), false));
        let grok_append = told("grok", &strict("append"));
        assert_eq!((&grok_append.meta["rules"], grok_append.keeps_prompt), (&json!("Be \"brief\""), true));
        let antigravity = told("agy", &strict("append"));
        assert_eq!(antigravity.meta["antigravity"]["systemPrompt"], json!({"append": "Be \"brief\""}));
        for native in [codex, grok, grok_append, antigravity] {
            assert_eq!((parts(&native), native.asks_in), (vec![Part::SystemPrompt], None));
        }
        for (agent, mode) in [("codex", "append"), ("agy", "override")] {
            assert_eq!(parts(&told(agent, &strict(mode))), [], "{agent}");
        }
    }

    fn without(functions: &[&str]) -> Policy {
        policy(
            json!({"turn_off": functions.iter().map(|&name| (name.to_owned(), json!("required"))).collect::<Json>()}),
        )
    }

    fn off(native: &Native) -> Vec<Function> {
        native.parts.iter().filter_map(|(part, _)| if let Part::Off(it) = part { Some(*it) } else { None }).collect()
    }

    #[test]
    fn each_function_is_turned_off_alone_in_the_agents_own_words() {
        use Function::{Browser, Screen, Subagents, WebFetch, WebSearch};
        let every = without(&["web_search", "web_fetch", "browser", "screen", "subagents"]);
        for (agent, functions) in [
            ("claude", &[WebSearch, WebFetch, Subagents][..]),
            ("codex", &[WebSearch, WebFetch, Subagents]),
            ("grok", &[WebSearch, WebFetch, Subagents]),
            ("opencode", &[WebSearch, WebFetch, Subagents]),
            ("qwen", &[WebSearch, WebFetch, Browser, Screen, Subagents]),
            ("vibe", &[WebSearch, WebFetch, Subagents]),
            ("agy", &[]),
            ("kimi", &[]),
            ("devin", &[]),
            ("muse", &[]),
        ] {
            assert_eq!(off(&told(agent, &every)), functions, "{agent}");
        }

        let claude = told("claude", &without(&["web_fetch"]));
        assert_eq!(claude.meta["claudeCode"]["options"], json!({"disallowedTools": ["WebFetch"]}));
        let codex = told("codex", &without(&["web_search"]));
        assert_eq!(json_in(&codex, "CODEX_CONFIG"), json!({"web_search": "disabled"}));
        let codex = told("codex", &without(&["subagents"]));
        let features = json!({"multi_agent": false, "multi_agent_v2": false});
        assert_eq!(json_in(&codex, "CODEX_CONFIG"), json!({"features": features, "agents": {"enabled": false}}));
        let grok = told("grok", &without(&["subagents"]));
        assert_eq!((&*grok.before, &*grok.env["GROK_WORKFLOWS"]), (&["--no-subagents".to_owned()][..], "0"));
        let qwen = told("qwen", &without(&["web_search", "browser"]));
        assert_eq!(qwen.args.join(" "), "--exclude-tools web_search computer_use__page");
        let vibe = told("vibe", &without(&["web_search"]));
        assert_eq!((json_in(&vibe, "VIBE_DISABLED_TOOLS"), vibe.env.len()), (json!(["web_search"]), 1));
        let vibe = told("vibe", &without(&["subagents"]));
        assert_eq!((&*vibe.env["VIBE_ENABLE_SUBAGENTS"], vibe.env.len()), ("false", 1));
        assert_eq!(told("vibe", &strict("append")).env["VIBE_ENABLE_SUBAGENTS"], "false", "no list has them");
    }

    #[test]
    fn codex_cannot_turn_off_page_reading_by_itself() {
        let native = told("codex", &without(&["web_fetch"]));
        assert_eq!((off(&native), native.env.len(), native.before.len()), (vec![], 0, 0));
        assert!(native.hindrance(Part::Off(Function::WebFetch)).is_some());
        let both = told("codex", &without(&["web_search", "web_fetch"]));
        assert_eq!(json_in(&both, "CODEX_CONFIG"), json!({"web_search": "disabled"}));
        assert_eq!(off(&both), [Function::WebSearch, Function::WebFetch]);
        assert!(both.unsure.is_empty());
    }

    #[test]
    fn grok_turns_off_search_and_page_reading_independently() {
        use Function::{WebFetch, WebSearch};
        for (functions, expected) in [
            (vec!["web_search"], vec![WebSearch]),
            (vec!["web_fetch"], vec![WebFetch]),
            (vec!["web_search", "web_fetch"], vec![WebSearch, WebFetch]),
        ] {
            let native = told("grok", &without(&functions));
            assert_eq!(off(&native), expected);
            assert!(native.unsure.is_empty());
            for value in ["0", "1"] {
                let agent = AgentProfile {
                    name: "grok".to_owned(),
                    command: "grok".to_owned(),
                    args: vec!["agent".to_owned(), "stdio".to_owned()],
                    env: BTreeMap::from([("GROK_WEB_FETCH".to_owned(), value.to_owned())]),
                    adapter: None,
                };
                let started = native.start(&agent, |_| None);
                let search =
                    if expected.contains(&WebSearch) { "--deny web_search agent stdio" } else { "agent stdio" };
                assert_eq!(started.args.join(" "), search);
                assert_eq!(started.env["GROK_WEB_FETCH"], if expected.contains(&WebFetch) { "0" } else { value });
            }
        }
    }

    #[test]
    fn opencode_denies_in_each_of_its_agents_and_not_for_sure_in_those_of_the_person() {
        let deny = |action: &str| json!([{"action": action, "resource": "*", "effect": "deny"}]);
        let native = told("opencode", &without(&["web_fetch"]));
        let config = json_in(&native, "OPENCODE_CONFIG_CONTENT");
        assert_eq!(config["permissions"], deny("webfetch"));
        for agent in ["build", "plan", "general", "explore"] {
            assert_eq!(config["agents"][agent]["permissions"], deny("webfetch"), "{agent}");
        }
        assert_eq!(native.unsure, [Part::Off(Function::WebFetch)]);
        let alone = Policy { inherit: Some(Inherit::default()), ..without(&["web_fetch"]) };
        assert_eq!(told("opencode", &alone).unsure, []);
    }

    #[test]
    fn an_agent_with_a_list_of_tools_has_none_of_its_own_to_turn_off() {
        let policy = Policy { turn_off: without(&["web_search", "screen"]).turn_off, ..strict("append") };
        for agent in ["claude", "opencode", "qwen", "vibe"] {
            let native = told(agent, &policy);
            assert_eq!((off(&native).len(), native.unsure.len()), (2, 0), "{agent}");
        }
    }

    #[test]
    fn what_the_person_has_set_in_the_same_place_stays_beside_it() {
        let agent = AgentProfile {
            name: "codex".to_owned(),
            command: "codex-acp".to_owned(),
            args: vec!["own".to_owned(), "agent".to_owned(), "stdio".to_owned()],
            env: BTreeMap::new(),
            adapter: None,
        };
        let env =
            |name: &str| (name == "CODEX_CONFIG").then(|| r#"{"model": "o", "features": {"a": true}}"#.to_owned());
        let started = told("codex", &without(&["subagents"])).start(&agent, env);
        let features = json!({"a": true, "multi_agent": false, "multi_agent_v2": false});
        let expected = json!({"model": "o", "features": features, "agents": {"enabled": false}});
        assert_eq!(serde_json::from_str::<Json>(&started.env["CODEX_CONFIG"]).unwrap(), expected);
        assert_eq!(started.args, agent.args);
        let started = told("grok", &without(&["subagents"])).start(&agent, env);
        assert_eq!(started.args, ["own", "--no-subagents", "agent", "stdio"]);
        let alone = Policy { inherit: Some(Inherit::default()), ..without(&["web_fetch"]) };
        let env = |_: &str| Some(r#"{"model": "o"}"#.to_owned());
        let started = told("opencode", &alone).start(&agent, env);
        assert_eq!(
            serde_json::from_str::<Json>(&started.env["OPENCODE_CONFIG_CONTENT"]).unwrap()["model"],
            json!(null)
        );
    }

    #[test]
    fn opencode_appends_through_a_private_instructions_file_beside_the_persons_config() {
        let beside = policy(json!({"system_prompt": {"mode": "append", "text": "Be brief"}}));
        let native = told("opencode", &beside);
        assert_eq!(parts(&native), [Part::SystemPrompt]);
        assert_eq!(native.remark(Part::SystemPrompt), Some(ASIDE));
        assert_eq!(native.own, None);
        assert_eq!(native.files, [("instructions.md", "Be brief".to_owned())]);
        assert_eq!(json_in(&native, "OPENCODE_CONFIG_CONTENT"), json!({"instructions": ["/folder/instructions.md"]}));
        assert_eq!(native.env.len(), 1);

        let agent = AgentProfile {
            name: "opencode".to_owned(),
            command: "opencode".to_owned(),
            args: vec!["acp".to_owned()],
            env: BTreeMap::new(),
            adapter: None,
        };
        let env = |name: &str| {
            (name == "OPENCODE_CONFIG_CONTENT")
                .then(|| r#"{"model": "sim/one", "instructions": ["/user/extra.md"]}"#.to_owned())
        };
        let started = native.start(&agent, env);
        assert_eq!(
            serde_json::from_str::<Json>(&started.env["OPENCODE_CONFIG_CONTENT"]).unwrap(),
            json!({"model": "sim/one", "instructions": ["/user/extra.md", "/folder/instructions.md"]})
        );

        let strict_append = told("opencode", &strict("append"));
        assert_eq!(parts(&strict_append), [Part::SystemPrompt, Part::Tools, Part::Settings, Part::Project]);
        assert_eq!(strict_append.remark(Part::SystemPrompt), Some(""));
        assert_eq!(strict_append.own, Some("cadenza-host"));
        assert_eq!(strict_append.files, [("instructions.md", "Be \"brief\"".to_owned())]);
        let config = json_in(&strict_append, "OPENCODE_CONFIG_CONTENT");
        assert_eq!(config["instructions"], json!(["/folder/instructions.md"]));
        assert_eq!(config["agents"]["cadenza-host"]["system"], json!(null));
        let started = strict_append.start(&agent, env);
        assert_eq!(
            serde_json::from_str::<Json>(&started.env["OPENCODE_CONFIG_CONTENT"]).unwrap()["instructions"],
            json!(["/folder/instructions.md"]),
            "the person's own OPENCODE_CONFIG_CONTENT is dropped with inherit: {{}}"
        );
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
        let native = told("qwen", &beside);
        assert_eq!((native.parts, native.own, native.env.len()), (vec![], None, 0));
        assert_eq!(told("another", &beside), Native::default());
    }

    #[test]
    fn a_tool_that_is_not_listed_is_told_by_its_name() {
        let tool = |name: &str, origin| Some(Tool { name: name.to_owned(), origin });
        let of = |server: &str| Origin::Server(server.to_owned());
        let native = told("claude", &strict("override"));
        for (tool, is_unlisted) in [
            (tool("re-write", of("host")), false),
            (tool("re-write", of("other")), true),
            (tool("other", of("host")), true),
            (tool("re-write", Origin::Unsaid), true),
            (tool("Bash", Origin::Own), true),
            (None, true),
        ] {
            let call = ToolCall { tool, ..ToolCall::unknown("1".into()) };
            assert_eq!(native.is_unlisted(&call), is_unlisted, "{:?}", call.tool);
            assert!(!told("opencode", &strict("override")).is_unlisted(&call), "it is refused there");
        }
    }

    #[test]
    fn a_tool_is_approved_only_where_the_agent_says_whose_it_is() {
        let of = |agent: &str, server: &str| {
            let native = told(agent, &policy(json!({"approve": {"tools": {server: ["read"]}}})));
            let is_plain = native.env.is_empty() && native.args.is_empty() && native.meta.is_empty();
            assert!(is_plain && native.before.is_empty() && native.files.is_empty(), "{agent} is told nothing");
            let is_known = native.remark(Part::Approve).is_some();
            assert!(is_known || native.hindrance(Part::Approve).is_some(), "{agent}");
            (is_known, native.unsure.contains(&Part::Approve))
        };
        for agent in ["agy", "claude", "grok", "muse", "qwen", "vibe"] {
            assert_eq!(of(agent, "docs"), (true, false), "{agent}");
        }
        assert_eq!(of("codex", "docs"), (true, true));
        assert_eq!(of("devin", "my-docs"), (true, true));
        assert_eq!(of("muse", "my-docs"), (false, false));
        assert_eq!(of("muse", "my_docs"), (false, false));
        assert_eq!(of("vibe", "my-docs"), (false, false));
        for agent in ["kimi", "opencode"] {
            assert_eq!(of(agent, "docs"), (false, false), "{agent}");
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
