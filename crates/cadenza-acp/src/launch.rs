//! Which agent to start, from the command line.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{io, process};

use cadenza_core::agent::{Askable, Event};
use cadenza_core::config::{AgentProfile, McpServer};
use cadenza_core::engine::{Drive, Engine};
use cadenza_core::text;
use cadenza_osc7577::TOKEN;

use crate::platform;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub agent: AgentProfile,
    pub resume: Option<Resume>,
    /// The arguments that start this agent, without the session.
    args: Vec<String>,
}

/// A session to go on with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    pub session: String,
    /// The mode it is to be in, by the agent's own name for it.
    pub mode: Option<String>,
}

/// What a session is begun with.
pub struct Setup {
    pub agent: AgentProfile,
    /// The servers it is given.
    pub servers: Vec<McpServer>,
    pub resume: Option<Resume>,
    /// What another program wants of it, if one drives it.
    pub drive: Option<Drive>,
    /// What the agent reads in place of the person's own, or writes its temporary files in, if anything.
    pub folders: Vec<PrivateFolder>,
}

/// A folder of the agent's that only this user can read, there for as long as this is.
pub struct PrivateFolder(PathBuf);

impl PrivateFolder {
    /// Where there is none yet.
    pub fn free_path() -> PathBuf {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        std::env::temp_dir().join(format!("cadenza-{}-{}", process::id(), now.as_nanos()))
    }

    /// What an agent reads in place of the person's own: nobody writes to it. At `path`, with `files`
    /// in it by their names.
    pub fn new(path: PathBuf, files: &[(&str, String)]) -> io::Result<Self> {
        platform::make_closed_folder(&path, files)?;
        Ok(Self(path))
    }

    /// An empty one for the temporary files of an agent, in the folder `theirs` for such files. Its path
    /// is short, as that of a socket made there cannot be long: the folder that macOS gives each person
    /// has a long one, so this is made in `/tmp` in place of that one.
    pub fn temporary(theirs: &Path) -> io::Result<Self> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self::temporary_from(theirs, now.subsec_nanos())
    }

    fn temporary_from(theirs: &Path, start: u32) -> io::Result<Self> {
        const TRIES: u32 = 8;
        let is_of_macos = theirs.ends_with("T")
            && ["/var/folders", "/private/var/folders"].iter().any(|folders| theirs.starts_with(folders));
        let within = if is_of_macos { Path::new("/tmp") } else { theirs };
        let pid = process::id();
        let make = |offset: u32| {
            let path = within.join(format!("cdz-{pid:x}-{:x}", start.wrapping_add(offset)));
            platform::make_private_folder(&path).map(|()| Self(path))
        };
        for offset in 0..TRIES - 1 {
            match make(offset) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                result => return result,
            }
        }
        make(TRIES - 1)
    }
}

impl Drop for PrivateFolder {
    fn drop(&mut self) {
        platform::remove_private_folder(&self.0).ok();
    }
}

/// The process of an agent, and what it needs for as long as it runs.
pub struct Process {
    thread: JoinHandle<()>,
    _folders: Vec<PrivateFolder>,
}

impl Process {
    /// Waits for its end, which comes once the engine is gone.
    pub fn wait(self) {
        self.thread.join().ok();
    }
}

impl Setup {
    /// Adds what Antigravity is started with whatever is wanted of it, unless the person has set it:
    /// it is not to update itself while it runs, and it has a temporary folder of its own, which goes
    /// with it. Any other agent is left as it is.
    pub fn contain(&mut self) -> io::Result<()> {
        const NO_UPDATE: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
        // The temporary folder that the system sets for every program is not taken for one of theirs.
        const TEMPORARY: &str = "TMPDIR";
        if !self.agent.is("agy") {
            return Ok(());
        }
        if std::env::var_os(NO_UPDATE).is_none() {
            self.agent.env.entry(NO_UPDATE.to_owned()).or_insert_with(|| "true".to_owned());
        }
        if !self.agent.env.contains_key(TEMPORARY) {
            let folder = PrivateFolder::temporary(&std::env::temp_dir())?;
            self.agent.env.insert(TEMPORARY.to_owned(), folder.0.to_string_lossy().into_owned());
            self.folders.push(folder);
        }
        Ok(())
    }

