//! The program that drives a session from outside: the way to it, and what it starts.

use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use cadenza_core::agent::{self, Can};
use cadenza_core::config::{self, AgentProfile};
use cadenza_core::engine::{ByProtocol, Drive, Engine, HostLeft, MadeWith, Wants};
use cadenza_core::policy::{OnDisconnect, Part, Policy, To};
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
    /// There is a way to one again.
    Back(Channel),
}

/// Takes in what is heard, and gives false once nobody listens.
type Tell = Arc<dyn Fn(Heard) -> bool + Send + Sync>;

/// The way to the host, and what it writes and reads.
pub struct Channel {
    input: Box<dyn BufRead + Send>,
    output: Box<dyn Write + Send>,
    close: Box<dyn Fn() + Send + Sync>,
    /// Where the host can be found again, if it can, or why it cannot.
    socket: Option<Result<PathBuf, String>>,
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
            [way] if way == "--headless" => Ok(Some(Self {
                input: Box::new(BufReader::new(io::stdin())),
                output: Box::new(io::stdout()),
                close: Box::new(|| {}),
                socket: None,
                has_terminal: false,
            })),
            [way, _] if way == "--host" && !is_in_terminal => Err(NO_TERMINAL.to_owned()),
            [way, socket] if way == "--host" => Self::by_socket(Path::new(socket), true).map(Some),
            [first, way, socket] if first == "--headless" && way == "--host" => {
                Self::by_socket(Path::new(socket), false).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn by_socket(path: &Path, has_terminal: bool) -> Result<Self, String> {
        let (input, output, close) = platform::connect(path)
            .map_err(|error| format!("cadenza-acp: there is no program to reach at {}: {error}", path.display()))?;
        let (input, output) = (Box::new(BufReader::new(input)), Box::new(output));
        // The session enters its own folder, so a relative path has to be made whole before then.
        let socket = match std::path::absolute(path) {
            Ok(whole) => match platform::check_socket_path(&whole) {
                Ok(()) => Ok(whole),
                Err(error) => Err(format!("on_disconnect: {} cannot be reached again: {error}", whole.display())),
            },
            Err(error) => Err(format!("on_disconnect: the whole path of {} cannot be found: {error}", path.display())),
        };
        Ok(Self { input, output, close, socket: Some(socket), has_terminal })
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
        match prepare(start, &self) {
            Ok(setup) => Ok(Hosted { setup, starting, channel: self }),
            Err(why) => {
                refused(&mut self.output, &starting.refused(&why)).ok();
                Err(why)
            }
        }
    }

    /// Reads and writes from now on, and tells what is heard. Gives where to write.
    fn follow(self, tell: Tell) -> Queue {
        let Self { mut input, output, close, .. } = self;
        let hears = Arc::clone(&tell);
        // It is gone once, whether that is seen by reading or by writing.
        let is_gone = AtomicBool::new(false);
        let gone: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if !is_gone.swap(true, Ordering::Relaxed) {
                close();
                tell(Heard::Gone);
            }
        });
        let ends = Arc::clone(&gone);
        std::thread::spawn(move || {
            loop {
                let mut line = String::new();
                if !input.read_line(&mut line).is_ok_and(|read| read > 0) {
                    return ends();
                }
                if !hears(Heard::Line(line)) {
                    return;
                }
            }
        });
        Queue::new(output, MOST_WAITING, gone)
    }
}

