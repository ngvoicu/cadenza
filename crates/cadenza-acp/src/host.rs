//! The program that drives a session from outside: the way to it, and what it starts.

use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use cadenza_core::agent::{self, Can};
use cadenza_core::config::{self, AgentProfile};
use cadenza_core::engine::{ByProtocol, Drive, MadeWith, Wants};
use cadenza_core::policy::{Part, Policy, To};
use cadenza_core::profile::{self, Native};
use cadenza_host::{Host, Start, Starting};

use crate::attached::{self, Attached};
use crate::files::File;
use crate::launch::{self, PrivateFolder, Resume, Setup};
use crate::{NO_TERMINAL, platform};

/// More than this in line to be read, and whoever is to read it is taken to be gone: what waits
/// would fill the memory, and the terminal is not to wait for it.
const MOST_WAITING: usize = 64 << 20;

/// Something that comes from the host.
pub enum Heard {
    Line(String),
    Gone,
}

/// The way to the host, and what it writes and reads.
pub struct Channel {
    input: Box<dyn BufRead + Send>,
    output: Box<dyn Write + Send>,
    /// Whether there is a terminal besides.
    has_terminal: bool,
}

/// A session that the host starts, before anything of it is begun.
pub struct Hosted {
    setup: Setup,
    /// The call that starts it.
    starting: Starting,
    channel: Channel,
}

impl Channel {
    /// The one that the arguments ask for, if they do.
    pub fn from_args(args: &[OsString], is_in_terminal: bool) -> Result<Option<Self>, String> {
        let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        match args[..] {
            [way] if way == "--headless" => Ok(Some(Self::new(io::stdin(), io::stdout(), false))),
            [way, _] if way == "--host" && !is_in_terminal => Err(NO_TERMINAL.to_owned()),
            [way, socket] if way == "--host" => {
                let (input, output) = platform::connect(Path::new(socket)).map_err(|error| {
                    format!("cadenza-acp: there is no program to reach at {}: {error}", Path::new(socket).display())
                })?;
                Ok(Some(Self::new(input, output, true)))
            }
            _ => Ok(None),
        }
    }

    fn new(input: impl io::Read + Send + 'static, output: impl Write + Send + 'static, has_terminal: bool) -> Self {
        Self { input: Box::new(BufReader::new(input)), output: Box::new(output), has_terminal }
    }

    pub fn has_terminal(&self) -> bool {
        self.has_terminal
    }

    /// Waits for the host to say which session to start. Until then nothing is begun. When it
    /// cannot be, the host is told why, and so is the person.
    pub fn start(mut self) -> Result<Hosted, String> {
        let mut line = String::new();
        self.input.read_line(&mut line).map_err(|error| format!("cadenza-acp: {error}"))?;
        if line.is_empty() {
            return Err("cadenza-acp: the program that started this said nothing".to_owned());
        }
        let refused = |output: &mut dyn Write, answer: &str| writeln!(output, "{answer}").and_then(|()| output.flush());
        let (starting, start) = match cadenza_host::start(&line) {
            Ok(started) => started,
            Err(answer) => {
                refused(&mut self.output, &answer).ok();
                return Err(format!("cadenza-acp: what the program that started this said is no start: {answer}"));
            }
        };
        match prepare(start, self.has_terminal) {
            Ok(setup) => Ok(Hosted { setup, starting, channel: self }),
            Err(why) => {
                refused(&mut self.output, &starting.refused(&why)).ok();
                Err(why)
            }
        }
    }

    /// Reads and writes from now on, and tells what is heard. Gives where to write.
    fn follow(self, tell: impl Fn(Heard) -> bool + Send + Sync + 'static) -> Queue {
        let Self { mut input, output, .. } = self;
        let tell: Arc<dyn Fn(Heard) -> bool + Send + Sync> = Arc::new(tell);
        let hears = Arc::clone(&tell);
        std::thread::spawn(move || {
            loop {
                let mut line = String::new();
                let is_read = input.read_line(&mut line).is_ok_and(|read| read > 0);
                if !hears(if is_read { Heard::Line(line) } else { Heard::Gone }) || !is_read {
                    return;
                }
            }
        });
        Queue::new(output, MOST_WAITING, move || {
            tell(Heard::Gone);
        })
    }
}