    /// Starts the agent in `cwd`, which tells what it says by `tell`.
    pub fn begin(self, cwd: PathBuf, tell: impl Fn(Event) + Send + Sync + 'static) -> (Engine, Process) {
        let mut agent = self.agent;
        if std::env::var_os(TOKEN).is_some() {
            // It inherits what is around, from which nothing can be left out.
            agent.env.insert(TOKEN.to_owned(), String::new());
        }
        let name = agent.name.clone();
        let askable = self.drive.as_ref().map_or(Askable::ALL, Drive::askable);
        let (agent, thread) = cadenza_acp_v1::start(agent, cwd, askable, tell);
        let (session, mode) = self.resume.map(|Resume { session, mode }| (session, mode)).unzip();
        let mut engine = Engine::new(name, self.servers, session.map(|session| (&*session).into()), agent);
        if let Some(mode) = mode.flatten() {
            engine = engine.back_in(mode);
        }
        if let Some(drive) = self.drive {
            engine = engine.driven(drive);
        }
        (engine, Process { thread, _folders: self.folders })
    }
}

type Agents = BTreeMap<String, AgentProfile>;

const RESUME: &str = "--resume";
const MODE: &str = "--mode";

impl Launch {
    /// The one that the arguments name, or without any every one of `agents` that is installed, for
    /// the person to choose from. On anything else, how it is used or what is missing.
    pub fn all(
        args: impl IntoIterator<Item = OsString>,
        agents: &Agents,
        is_installed: impl Fn(&str) -> bool,
    ) -> Result<Vec<Self>, String> {
        let mut args = args.into_iter().peekable();
        if args.peek().is_some() {
            let launch = Self::from_args(args, agents)?;
            let is_known = agents.get(&launch.agent.name) == Some(&launch.agent);
            return match is_known && !is_installed(&launch.agent.command) {
                true => Err(missing(&launch.agent)),
                false => Ok(vec![launch]),
            };
        }
        let installed = agents.values().filter(|agent| is_installed(&agent.command));
        let installed: Vec<Self> = installed.map(|agent| Self::of(agent, None, vec![agent.name.clone()])).collect();
        match installed.is_empty() {
            true => Err(format!("none of the agents known by name is installed\n\n{}", usage(agents))),
            false => Ok(installed),
        }
    }

    /// `<agent>`, or `-- <command> [args…]`, with `--resume <session>` before the `--`, and with it
    /// `--mode <mode>`.
    fn from_args(args: impl IntoIterator<Item = OsString>, agents: &Agents) -> Result<Self, String> {
        let args = args.into_iter().map(|arg| arg.into_string().map_err(|_| usage(agents)));
        let mut args = args.collect::<Result<Vec<String>, String>>()?;
        let own = args.split_off(args.iter().position(|arg| arg == "--").unwrap_or(args.len()));
        let mut option = |name: &str| match args.iter().position(|arg| arg == name) {
            Some(at) if at + 1 < args.len() => Ok(args.drain(at..at + 2).nth(1)),
            Some(_) => Err(usage(agents)),
            None => Ok(None),
        };
        let resume = match (option(RESUME)?, option(MODE)?) {
            (Some(session), mode) => Some(Resume { session, mode }),
            (None, Some(_)) => return Err(usage(agents)),
            (None, None) => None,
        };
        args.extend(own);
        let agent = match args.as_slice() {
            [first, command, rest @ ..] if first == "--" => by_command(command.clone(), rest.to_vec(), BTreeMap::new()),
            [name] => agents.get(name).cloned().ok_or_else(|| usage(agents))?,
            _ => return Err(usage(agents)),
        };
        Ok(Self::of(&agent, resume, args))
    }

    fn of(agent: &AgentProfile, resume: Option<Resume>, args: Vec<String>) -> Self {
        Self { agent: AgentProfile { name: text::line(&agent.name), ..agent.clone() }, resume, args }
    }

    /// The command that starts the agent.
    pub fn command_line(&self) -> String {
        text::line(&[std::slice::from_ref(&self.agent.command), &self.agent.args].concat().join(" "))
    }

