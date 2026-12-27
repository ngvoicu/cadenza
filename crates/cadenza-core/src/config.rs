//! What the person sets up once, for every agent: the MCP servers they are given, and which agents
//! there are.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::agent::Build;
use crate::policy::Part;

/// An MCP server that agents are given besides their own: a browser, for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub at: ServerAt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerAt {
    Program { program: PathBuf, args: Vec<String>, env: BTreeMap<String, String> },
    Address { url: String, headers: BTreeMap<String, String> },
}

/// An agent, and what starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProfile {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    /// What it finds in its environment besides what is there.
    pub env: BTreeMap<String, String>,
    /// The npm package that `command` is of, when it is not the agent itself but what speaks ACP
    /// for it.
    pub adapter: Option<&'static str>,
}

impl AgentProfile {
    /// Whether it is `agent`, by its name or by the file that starts it: a person may call it something else.
    pub fn is(&self, agent: &str) -> bool {
        self.name == agent || Path::new(&self.command).file_name().is_some_and(|file| file == agent)
    }
}

/// The agents known by name, and the command that makes each speak ACP over its standard streams.
const AGENTS: [(&str, &str, &[&str]); 10] = [
    // What serves one session has no part in another, nor in the servers that one is given.
    ("agy", "agy", &["acp", "--process-per-session"]),
    ("claude", "claude-agent-acp", &[]),
    ("codex", "codex-acp", &[]),
    ("devin", "devin", &["acp", "--process-model", "in-process"]),
    ("grok", "grok", &["--no-auto-update", "agent", "stdio"]),
    ("kimi", "kimi", &["acp"]),
    ("muse", "muse", &["acp"]),
    ("opencode", "opencode", &["acp"]),
    ("qwen", "qwen", &["--acp"]),
    ("vibe", "vibe-acp", &[]),
];

/// The npm packages of the commands above that are not the agent itself.
const ADAPTERS: [(&str, &str); 2] =
    [("claude-agent-acp", "@agentclientprotocol/claude-agent-acp"), ("codex-acp", "@agentclientprotocol/codex-acp")];

/// The form that other programs have their servers in too.
#[derive(Deserialize)]
struct ServerList {
    #[serde(rename = "mcpServers")]
    servers: BTreeMap<String, ServerEntry>,
}

/// A server as it is listed: a program or an address.
#[derive(Debug, Deserialize)]
pub struct ServerEntry {
    #[serde(rename = "type")]
    kind: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// What other programs have in theirs.
    #[serde(flatten)]
    other: BTreeMap<String, IgnoredAny>,
}

/// It is of this program alone, so that what is not known in it is a mistake.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentList {
    agents: BTreeMap<String, AgentEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentEntry {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

/// The servers listed in `file`, none when there is no such file. `program` finds where the program
/// of a command is. When the list cannot be made out, what is wrong with it.
pub fn servers(file: Option<&Path>, program: impl Fn(&str) -> Option<PathBuf>) -> Result<Vec<McpServer>, String> {
    let Some(file) = file else { return Ok(Vec::new()) };
    let listed = read::<ServerList>(file)?.map(|list| list.servers).unwrap_or_default();
    let server = |(name, entry): (_, ServerEntry)| entry.server(name, &program).map_err(|why| wrong(file, &why));
    listed.into_iter().map(server).collect()
}

/// The agents known by name and those listed in `file`, by name. One that is listed stands in place
/// of a known one of its name. When the list cannot be made out, what is wrong with it.
pub fn agents(file: Option<&Path>) -> Result<BTreeMap<String, AgentProfile>, String> {
    let known = AGENTS.map(|(name, command, args)| AgentProfile {
        name: name.to_owned(),
        command: command.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: BTreeMap::new(),
        adapter: ADAPTERS.iter().find(|(adapter, _)| *adapter == command).map(|(_, package)| *package),
    });
    let listed = file.map_or(Ok(None), read::<AgentList>)?.map(|list| list.agents).unwrap_or_default();
    let listed = listed.into_iter().map(|(name, AgentEntry { command, args, env })| AgentProfile {
        name,
        command,
        args,
        env,
        adapter: None,
    });
    Ok(known.into_iter().chain(listed).map(|agent| (agent.name.clone(), agent)).collect())
}

/// An agent that was tried on this computer, and what came of each part of a policy that it was told of
/// in its own way. Of a part that is not in it nothing is known.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Checked {
    /// Which agent it is for, by the name it is known here.
    pub agent: String,
    /// As it says itself. Empty where it does not.
    #[serde(default)]
    pub name: String,
    pub version: String,
    /// The way it was told, which is another once this program tells it otherwise.
    pub way: String,
    /// The parts that it kept to.
    pub met: Vec<String>,
    /// Those that it was seen not to keep to, each with what was seen.
    #[serde(default)]
    pub failed: BTreeMap<String, String>,
}

