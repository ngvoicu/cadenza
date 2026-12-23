//! A terminal to run the client in: it answers queries, keeps the screen, and takes reports
//! exactly as strictly as revision 0.4 of the Program Status Protocol lets a terminal be.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use portable_pty::{Child, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system};
use serde_json::Value;

pub const FULL_REPLY: &str = "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

const CLIENT: &str = env!("CARGO_BIN_EXE_cadenza-acp");
const HERE: &str = env!("CARGO_MANIFEST_DIR");
const SIZE: PtySize = PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 };
const PATIENCE: Duration = Duration::from_secs(8);
/// What the terminal has its reports of commands signed with, for nobody but the client.
pub const TOKEN: &str = "a-token-for-the-client-alone";

pub struct Terminal {
    held: Arc<(Mutex<Held>, Condvar)>,
    keys: Option<Arc<Mutex<Box<dyn Write + Send>>>>,
    child: Box<dyn Child + Send + Sync>,
    master: Option<Box<dyn MasterPty + Send>>,
    reader: Option<JoinHandle<()>>,
}

/// What the terminal holds.
pub struct Held {
    pub records: BTreeMap<String, Record>,
    /// Every report, in order, in the words of [`Record::to_string`], after its id.
    pub log: Vec<String>,
    /// Every address a link led to.
    pub links: BTreeSet<String>,
    /// Every command that was to be started again: the folder and its words, or none.
    pub resumes: Vec<Option<(String, Vec<String>)>>,
    screen: vt100::Parser,
    pending: Vec<u8>,
    is_closed: bool,
    is_closing: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    pub state: String,
    pub kind: Option<String>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

impl std::fmt::Display for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.state)?;
        self.kind.iter().try_for_each(|kind| write!(f, " {kind}"))?;
        self.progress.iter().try_for_each(|progress| write!(f, " {progress}%"))?;
        self.title.iter().try_for_each(|title| write!(f, " [{title}]"))?;
        self.msg.iter().try_for_each(|msg| write!(f, " {msg}"))
    }
}

/// What a program needs of the environment. The rest may hold the keys of whoever runs the tests, and
/// what a program is given can be in what a test shows as it fails.
pub fn environment() -> impl Iterator<Item = (&'static str, OsString)> {
    ["PATH", "HOME", "TMPDIR"].into_iter().filter_map(|name| Some((name, std::env::var_os(name)?)))
}

/// The program that is the fake agent.
pub fn fake_agent() -> String {
    let agent = PathBuf::from(CLIENT).with_file_name("examples").join("fake_agent");
    assert!(agent.exists(), "the fake agent is not built: run `cargo test` or `cargo build --examples`");
    agent.into_os_string().into_string().expect("a path in UTF-8")
}

/// What the fake agent is sent, as it writes it down.
pub struct Wire(PathBuf);

impl Wire {
    pub fn of(test: &str) -> Self {
        Self(std::env::temp_dir().join(format!("cadenza-wire-{test}-{}", std::process::id())))
    }

    /// The arguments of the client before `--`, and then of the fake agent, that is to say it can do
    /// `capabilities`.
    pub fn start(&self, args: &[&str], capabilities: &str) -> Terminal {
        self.run(Path::new(HERE), args, "fake-agent", capabilities)
    }

    /// With the work in `folder`, and an agent that says it is `named`.
    #[allow(dead_code, reason = "only the tests of the terminal use it")]
    pub fn start_in(&self, folder: &Path, named: &str, capabilities: &str) -> Terminal {
        self.run(folder, &[], named, capabilities)
    }

    fn run(&self, folder: &Path, args: &[&str], named: &str, capabilities: &str) -> Terminal {
        let (agent, log) = (fake_agent(), self.path());
        let agent = ["--", &agent, "--log", log, "--named", named, "--capabilities", capabilities];
        Terminal::run_in(folder, CLIENT, &[args, &agent].concat(), &[], Some(FULL_REPLY), "")
    }

    /// Where it writes that down.
    pub fn path(&self) -> &str {
        self.0.to_str().expect("a path in UTF-8")
    }

    /// What was in every prompt, in order.
    pub fn prompts(&self) -> Vec<Value> {
        self.sent("session/prompt").into_iter().map(|mut sent| sent["prompt"].take()).collect()
    }

    /// What was given with every call of `method`, in order.
    pub fn sent(&self, method: &str) -> Vec<Value> {
        let sent = self.all().into_iter().filter(|message| message["method"] == method);
        sent.map(|mut message| message["params"].take()).collect()
    }

    fn all(&self) -> Vec<Value> {
        let log = std::fs::read_to_string(&self.0).unwrap_or_default();
        log.split_inclusive('\n').map_while(|line| serde_json::from_str(line).ok()).collect()
    }