/// Finds all there is to be for the session, and goes to its folder.
fn prepare(start: Start, has_terminal: bool) -> Result<Setup, String> {
    let Start { agent, cwd, session, servers, mut policy, .. } = start;
    if !cwd.is_absolute() {
        return Err("cwd: it has to be the whole path of the folder".to_owned());
    }
    std::env::set_current_dir(&cwd).map_err(|error| format!("cwd: {}: {error}", cwd.display()))?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let program = |command: &str| platform::program(command, &path, &cwd);
    let config = platform::config_folder();
    let file = |name: &str| config.as_ref().map(|folder| folder.join(name));

    let agent = match (agent.name, agent.command) {
        (Some(name), None) if agent.args.is_empty() && agent.env.is_empty() => {
            let mut agents = config::agents(file("agents.json").as_deref())?;
            let all = agents.keys().cloned().collect::<Vec<_>>().join(", ");
            let agent = agents.remove(&name).ok_or_else(|| format!("agent: there is no \"{name}\", but {all}"))?;
            if program(&agent.command).is_none() {
                return Err(launch::missing(&agent));
            }
            agent
        }
        (None, Some(command)) => launch::by_command(command, agent.args, agent.env),
        _ => return Err("agent: it has either a \"name\" alone or a \"command\"".to_owned()),
    };

    let given: Vec<String> = servers.keys().cloned().collect();
    // Unless it is said that they are left out, the person's own are there as always.
    let mut all = match policy.inherit.is_none_or(|inherit| inherit.servers) {
        true => config::servers(file("mcp.json").as_deref(), program)?,
        false => Vec::new(),
    };
    all.retain(|server| !given.contains(&server.name));
    for (name, entry) in servers {
        if let Some(unknown) = entry.unknown() {
            return Err(format!("servers: unknown field `{unknown}` in \"{name}\""));
        }
        all.push(entry.server(name, program)?);
    }
    policy.check(&all.iter().map(|server| &*server.name).collect::<Vec<_>>(), has_terminal)?;

    let way = profile::way(&agent.name);
    let checked = config::checked(file("checked.json").as_deref(), &agent.name, way.as_deref())?;
    let (started, native, by_protocol, folders) = tell(&agent, &mut policy)?;
    let (resume, made_with) = session
        .map(|session| {
            let made_with = MadeWith { fingerprint: session.fingerprint, need: session.need };
            (Resume { session: session.id, mode: None }, made_with)
        })
        .unzip();
    let otherwise = if has_terminal { To::Terminal } else { To::Host };
    let name = agent.name;
    let wants = Wants { agent: name, policy, native, by_protocol, checked, servers: given, otherwise, made_with };
    Ok(Setup { agent: started, servers: all, resume, drive: Some(Drive::new(wants)), folders })
}

/// How `agent` is started so that it is told of `policy`, and the same where it takes the system prompt
/// by the protocol. With them the folders it reads.
fn tell(
    agent: &AgentProfile,
    policy: &mut Policy,
) -> Result<(AgentProfile, Native, Option<ByProtocol>, Vec<PrivateFolder>), String> {
    let mut folders = Vec::new();
    let mut make = |path: PathBuf, native: &Native| {
        if !native.parts.is_empty() {
            let folder = PrivateFolder::new(path, &native.files);
            folders.push(folder.map_err(|error| format!("cadenza-acp: {error}"))?);
        }
        Ok::<_, String>(())
    };
    let path = PrivateFolder::free_path();
    let again = path.with_extension("again");
    let env = |name: &str| std::env::var(name).ok();
    let native = profile::native(&agent.name, policy, &path);
    native.hold_mode(policy)?;
    make(path, &native)?;
    let started = native.start(agent, env);

    let mut by_protocol = None;
    if native.remark(Part::SystemPrompt).is_some() {
        let policy = Policy { system_prompt: None, ..policy.clone() };
        let native = profile::native(&agent.name, &policy, &again);
        let agent = Some(native.start(agent, env)).filter(|agent| *agent != started);
        if agent.is_some() {
            make(again, &native)?;
        }
        by_protocol = Some(ByProtocol { native, agent });
    }
    Ok((started, native, by_protocol, folders))
}

impl Hosted {
    /// Hears and tells the host from now on, by `tell`, which gives false once nobody listens.
    pub fn begin(self, tell: impl Fn(Heard) -> bool + Send + Sync + 'static) -> (Setup, Host) {
        let queue = self.channel.follow(tell);
        let folder = std::env::current_dir().unwrap_or_default();
        let open = move |path: PathBuf, is_whole| {
            let file = File::new(folder.join(path), &folder);
            if is_whole { attached::whole(&file.path, &file.shown) } else { Attached::file(file).read(Can::default()) }
        };
        let host = Host::new(self.starting, open, move |line| queue.send(line));
        (self.setup, host)
    }