/// Finds all there is to be for the session, and goes to its folder.
fn prepare(start: Start, channel: &Channel) -> Result<Setup, String> {
    let has_terminal = channel.has_terminal;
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
    if matches!(policy.on_disconnect, OnDisconnect::Wait(_)) {
        match &channel.socket {
            None => return Err("on_disconnect: to wait for a host takes a socket, given to --host".to_owned()),
            Some(Err(why)) => return Err(why.clone()),
            Some(Ok(_)) => {}
        }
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
    let mut setup = Setup { agent: started, servers: all, resume, drive: Some(Drive::new(wants)), folders };
    setup.contain().map_err(|error| format!("cadenza-acp: {error}"))?;
    Ok(setup)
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
    let mut started = native.start(agent, env);
    // A model of Muse's own answers what the policy says who is to answer, unless it is off. A person's choice stays.
    const JUDGE: &str = "MUSE_DISABLE_APPROVAL_JUDGE";
    if agent.is("muse")
        && (policy.approve.is_some() || policy.requests.permissions.is_some())
        && std::env::var_os(JUDGE).is_none()
    {
        started.env.entry(JUDGE.to_owned()).or_insert_with(|| "1".to_owned());
    }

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
    pub fn begin(self, tell: impl Fn(Heard) -> bool + Send + Sync + 'static) -> (Setup, Link) {
        let socket = self.channel.socket.as_ref().and_then(|socket| socket.as_ref().ok()).cloned();
        let tell: Tell = Arc::new(tell);
        let queue = self.channel.follow(Arc::clone(&tell));
        let folder = std::env::current_dir().unwrap_or_default();
        let open = move |path: PathBuf, is_whole| {
            let file = File::new(folder.join(path), &folder);
            if is_whole { attached::whole(&file.path, &file.shown) } else { Attached::file(file).read(Can::default()) }
        };
        let host = Host::new(self.starting, open, move |line| queue.send(line));
        (self.setup, Link { host, socket, tell, is_gone: false, until: None })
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
        let (setup, mut link) = self.begin(move |heard| hears.send(Event::Host(heard)).is_ok());
        let cwd = std::env::current_dir()?;
        let (mut engine, process) = setup.begin(cwd, move |event| drop(sender.send(Event::Agent(Box::new(event)))));

        loop {
            let event = match link.patience() {
                Some(patience) => events.recv_timeout(patience),
                None => events.recv().map_err(RecvTimeoutError::from),
            };
            let goes_on = match event {
                Ok(Event::Agent(event)) => {
                    engine.hear(*event);
                    true
                }
                Ok(Event::Host(heard)) => link.hear(&mut engine, heard),
                Err(RecvTimeoutError::Timeout) => true,
                Ok(Event::End) | Err(RecvTimeoutError::Disconnected) => false,
            };
            if !goes_on || !link.tell(&mut engine) || engine.session().is_lost() {
                break;
            }
        }
        let failure = link.failure().or(engine.failure()).map(str::to_owned);
        // With the engine goes the way to the agent, which ends its process.
        drop(engine);
        process.wait();
        link.end(failure.as_deref());
        Ok(failure)
    }
}

/// The host of a session that runs. It may go away, and another come in its place.
pub struct Link {
    host: Host,
    socket: Option<PathBuf>,
    tell: Tell,
    /// The last one is gone, and there is no way to another yet.
    is_gone: bool,
    /// When the session ends, unless a host says something before.
    until: Option<Instant>,
}

impl Link {
    /// Does what is heard. False when the session is to end.
    pub fn hear(&mut self, engine: &mut Engine, heard: Heard) -> bool {
        match heard {
            // One that is gone has no more say, not even by what it had sent before.
            Heard::Line(_) if self.is_gone => {}
            Heard::Line(line) => {
                self.until = None;
                self.host.hear(engine, &line);
            }
            Heard::Gone => {
                self.is_gone = true;
                self.host.left();
                match engine.host_left() {
                    HostLeft::Ends => return false,
                    HostLeft::GoesOn => {}
                    HostLeft::Waits(patience) => self.look_for_it(patience),
                }
            }
            Heard::Back(channel) => {
                self.is_gone = false;
                let queue = channel.follow(Arc::clone(&self.tell));
                self.host.back(engine, move |line| queue.send(line));
            }
        }
        true
    }

    /// Tells the host what happened, and closes what has waited for it long enough. False when the session
    /// is to end.
    pub fn tell(&mut self, engine: &mut Engine) -> bool {
        self.host.tell(engine);
        !self.host.is_over() && self.until.is_none_or(|until| Instant::now() < until)
    }

    /// How long it is until something is to be [told](Self::tell) though nothing happens.
    pub fn patience(&self) -> Option<Duration> {
        let left = self.until.map(|until| until.saturating_duration_since(Instant::now()));
        self.host.patience().into_iter().chain(left).min()
    }

    /// Why the session did not begin, if it did not.
    pub fn failure(&self) -> Option<&str> {
        self.host.failure()
    }

    /// Tells the host that the session is over and the agent gone, and why when it failed.
    pub fn end(self, failure: Option<&str>) {
        self.host.end(failure);
    }

    /// Tries to connect again to where the host was, for as long as `patience`. That there is a way to it
    /// does not say that anyone is there: until something is said the time goes on.
    fn look_for_it(&mut self, patience: Duration) {
        const BETWEEN: Duration = Duration::from_millis(200);
        let until = *self.until.get_or_insert_with(|| Instant::now() + patience);
        let (Some(socket), tell) = (self.socket.clone(), Arc::clone(&self.tell)) else { return };
        std::thread::spawn(move || {
            while Instant::now() < until {
                std::thread::sleep(BETWEEN);
                // Whether there is a terminal was asked before the session began.
                if let Ok(channel) = Channel::by_socket(&socket, false) {
                    tell(Heard::Back(channel));
                    return;
                }
            }
        });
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
    fn new(mut output: impl Write + Send + 'static, most: usize, gone: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (lines, to_write) = mpsc::channel::<String>();
        let (done, is_done) = mpsc::channel();
        let (waiting, is_gone) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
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

    use cadenza_core::engine::{By, Reason};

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
        let queue = Queue::new(Slow(Arc::clone(&written), may_go_on), 10, Arc::new(|| panic!("it is read")));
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
        let queue = Queue::new(Slow(Arc::default(), may_go_on), 10, Arc::new(move || gone.send(()).unwrap()));
        for _ in 0..9 {
            queue.send("four".to_owned());
        }
        let started = std::time::Instant::now();
        drop(queue);
        assert!(started.elapsed() < Duration::from_millis(500));
        assert_eq!(is_gone.try_iter().count(), 1);
    }

    /// A session that has begun and was let go on, with a host that it waits a minute for.
    fn driven() -> (Engine, Link) {
        struct Still;
        impl agent::AgentHandle for Still {
            fn send(&self, _: agent::Command) {}
        }
        let start = r#"{"jsonrpc": "2.0", "id": 1, "method": "start", "params": {"protocol": 1, "cwd": "/",
            "agent": {"name": "fake"}, "policy": {"on_disconnect": {"wait": 60}}}}"#;
        let Ok((starting, Start { policy, .. })) = cadenza_host::start(start) else { panic!("it is a start") };
        let wants = Wants {
            agent: "fake".to_owned(),
            policy,
            native: Native::default(),
            by_protocol: None,
            checked: Vec::new(),
            servers: Vec::new(),
            otherwise: To::Host,
            made_with: None,
        };
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), None, Still).driven(Drive::new(wants));
        let connected = agent::Event::Connected {
            sign_ins: vec![],
            can: Can::default(),
            build: agent::Build::default(),
            extensions: Vec::new(),
        };
        engine.hear(connected);
        engine.hear(agent::Event::Opened("s".into(), Vec::new()));
        let host = Host::new(starting, |_, _| Err("there is none".to_owned()), |_| {});
        let mut link = Link { host, socket: None, tell: Arc::new(|_| true), is_gone: false, until: None };
        assert!(link.tell(&mut engine) && link.hear(&mut engine, Heard::Line(RELEASE.to_owned())));
        (engine, link)
    }

    const RELEASE: &str = r#"{"jsonrpc": "2.0", "id": 2, "method": "release"}"#;

    fn by_socket() -> Channel {
        let (input, output) = std::os::unix::net::UnixStream::pair().unwrap();
        let (input, output) = (Box::new(BufReader::new(input)), Box::new(output));
        Channel { input, output, close: Box::new(|| {}), socket: None, has_terminal: false }
    }

    #[test]
    fn what_a_host_had_still_said_is_not_done_once_it_is_gone() {
        let (mut engine, mut link) = driven();
        assert!(link.hear(&mut engine, Heard::Gone));
        assert!(link.hear(&mut engine, Heard::Line(RELEASE.to_owned())));
        let say = |engine: &mut Engine| engine.say(By::Host, "Go", Vec::new()).map_err(|why| why.reason);
        assert_eq!(say(&mut engine), Err(Reason::Held));
        assert!(link.hear(&mut engine, Heard::Back(by_socket())));
        assert_eq!(say(&mut engine), Err(Reason::Held), "it is there, and has not let it go on");
        assert!(link.hear(&mut engine, Heard::Line(RELEASE.to_owned())));
        assert!(say(&mut engine).is_ok());
    }

    #[test]
    fn only_a_host_that_says_something_is_back() {
        let (mut engine, mut link) = driven();
        assert_eq!(link.patience(), None);
        link.hear(&mut engine, Heard::Gone);
        let until = link.until.unwrap();
        for _ in 0..2 {
            link.hear(&mut engine, Heard::Back(by_socket()));
            link.hear(&mut engine, Heard::Gone);
            assert_eq!(link.until, Some(until), "to come and go is no more time");
        }
        assert!(link.patience().is_some_and(|patience| patience <= Duration::from_secs(60)));
        link.hear(&mut engine, Heard::Back(by_socket()));
        assert!(link.tell(&mut engine));
        link.until = Some(Instant::now());
        assert!(!link.tell(&mut engine), "the time is up, and nobody said anything");
        link.hear(&mut engine, Heard::Line(RELEASE.to_owned()));
        assert_eq!((link.tell(&mut engine), link.patience()), (true, None));
    }

    #[test]
    fn it_is_started_only_as_it_is_asked_for() {
        let channel = |args: &[&str]| {
            Channel::from_args(&args.iter().map(OsString::from).collect::<Vec<_>>(), true)
                .map(|channel| channel.map(|it| it.has_terminal))
        };
        assert_eq!(channel(&["--headless"]), Ok(Some(false)));
        for other in [&[][..], &["claude"], &["--headless", "claude"], &["--host"], &["--headless", "--host"]] {
            assert_eq!(channel(other), Ok(None), "{other:?}");
        }
        for by_socket in [&["--host", "/no/such"][..], &["--headless", "--host", "/no/such"]] {
            assert!(channel(by_socket).is_err_and(|why| why.contains("no program to reach at /no/such")));
        }
    }
}