    /// Every method that was called, in order.
    pub fn methods(&self) -> Vec<String> {
        self.all().iter().filter_map(|message| Some(message["method"].as_str()?.to_owned())).collect()
    }

    /// Every response there was, in order: which request it is to, and what it says.
    pub fn answers(&self) -> Vec<(u64, String)> {
        let answer = |message: &Value| {
            let outcome = &message["result"]["outcome"];
            let said = [&outcome["optionId"], &outcome["outcome"], &message["result"]["action"]];
            let said = said.into_iter().find_map(Value::as_str).map_or_else(|| message.to_string(), str::to_owned);
            message["method"].is_null().then(|| Some((message["id"].as_u64()?, said)))?
        };
        self.all().iter().filter_map(answer).collect()
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

impl Terminal {
    /// Runs the client with the fake agent, in a terminal that answers the query with `reply`.
    /// With none it answers nothing at all, not even what every terminal does. `typed` is in its
    /// input before the client asks.
    pub fn run(agent_args: &[&str], reply: Option<&'static str>, typed: &str) -> Self {
        Self::run_command(&[&[&*fake_agent()], agent_args].concat(), reply, typed)
    }

    /// Runs the client with the agent that `agent` starts.
    pub fn run_command(agent: &[&str], reply: Option<&'static str>, typed: &str) -> Self {
        Self::run_client(&[&["--"], agent].concat(), &[], reply, typed)
    }

    /// Goes on with `session` of the fake agent.
    pub fn resume(session: &str) -> Self {
        Self::run_client(&["--resume", session, "--", &fake_agent()], &[], Some(FULL_REPLY), "")
    }

    /// Runs the client as `args` say, with `env` besides what every program is given.
    pub fn run_client(args: &[&str], env: &[(&str, &str)], reply: Option<&'static str>, typed: &str) -> Self {
        Self::run_in(Path::new(HERE), CLIENT, args, env, reply, typed)
    }

    /// Runs another program that starts the client.
    #[allow(dead_code, reason = "only the tests of the channel to a host use it")]
    pub fn run_program(program: &str, args: &[&str]) -> Self {
        Self::run_in(Path::new(HERE), program, args, &[], Some(FULL_REPLY), "")
    }

    fn run_in(
        folder: &Path,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        reply: Option<&'static str>,
        typed: &str,
    ) -> Self {
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(folder);
        command.env_clear();
        environment().for_each(|(name, value)| command.env(name, value));
        command.env("TERM", "xterm-256color");
        // What the person has set up is not for tests.
        command.env("XDG_CONFIG_HOME", "/nowhere");
        command.env("OSC7577_TOKEN", TOKEN);
        env.iter().for_each(|(name, value)| command.env(name, value));

        // One at a time: macOS now and then fails to open two at once.
        static OPENING: Mutex<()> = Mutex::new(());
        let opening = OPENING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let pair = native_pty_system().openpty(SIZE).expect("a terminal");
        drop(opening);
        let keys = Arc::new(Mutex::new(pair.master.take_writer().expect("its input")));
        let mut output = pair.master.try_clone_reader().expect("its output");
        keys.lock().unwrap().write_all(typed.as_bytes()).unwrap();
        let child = pair.slave.spawn_command(command).expect("the client");
        drop(pair.slave);

        let held = Held {
            records: BTreeMap::new(),
            log: Vec::new(),
            links: BTreeSet::new(),
            resumes: Vec::new(),
            screen: vt100::Parser::new(SIZE.rows.try_into().unwrap(), SIZE.cols.try_into().unwrap(), 0),
            pending: Vec::new(),
            is_closed: false,
            is_closing: false,
        };
        let held = Arc::new((Mutex::new(held), Condvar::new()));
        let (shared, answers) = (Arc::clone(&held), Arc::clone(&keys));
        let reader = std::thread::spawn(move || {
            let mut piece = [0; 4096];
            loop {
                let read = output.read(&mut piece).unwrap_or(0);
                let mut held = shared.0.lock().unwrap();
                held.is_closed = read == 0;
                for answer in held.take(&piece[..read], reply) {
                    answers.lock().unwrap().write_all(answer.as_bytes()).ok();
                }
                shared.1.notify_all();
                if read == 0 || held.is_closing {
                    return;
                }
            }
        });
        Self { held, keys: Some(keys), child, master: Some(pair.master), reader: Some(reader) }
    }

    pub fn start(agent_args: &[&str]) -> Self {
        let mut terminal = Self::run(agent_args, Some(FULL_REPLY), "");
        terminal.wait("a first report", |held| !held.log.is_empty());
        terminal
    }

    pub fn press(&mut self, keys: &str) {
        let input = self.keys.as_ref().expect("an open terminal");
        input.lock().unwrap().write_all(keys.as_bytes()).expect("the client reads its input");
    }

    /// Waits until `is_so`, and gives what it finds.
    #[track_caller]
    pub fn wait<T>(&mut self, what: &str, is_so: impl Fn(&Held) -> T) -> T
    where
        T: Found,
    {
        let held = self.held.0.lock().unwrap();
        let (held, _) =
            self.held.1.wait_timeout_while(held, PATIENCE, |held| !is_so(held).is_found() && !held.is_closed).unwrap();
        let found = is_so(&held);
        assert!(found.is_found(), "no {what}\nlog: {:#?}\nscreen:\n{}", held.log, held.screen.screen().contents());
        found
    }

    /// Waits for the root record to be `record`, in the words of the log.
    #[track_caller]
    pub fn wait_root(&mut self, record: &str) {
        self.wait(&format!("root record {record:?}"), |held| held.root().as_deref() == Some(record));
    }

    #[track_caller]
    pub fn wait_screen(&mut self, text: &str) {
        self.wait(&format!("{text:?} on the screen"), |held| held.shows(text));
    }

    /// Leaves, and gives the exit code and every report there was.
    pub fn leave(mut self) -> (u32, Vec<String>) {
        self.press("\x03\x03");
        self.ended()
    }

    pub fn ended(mut self) -> (u32, Vec<String>) {
        self.wait("end of the client", |held| held.is_closed);
        let code = self.child.wait().expect("its exit").exit_code();
        let held = self.held.0.lock().unwrap();
        assert!(held.records.is_empty(), "left behind: {:?}", held.records);
        (code, held.log.clone())
    }

    /// The window is closed. Every end of it has to go: the reader lets go of its own once there
    /// is output, which a key brings.
    pub fn close(&mut self) {
        self.held.0.lock().unwrap().is_closing = true;
        self.press("x");
        self.reader.take().map(JoinHandle::join).expect("a reader").expect("no panic in it");
        (self.keys, self.master) = (None, None);
    }

    pub fn pid(&self) -> u32 {
        self.child.process_id().expect("a process")
    }

    pub fn exit(&mut self) -> ExitStatus {
        self.child.wait().expect("its exit")
    }

    pub fn is_running(&mut self) -> bool {
        self.child.try_wait().expect("its state").is_none()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.child.kill().ok();
    }
}

pub trait Found {
    fn is_found(&self) -> bool;
}

impl Found for bool {
    fn is_found(&self) -> bool {
        *self
    }
}

impl<T> Found for Option<T> {
    fn is_found(&self) -> bool {
        self.is_some()
    }
}

impl Held {
    pub fn root(&self) -> Option<String> {
        self.records.get("").map(ToString::to_string)
    }

    pub fn shows(&self, text: &str) -> bool {
        self.screen.screen().contents().contains(text)
    }

    /// How many times `text` is on the screen.
    pub fn count(&self, text: &str) -> usize {
        self.screen.screen().contents().matches(text).count()
    }

    /// Takes output in, and gives what the terminal answers to it.
    fn take(&mut self, output: &[u8], reply: Option<&str>) -> Vec<String> {
        self.screen.process(output);
        self.pending.extend_from_slice(output);
        let mut answers = Vec::new();
        while let Some(start) = self.pending.iter().position(|b| *b == 0x1b) {
            self.pending.drain(..start);
            let Some(length) = sequence(&self.pending) else { return answers };
            let sequence: Vec<u8> = self.pending.drain(..length).collect();
            if sequence == b"\x1b[c" {
                answers.extend(reply.map(|_| "\x1b[?62;c".to_owned()));
            } else if let Some(link) = sequence.strip_prefix(b"\x1b]8;id=") {
                let link = String::from_utf8_lossy(link.strip_suffix(b"\x1b\\").unwrap()).into_owned();
                self.links.insert(link.split_once(';').expect("an id and an address").1.to_owned());
            } else if let Some(body) = sequence.strip_prefix(b"\x1b]7577;") {
                assert!(sequence.len() <= 2048, "a command of {} bytes", sequence.len());
                self.resume(std::str::from_utf8(body.strip_suffix(b"\x1b\\").unwrap()).expect("ASCII"));
            } else if let Some(body) = sequence.strip_prefix(b"\x1b]7501;") {
                assert!(sequence.len() <= 4096, "a report of {} bytes", sequence.len());
                let body = body.strip_suffix(b"\x07").or_else(|| body.strip_suffix(b"\x1b\\")).unwrap();
                match std::str::from_utf8(body).expect("ASCII") {
                    "?" => answers.extend(reply.map(str::to_owned)),
                    report => self.report(report),
                }
            }
        }
        self.pending.clear();
        answers
    }

    /// Takes in the command to start again. One that a terminal may not take is a failure of the
    /// client's.
    fn resume(&mut self, body: &str) {
        assert!(!body.contains(TOKEN), "{body:?}");
        let (body, mac) = body.rsplit_once(":mac=").expect("a hash at the end");
        assert!(mac.len() == 64 && mac.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{mac:?}");
        let mut pairs: BTreeMap<_, _> = body.split(':').map(|pair| pair.split_once('=').expect("a pair")).collect();
        assert!(pairs.remove("pid").is_some_and(|pid| pid.parse::<u32>().is_ok()), "{body:?}");
        let time: u64 = pairs.remove("time").and_then(|time| time.parse().ok()).expect("a time");
        assert!(UNIX_EPOCH.elapsed().unwrap().as_secs().abs_diff(time) < 60, "{body:?}");
        let of = |encoded: &str| line(encoded, 2048, 2048);
        let command = pairs.remove("argv").map(|argv| argv.split(',').map(of).collect());
        let cwd = pairs.remove("cwd").map(of);
        assert_eq!((command.is_none(), cwd.is_none()), (pairs.remove("clear") == Some("1"), command.is_none()));
        assert!(pairs.is_empty(), "unknown keys: {pairs:?}");
        self.resumes.push(cwd.zip(command));
    }

    /// Takes in a report. One that a terminal may discard, or a part of one it may skip, is a
    /// failure of the client's.
    fn report(&mut self, body: &str) {
        let mut pairs = BTreeMap::new();
        for pair in body.split(':') {
            let (key, value) = pair.split_once('=').unwrap_or_else(|| panic!("{pair:?} is no pair in {body:?}"));
            assert!(!key.is_empty() && key.len() <= 16 && key.bytes().all(|b| b.is_ascii_lowercase()), "{body:?}");
            let allowed = |b: u8| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b);
            assert!(!value.is_empty() && value.bytes().all(allowed), "{body:?}");
            assert!(pairs.insert(key, value).is_none(), "{key} twice in {body:?}");
        }
        let id = pairs.remove("id").unwrap_or_default().to_owned();
        let segment = |part: &str| {
            (1..=32).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
        };
        let is_id = id.len() <= 128 && id.split('/').count() <= 8 && id.split('/').all(segment);
        assert!(id.is_empty() || is_id, "{body:?}");

        let state = pairs.remove("state").expect("a state").to_owned();
        if state == "clear" {
            assert!(pairs.is_empty(), "{body:?}");
            self.log.push(format!("{id}: clear"));
            self.records.retain(|record, _| !(id.is_empty() || *record == id || record.starts_with(&format!("{id}/"))));
            return;
        }
        assert!(["idle", "working", "done", "blocked", "error"].contains(&state.as_str()), "{body:?}");
        let kind = pairs.remove("kind").map(str::to_owned);
        assert!(kind.is_none() || state == "blocked", "{body:?}");
        assert!(kind.as_deref().is_none_or(|kind| ["permission", "question", "auth"].contains(&kind)), "{body:?}");
        let progress = pairs.remove("progress").map(|progress| progress.parse().expect("a number"));
        assert!(progress.is_none_or(|progress: u8| progress <= 100), "{body:?}");
        assert!(progress.is_none() || state == "blocked" || state == "working", "{body:?}");
        let app = pairs.remove("app").map(str::to_owned);
        assert!(app.as_deref().is_none_or(segment), "{body:?}");
        let title = pairs.remove("title").map(|title| line(title, 256, 192));
        let msg = pairs.remove("msg").map(|msg| line(msg, 2732, 2048));
        assert!(pairs.is_empty(), "unknown keys: {pairs:?}");

        let record = Record { state, kind, progress, app, title, msg };
        self.log.push(format!("{id}: {record}"));
        self.records.insert(id, record);
        assert!(self.records.len() <= 64);
    }
}

fn line(encoded: &str, most_encoded: usize, most: usize) -> String {
    let config = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    assert!(encoded.len() <= most_encoded);
    let decoded = GeneralPurpose::new(&base64::alphabet::STANDARD, config).decode(encoded).expect("base64");
    assert!(decoded.len() <= most);
    let line = String::from_utf8(decoded).expect("UTF-8");
    assert!(!line.contains(char::is_control), "{line:?}");
    line
}

/// How long the escape sequence is that `bytes` start with; none when it is not whole yet.
fn sequence(bytes: &[u8]) -> Option<usize> {
    match bytes.get(1)? {
        b'[' => bytes[2..].iter().position(|b| (0x40..=0x7e).contains(b)).map(|end| end + 3),
        b']' => {
            let end = bytes.iter().skip(2).position(|b| matches!(b, 0x07 | 0x1b))? + 2;
            if bytes[end] == 0x07 { Some(end + 1) } else { bytes.get(end + 1).map(|_| end + 2) }
        }
        _ => Some(2),
    }
}