    /// What this program is started with to go on as `resume` says.
    pub fn arguments(&self, resume: &Resume) -> Vec<String> {
        let (name, command) = self.args.split_at(usize::from(self.args.first().is_some_and(|first| first != "--")));
        let mode = resume.mode.iter().flat_map(|mode| [MODE, mode]);
        let words = name.iter().map(String::as_str).chain([RESUME, &resume.session]).chain(mode);
        words.chain(command.iter().map(String::as_str)).map(str::to_owned).collect()
    }

    /// The command for that, as it is typed in a shell.
    pub fn resuming(&self, resume: &Resume) -> String {
        let quoted = |word: &str| {
            let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c);
            match !word.is_empty() && word.chars().all(is_plain) {
                true => word.to_owned(),
                false => format!("'{}'", word.replace('\'', r"'\''")),
            }
        };
        let words = self.arguments(resume);
        std::iter::once("cadenza-acp").chain(words.iter().map(String::as_str)).map(quoted).collect::<Vec<_>>().join(" ")
    }
}

/// The agent that `command` starts, called by its file.
pub fn by_command(command: String, args: Vec<String>, env: BTreeMap<String, String>) -> AgentProfile {
    let name = Path::new(&command).file_stem().map(|name| name.to_string_lossy().into_owned());
    AgentProfile { name: text::line(&name.unwrap_or_else(|| command.clone())), command, args, env, adapter: None }
}

pub fn missing(agent: &AgentProfile) -> String {
    let AgentProfile { name, command, adapter, .. } = agent;
    match adapter {
        None => format!("{name} is started by \"{command}\", which is not installed"),
        Some(package) => format!(
            "{name} is reached through \"{command}\", which is not installed\n\n\
             It is an adapter for ACP. To install it, with Node.js:\n  npm install -g {package}"
        ),
    }
}

pub fn usage(agents: &Agents) -> String {
    let names = agents.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
    format!(
        "usage: cadenza-acp\n       cadenza-acp <agent> [--resume <session> [--mode <mode>]]\n       cadenza-acp [--resume <session> [--mode <mode>]] -- <command> [args…]\n       cadenza-acp --help | -h\n       cadenza-acp --version | -V\n\
         \n       driven by another program:\n       cadenza-acp --headless\n       cadenza-acp --host <socket>\n       cadenza-acp --headless --host <socket>\n\n\
         agents: {names}"
    )
}

#[cfg(test)]
mod tests {
    use cadenza_core::config;

    use super::*;

    fn agents() -> Agents {
        config::agents(None).unwrap()
    }

    fn launch(args: &[&str]) -> Result<Launch, String> {
        Launch::from_args(args.iter().map(OsString::from), &agents())
    }

    #[test]
    fn what_is_temporary_is_where_the_person_wants_it_and_goes_even_if_a_command_closed_it() {
        let theirs = PrivateFolder::temporary(Path::new("/var/folders/ab/cd/T/")).unwrap();
        assert_eq!(theirs.0.parent(), Some(Path::new("/tmp")));
        assert_eq!(
            PrivateFolder::temporary(Path::new("/private/var/folders/ab/cd/T")).unwrap().0.parent(),
            Some(Path::new("/tmp"))
        );
        let folder = PrivateFolder::temporary(&theirs.0).unwrap();
        let path = folder.0.clone();
        assert_eq!(path.parent(), Some(&*theirs.0));
        // As a command may leave it: a file in a folder that nobody can write to, and a link to elsewhere.
        std::fs::write(theirs.0.join("kept"), "").unwrap();
        std::fs::create_dir_all(path.join("a/b")).unwrap();
        std::fs::write(path.join("a/b/file"), "").unwrap();
        std::os::unix::fs::symlink(&theirs.0, path.join("a/link")).unwrap();
        for closed in ["a/b", "a"] {
            let mut permissions = std::fs::metadata(path.join(closed)).unwrap().permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(path.join(closed), permissions).unwrap();
        }
        drop(folder);
        assert!(!path.exists() && theirs.0.join("kept").exists());
    }

