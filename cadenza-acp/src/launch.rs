//! Which agent to start, from the command line.

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use agent_client_protocol::AcpAgentConfig;

use crate::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub name: String,
    pub config: AcpAgentConfig,
    /// The session to go on with.
    pub resume: Option<String>,
    /// The arguments that start this agent, without the session.
    pub agent: Vec<String>,
}

/// The agents known by name, and the command that makes each speak ACP over its standard streams.
const AGENTS: [(&str, &[&str]); 5] = [
    ("devin", &["devin", "acp", "--process-model", "in-process"]),
    ("grok", &["grok", "--no-auto-update", "agent", "stdio"]),
    ("muse", &["muse", "acp"]),
    ("opencode", &["opencode", "acp"]),
    ("vibe", &["vibe-acp"]),
];

const RESUME: &str = "--resume";

impl Launch {
    /// The one that the arguments name, or without any every known agent that is installed, for the
    /// person to choose from. On anything else, how it is used.
    pub fn all(args: impl IntoIterator<Item = OsString>, path: &OsStr) -> Result<Vec<Self>, String> {
        let mut args = args.into_iter().peekable();
        if args.peek().is_some() {
            return Self::from_args(args).map(|launch| vec![launch]);
        }
        let installed = AGENTS.iter().filter(|(_, command)| program(command[0], path).is_some());
        let installed: Vec<Self> = installed.filter_map(|(name, _)| Self::from_args([(*name).into()]).ok()).collect();
        match installed.is_empty() {
            true => Err(format!("none of the agents known by name is installed\n\n{}", usage())),
            false => Ok(installed),
        }
    }

    /// `<agent>`, or `-- <command> [args…]`, with `--resume <session>` before the `--`.
    fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let args = args.into_iter().map(|arg| arg.into_string().map_err(|_| usage()));
        let mut agent = args.collect::<Result<Vec<String>, String>>()?;
        let end = agent.iter().position(|arg| arg == "--").unwrap_or(agent.len());
        let resume = match agent[..end].iter().position(|arg| arg == RESUME) {
            Some(at) if at + 1 < end => agent.drain(at..at + 2).nth(1),
            Some(_) => return Err(usage()),
            None => None,
        };
        let (name, command, args) = match agent.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["--", command, args @ ..] => {
                let name = Path::new(command).file_stem().map(|name| name.to_string_lossy().into_owned());
                (name.unwrap_or_else(|| (*command).to_owned()), *command, args.to_vec())
            }
            [name] => match AGENTS.iter().find(|(known, _)| known == name) {
                Some((_, [command, args @ ..])) => ((*name).to_owned(), *command, args.to_vec()),
                _ => return Err(usage()),
            },
            _ => return Err(usage()),
        };
        let config = AcpAgentConfig::new(command).args(args);
        Ok(Self { name: text::line(&name), config, resume, agent })
    }

    /// The command that starts the agent.
    pub fn command_line(&self) -> String {
        let command = [self.config.command().to_string_lossy().into_owned()];
        text::line(&[&command, self.config.arguments()].concat().join(" "))
    }

    /// The command that goes on with `session`.
    pub fn resuming(agent: &[String], session: &str) -> String {
        let quoted = |word: &str| {
            let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c);
            match !word.is_empty() && word.chars().all(is_plain) {
                true => word.to_owned(),
                false => format!("'{}'", word.replace('\'', r"'\''")),
            }
        };
        let (name, command) = agent.split_at(usize::from(agent.first().is_some_and(|first| first != "--")));
        let words = ["cadenza-acp"].into_iter().chain(name.iter().map(String::as_str)).chain([RESUME, session]);
        words.chain(command.iter().map(String::as_str)).map(quoted).collect::<Vec<_>>().join(" ")
    }
}

/// Where the program `command` is, in the folders of `path` unless it says so itself.
pub fn program(command: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path).map(|folder| folder.join(command)).find(|program| {
        let found = program.metadata();
        found.is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
    })
}

fn usage() -> String {
    let names = AGENTS.map(|(name, _)| name).join(", ");
    format!(
        "usage: cadenza-acp\n       cadenza-acp <agent> [--resume <session>]\n       cadenza-acp [--resume <session>] -- <command> [args…]\n\n\
         agents: {names}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(args: &[&str]) -> Result<Launch, String> {
        Launch::from_args(args.iter().map(OsString::from))
    }

    #[test]
    fn an_agent_is_started_by_name_or_by_command() {
        let devin = launch(&["devin"]).unwrap();
        assert_eq!(devin.config.arguments(), ["acp", "--process-model", "in-process"]);
        let own = launch(&["--", "/opt/my-agent", "acp", "--flag"]).unwrap();
        assert_eq!((own.name.as_str(), own.config.arguments().len()), ("my-agent", 2));
        for wrong in
            [&[][..], &["--"], &["unknown"], &["devin", "extra"], &["devin", "--resume"], &["--resume", "--", "a"]]
        {
            assert!(launch(wrong).unwrap_err().starts_with("usage:"), "{wrong:?}");
        }
    }

    #[test]
    fn those_installed_are_there_to_choose_from() {
        let folder = std::env::temp_dir().join(format!("cadenza-launch-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("grok")).unwrap();
        std::fs::write(folder.join("devin"), "").unwrap();
        std::os::unix::fs::symlink("/bin/sh", folder.join("vibe-acp")).unwrap();
        let path = std::env::join_paths([Path::new("/nowhere"), &folder]).unwrap();
        let all = Launch::all([], &path);
        std::fs::remove_dir_all(&folder).unwrap();
        // A folder is no program, and neither is a file that cannot be run.
        assert_eq!(all.unwrap(), [launch(&["vibe"]).unwrap()]);
        assert!(Launch::all([], OsStr::new("/nowhere")).unwrap_err().starts_with("none of the agents"));
        assert_eq!(launch(&["devin"]).unwrap().command_line(), "devin acp --process-model in-process");
    }

    #[test]
    fn a_session_is_gone_on_with_by_the_command_it_gives() {
        let devin = launch(&["devin", "--resume", "calm-otter"]).unwrap();
        assert_eq!((devin.name.as_str(), devin.resume.as_deref()), ("devin", Some("calm-otter")));
        assert_eq!(Launch::resuming(&devin.agent, "a"), "cadenza-acp devin --resume a");
        let own = launch(&["--resume", "it's; rm", "--", "my-agent", "--resume", "its own"]).unwrap();
        assert_eq!(
            (own.resume.as_deref(), own.config.arguments()),
            (Some("it's; rm"), &["--resume".to_owned(), "its own".to_owned()][..])
        );
        let expected = r"cadenza-acp --resume 'it'\''s; rm' -- my-agent --resume 'its own'";
        assert_eq!(Launch::resuming(&own.agent, "it's; rm"), expected);
    }
}