impl Checked {
    /// Whether the agent that is `build` kept to `part`, or what was seen instead. None where that is
    /// not known.
    pub fn outcome(&self, build: &Build, part: Part) -> Option<Result<(), &str>> {
        if self.name != build.name || self.version != build.version {
            return None;
        }
        let failed = self.failed.get(part.name()).map(|why| Err(&**why));
        failed.or_else(|| self.met.iter().any(|met| met == part.name()).then_some(Ok(())))
    }
}

/// What `file` has of `agent` told in this `way`, nothing when there is no such file.
pub fn checked(file: Option<&Path>, agent: &str, way: Option<&str>) -> Result<Vec<Checked>, String> {
    #[derive(Deserialize)]
    struct List {
        checked: Vec<Checked>,
    }
    let mut all = file.map_or(Ok(None), read::<List>)?.map(|list| list.checked).unwrap_or_default();
    all.retain(|it| it.agent == agent && Some(&*it.way) == way);
    Ok(all)
}

fn read<T: DeserializeOwned>(file: &Path) -> Result<Option<T>, String> {
    match std::fs::read_to_string(file) {
        Ok(written) => serde_json::from_str(&written).map(Some).map_err(|error| wrong(file, &error.to_string())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(wrong(file, &error.to_string())),
    }
}

fn wrong(file: &Path, why: &str) -> String {
    format!("{}: {why}", file.display())
}

impl ServerEntry {
    /// Something that is written in it and not known here.
    pub fn unknown(&self) -> Option<&str> {
        self.other.keys().next().map(String::as_str)
    }

    /// The server called `name` that this is. `program` finds where the program of a command is.
    pub fn server(self, name: String, program: impl Fn(&str) -> Option<PathBuf>) -> Result<McpServer, String> {
        let at = match (self.command, self.url, self.kind.as_deref()) {
            (Some(command), None, None | Some("stdio")) => {
                // The agent is to be told the whole path of it.
                let program = program(&command)
                    .ok_or_else(|| format!("the server \"{name}\" runs \"{command}\", which is not installed"))?;
                ServerAt::Program { program, args: self.args, env: self.env }
            }
            (None, Some(url), None | Some("http" | "streamable-http")) => {
                ServerAt::Address { url, headers: self.headers }
            }
            _ => {
                return Err(format!(
                    "the server \"{name}\" needs either a \"command\" or the \"url\" of an HTTP server"
                ));
            }
        };
        Ok(McpServer { name, at })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `read` makes of a file with `written` in it.
    fn of<T>(test: &str, written: &str, read: impl Fn(Option<&Path>) -> T) -> T {
        let file = std::env::temp_dir().join(format!("cadenza-config-{test}-{}.json", std::process::id()));
        std::fs::write(&file, written).unwrap();
        let made = read(Some(&file));
        std::fs::remove_file(&file).unwrap();
        made
    }

    fn program(command: &str) -> Option<PathBuf> {
        (command == "sh").then(|| "/bin/sh".into())
    }

    fn pairs<const N: usize>(of: [(&str, &str); N]) -> BTreeMap<String, String> {
        of.map(|(name, value)| (name.to_owned(), value.to_owned())).into()
    }

    #[test]
    fn a_program_and_an_address_are_servers() {
        let written = r#"{"mcpServers": {
            "docs": {"type": "http", "url": "https://a.ro/mcp", "headers": {"Authorization": "Bearer x"}},
            "browser": {"command": "sh", "args": ["-c", "true"], "env": {"KEY": "y"}, "timeout": 5}
        }}"#;
        let browser = ServerAt::Program {
            program: "/bin/sh".into(),
            args: vec!["-c".to_owned(), "true".to_owned()],
            env: pairs([("KEY", "y")]),
        };
        let docs =
            ServerAt::Address { url: "https://a.ro/mcp".to_owned(), headers: pairs([("Authorization", "Bearer x")]) };
        let expected = [("browser", browser), ("docs", docs)].map(|(name, at)| McpServer { name: name.to_owned(), at });
        assert_eq!(of("both", written, |file| servers(file, program)).unwrap(), expected);
        assert_eq!(servers(Some(Path::new("/nowhere/mcp.json")), program), Ok(Vec::new()));
    }

    #[test]
    fn what_is_wrong_with_a_list_is_told() {
        for (at, (written, why)) in [
            ("{", "line 1"),
            ("{}", "mcpServers"),
            (r#"{"mcpServers": {"a": {"command": "no-such-program"}}}"#, "\"no-such-program\", which is not installed"),
            (r#"{"mcpServers": {"a": {"type": "sse", "url": "https://a.ro"}}}"#, "\"a\" needs either"),
            (r#"{"mcpServers": {"a": {}}}"#, "\"a\" needs either"),
        ]
        .into_iter()
        .enumerate()
        {
            let told = of(&format!("wrong-{at}"), written, |file| servers(file, program)).unwrap_err();
            assert!(told.contains(why) && told.contains("cadenza-config"), "{told}");
        }
        for (at, (written, why)) in [
            (r#"{"agents": {"a": {}}}"#, "missing field `command`"),
            (r#"{"agents": {"a": {"command": "a", "arg": []}}}"#, "unknown field `arg`"),
            (r#"{"agent": {}}"#, "unknown field `agent`"),
        ]
        .into_iter()
        .enumerate()
        {
            let told = of(&format!("wrong-agent-{at}"), written, agents).unwrap_err();
            assert!(told.contains(why) && told.contains("cadenza-config"), "{told}");
        }
    }

    #[test]
    fn an_agent_that_is_listed_is_known_by_name_and_stands_in_place_of_a_known_one() {
        let known = agents(Some(Path::new("/nowhere/agents.json"))).unwrap();
        let names = ["agy", "claude", "codex", "devin", "grok", "kimi", "muse", "opencode", "qwen", "vibe"];
        assert_eq!(known.keys().collect::<Vec<_>>(), names);
        assert_eq!(known["devin"].args, ["acp", "--process-model", "in-process"]);
        let adapters = known.values().filter_map(|agent| Some((&*agent.command, agent.adapter?)));
        assert_eq!(adapters.collect::<Vec<_>>(), ADAPTERS, "each is of one that is known");

        let written = r#"{"agents": {
            "mine": {"command": "./my-agent", "args": ["acp"], "env": {"KEY": "$HOME"}},
            "claude": {"command": "/opt/claude"}
        }}"#;
        let all = of("agents", written, agents).unwrap();
        assert_eq!(all.len(), names.len() + 1);
        assert_eq!((&*all["claude"].command, all["claude"].adapter), ("/opt/claude", None));
        let mine = AgentProfile {
            name: "mine".to_owned(),
            command: "./my-agent".to_owned(),
            args: vec!["acp".to_owned()],
            env: pairs([("KEY", "$HOME")]),
            adapter: None,
        };
        assert_eq!(all["mine"], mine);
    }
}