    #[test]
    fn a_temporary_folder_tries_another_name_when_one_already_exists() {
        let within = PrivateFolder::temporary(&std::env::temp_dir()).unwrap();
        let pid = process::id();
        let seed = 0x100_u32;
        let name = |offset: u32| within.0.join(format!("cdz-{pid:x}-{:x}", seed.wrapping_add(offset)));
        for offset in 0..2 {
            std::fs::create_dir(name(offset)).unwrap();
        }
        let folder = PrivateFolder::temporary_from(&within.0, seed).unwrap();
        assert_eq!(folder.0, name(2));
        for offset in 3..8 {
            std::fs::create_dir(name(offset)).unwrap();
        }
        let error = PrivateFolder::temporary_from(&within.0, seed).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        let missing = PrivateFolder::temporary_from(&within.0.join("missing"), seed).err().unwrap();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn antigravity_is_contained_by_name_or_by_the_file_name_of_its_command() {
        let contain = |name: &str, command: &str| {
            let agent = AgentProfile {
                name: name.to_owned(),
                command: command.to_owned(),
                args: Vec::new(),
                env: BTreeMap::new(),
                adapter: None,
            };
            let mut setup = Setup { agent, servers: Vec::new(), resume: None, drive: None, folders: Vec::new() };
            setup.contain().unwrap();
            setup
        };
        for (name, command) in [("agy", "other"), ("work", "agy"), ("work", "/opt/x/agy")] {
            let setup = contain(name, command);
            assert_eq!(setup.folders.len(), 1, "{name} {command}");
            assert!(setup.agent.env.contains_key("TMPDIR"), "{name} {command}");
            if std::env::var_os("AGY_CLI_DISABLE_AUTO_UPDATE").is_none() {
                assert_eq!(
                    setup.agent.env.get("AGY_CLI_DISABLE_AUTO_UPDATE").map(String::as_str),
                    Some("true"),
                    "{name} {command}"
                );
            }
        }
        for (name, command) in [("work", "/opt/agy/other"), ("work", "agy-beta"), ("claude", "claude-agent-acp")] {
            let setup = contain(name, command);
            assert!(setup.folders.is_empty() && setup.agent.env.is_empty(), "{name} {command}");
        }
    }

    #[test]
    fn an_agent_is_started_by_name_or_by_command() {
        let devin = launch(&["devin"]).unwrap();
        assert_eq!(devin.agent.args, ["acp", "--process-model", "in-process"]);
        let own = launch(&["--", "/opt/my-agent", "acp", "--flag"]).unwrap();
        assert_eq!((own.agent.name.as_str(), own.agent.args.len()), ("my-agent", 2));
        for wrong in
            [&[][..], &["--"], &["unknown"], &["devin", "extra"], &["devin", "--resume"], &["--resume", "--", "a"]]
        {
            assert!(launch(wrong).unwrap_err().starts_with("usage:"), "{wrong:?}");
        }
    }

    #[test]
    fn those_installed_are_there_to_choose_from() {
        let all = Launch::all([], &agents(), |command| command == "vibe-acp");
        assert_eq!(all.unwrap(), [launch(&["vibe"]).unwrap()]);
        assert!(Launch::all([], &agents(), |_| false).unwrap_err().starts_with("none of the agents"));
        assert_eq!(launch(&["devin"]).unwrap().command_line(), "devin acp --process-model in-process");
    }

    #[test]
    fn a_session_is_gone_on_with_by_the_command_it_gives() {
        let of =
            |session: &str, mode: Option<&str>| Resume { session: session.to_owned(), mode: mode.map(str::to_owned) };
        let devin = launch(&["devin", "--resume", "calm-otter"]).unwrap();
        assert_eq!((devin.agent.name.as_str(), &devin.resume), ("devin", &Some(of("calm-otter", None))));
        assert_eq!(devin.resuming(&of("a", None)), "cadenza-acp devin --resume a");
        let own = ["--mode", "all in", "--resume", "it's; rm", "--", "my-agent", "--resume", "its own", "--mode", "x"];
        let own = launch(&own).unwrap();
        let resume = of("it's; rm", Some("all in"));
        assert_eq!(own.resume.as_ref(), Some(&resume));
        assert_eq!(own.agent.args, ["--resume", "its own", "--mode", "x"]);
        let expected = r"cadenza-acp --resume 'it'\''s; rm' --mode 'all in' -- my-agent --resume 'its own' --mode x";
        assert_eq!(own.resuming(&resume), expected);
        for wrong in [&["devin", "--mode", "plan"][..], &["devin", "--resume", "a", "--mode"]] {
            assert!(
                launch(wrong).unwrap_err().starts_with("usage:"),
                "a mode is that of a session of before: {wrong:?}"
            );
        }
    }
}