    /// Runs the session without a terminal until it is over. Gives why it failed, if it did.
    pub fn run(self) -> io::Result<Option<String>> {
        enum Event {
            Agent(Box<agent::Event>),
            Host(Heard),
            End,
        }
        let (sender, events) = mpsc::channel();
        let ends = sender.clone();
        platform::watch_for_end(move |_| ends.send(Event::End).is_ok())?;
        let hears = sender.clone();
        let (setup, mut host) = self.begin(move |heard| hears.send(Event::Host(heard)).is_ok());
        let cwd = std::env::current_dir()?;
        let (mut engine, process) = setup.begin(cwd, move |event| drop(sender.send(Event::Agent(Box::new(event)))));

        while let Ok(event) = events.recv() {
            match event {
                Event::Agent(event) => drop(engine.hear(*event)),
                Event::Host(Heard::Line(line)) => host.hear(&mut engine, &line),
                Event::Host(Heard::Gone) | Event::End => break,
            }
            host.tell(&mut engine);
            if host.is_over() || engine.session().is_lost() {
                break;
            }
        }
        let failure = host.failure().or(engine.failure()).map(str::to_owned);
        // With the engine goes the way to the agent, which ends its process.
        drop(engine);
        process.wait();
        host.end(failure.as_deref());
        Ok(failure)
    }
}

/// The lines that wait to be written. When it is dropped they are, unless nobody reads them.
struct Queue {
    lines: Option<Sender<String>>,
    /// How many bytes they are.
    waiting: Arc<AtomicUsize>,
    most: usize,
    is_gone: Arc<AtomicBool>,
    is_done: Receiver<()>,
    gone: Arc<dyn Fn() + Send + Sync>,
}

impl Queue {
    /// Writes to `output`. Calls `gone` once nobody reads there, or more than `most` bytes wait.
    fn new(mut output: impl Write + Send + 'static, most: usize, gone: impl Fn() + Send + Sync + 'static) -> Self {
        let (lines, to_write) = mpsc::channel::<String>();
        let (done, is_done) = mpsc::channel();
        let (waiting, is_gone) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let gone: Arc<dyn Fn() + Send + Sync> = Arc::new(gone);
        let (left, lost, tell) = (Arc::clone(&waiting), Arc::clone(&is_gone), Arc::clone(&gone));
        std::thread::spawn(move || {
            for line in to_write {
                if output.write_all(line.as_bytes()).and_then(|()| output.flush()).is_err() {
                    lost.store(true, Ordering::Relaxed);
                    tell();
                    return;
                }
                left.fetch_sub(line.len(), Ordering::Relaxed);
            }
            done.send(()).ok();
        });
        Self { lines: Some(lines), waiting, most, is_gone, is_done, gone }
    }

    fn send(&self, line: String) {
        let line = line + "\n";
        if self.is_gone.load(Ordering::Relaxed) {
            return;
        }
        if self.waiting.fetch_add(line.len(), Ordering::Relaxed) > self.most {
            self.is_gone.store(true, Ordering::Relaxed);
            (self.gone)();
        } else if let Some(lines) = &self.lines {
            lines.send(line).ok();
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        /// How long the last of it is waited for.
        const PATIENCE: Duration = Duration::from_secs(1);
        self.lines = None;
        if !self.is_gone.load(Ordering::Relaxed) {
            self.is_done.recv_timeout(PATIENCE).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Takes in what it is given once it is let.
    struct Slow(Arc<Mutex<Vec<u8>>>, Receiver<()>);

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.1.recv().map_err(io::Error::other)?;
            self.0.lock().map_err(|_| io::ErrorKind::Other)?.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn all_is_written_before_the_end() {
        let (written, (go_on, may_go_on)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel());
        let queue = Queue::new(Slow(Arc::clone(&written), may_go_on), 10, || panic!("it is read"));
        for line in ["a", "b"] {
            queue.send(line.to_owned());
            go_on.send(()).unwrap();
        }
        drop(queue);
        assert_eq!(*written.lock().unwrap(), b"a\nb\n");
    }

    #[test]
    fn one_that_does_not_read_is_gone_once_and_not_waited_for() {
        let (gone, is_gone) = mpsc::channel();
        let (_go_on, may_go_on) = mpsc::channel();
        let queue = Queue::new(Slow(Arc::default(), may_go_on), 10, move || gone.send(()).unwrap());
        for _ in 0..9 {
            queue.send("four".to_owned());
        }
        let started = std::time::Instant::now();
        drop(queue);
        assert!(started.elapsed() < Duration::from_millis(500));
        assert_eq!(is_gone.try_iter().count(), 1);
    }

    #[test]
    fn it_is_started_only_as_it_is_asked_for() {
        let channel = |args: &[&str]| {
            Channel::from_args(&args.iter().map(OsString::from).collect::<Vec<_>>(), true)
                .map(|channel| channel.map(|it| it.has_terminal))
        };
        assert_eq!(channel(&["--headless"]), Ok(Some(false)));
        for other in [&[][..], &["claude"], &["--headless", "claude"], &["--host"]] {
            assert_eq!(channel(other), Ok(None), "{other:?}");
        }
        assert!(channel(&["--host", "/no/such"]).is_err_and(|why| why.contains("no program to reach at /no/such")));
    }
}
