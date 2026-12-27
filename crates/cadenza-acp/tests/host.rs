//! The client as a program that drives it sees it: the real program without a terminal, or beside
//! one, with an agent that does what it is told.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "a failure here is the test's answer")]

#[allow(dead_code, reason = "the tests of the terminal use the rest")]
mod support;

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use support::{FULL_REPLY, TOKEN, Terminal, Wire, environment, fake_agent};

const PATIENCE: Duration = Duration::from_secs(8);
const DOWN: &str = "\x1b[B";
const ENTER: &str = "\r";
const TAB: &str = "\t";

/// Without a terminal, or beside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Headless,
    /// The same by a socket.
    HeadlessAt,
    Beside,
}

const BOTH: [Way; 2] = [Way::Headless, Way::Beside];

/// The program that drives the client. It knows nothing of it but what is written.
struct Host {
    program: Program,
    /// None once it is gone.
    input: Option<Box<dyn Write>>,
    socket: Option<UnixStream>,
    listener: Option<Listener>,
    lines: Receiver<Value>,
    /// All it was told besides answers, and how much of that was looked at.
    told: Vec<Value>,
    seen: usize,
    calls: u64,
}

enum Program {
    Headless(Process),
    Beside(Terminal),
}

/// One that does not outlive its test, however that ends.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// Where the client connects to, and does again if it is to. None listens there while the host is away.
struct Listener(Option<UnixListener>, PathBuf);

impl Listener {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("cadenza-host-{}-{count}", std::process::id()));
        Self(Some(UnixListener::bind(&path).unwrap()), path)
    }

    fn path(&self) -> &str {
        self.1.to_str().unwrap()
    }

    fn accept(&mut self) -> UnixStream {
        let listener = self.0.get_or_insert_with(|| UnixListener::bind(&self.1).unwrap());
        listener.set_nonblocking(true).unwrap();
        let started = Instant::now();
        loop {
            if let Ok((stream, _)) = listener.accept() {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            assert!(started.elapsed() < PATIENCE, "the client does not connect");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn close(&mut self) {
        self.0 = None;
        std::fs::remove_file(&self.1).ok();
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.close();
    }
}

/// What `output` says, a message a line.
fn messages(output: impl Read + Send + 'static) -> Receiver<Value> {
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            sender.send(serde_json::from_str(&line).expect("a message a line")).ok();
        }
    });
    lines
}

/// The client without a terminal, with `args`, and none of the environment of whoever runs the tests.
fn headless(args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cadenza-acp"));
    command.arg("--headless").args(args).env_clear().envs(environment());
    command.envs(env.iter().copied()).env("OSC7577_TOKEN", TOKEN).stderr(Stdio::piped());
    command
}

impl Host {
    fn begin(way: Way) -> Self {
        Self::begin_with(way, &[("XDG_CONFIG_HOME", "/nowhere")])
    }

    /// With `env` besides what every program is given.
    fn begin_with(way: Way, env: &[(&str, &str)]) -> Self {
        if way == Way::Headless {
            let mut child = headless(&[], env).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let (output, input) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
            let (program, lines) = (Program::Headless(Process(child)), messages(output));
            let input: Option<Box<dyn Write>> = Some(Box::new(input));
            return Self { program, input, socket: None, listener: None, lines, told: vec![], seen: 0, calls: 0 };
        }
        let listener = Listener::new();
        let args = ["--host", listener.path()];
        let program = match way {
            Way::Beside => Program::Beside(Terminal::run_client(&args, env, Some(FULL_REPLY), "")),
            _ => Program::Headless(Process(headless(&args, env).stdin(Stdio::null()).spawn().unwrap())),
        };
        Self::at(listener, program)
    }

    /// The host of `program`, that connects to `listener`.
    fn at(listener: Listener, program: Program) -> Self {
        let (listener, lines) = (Some(listener), channel().1);
        let mut host = Self { program, input: None, socket: None, listener, lines, told: vec![], seen: 0, calls: 0 };
        host.listen();
        host
    }

    /// Waits for the client to connect, and knows nothing of what was before.
    fn listen(&mut self) {
        let stream = self.listener.as_mut().expect("there is a socket").accept();
        self.lines = messages(stream.try_clone().unwrap());
        self.socket = Some(stream.try_clone().unwrap());
        self.input = Some(Box::new(stream));
        (self.told, self.seen, self.calls) = (Vec::new(), 0, 0);
    }

    /// Starts a session with the fake agent, that has these `args`, as `more` has it besides.
    fn start(&mut self, args: &[&str], more: Value) -> Value {
        let mut params = json!({"protocol": 1, "agent": {"command": fake_agent(), "args": args}, "cwd": folder()});
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.call("start", params)
    }

    /// One that is let go on right away.
    fn started(way: Way, args: &[&str], more: Value) -> Self {
        let mut host = Self::begin(way);
        host.start(args, more);
        host.call("release", json!({}));
        host
    }

    fn write(&mut self, line: &str) {
        writeln!(self.input.as_mut().expect("it is there"), "{line}").expect("it is read");
    }

    /// What was answered: the result, or the error.
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.calls += 1;
        let id = self.calls;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string());
        loop {
            let mut said = self.next().unwrap_or_else(|| panic!("no answer to {method}: {:#?}", self.told));
            if said["id"] == id {
                assert!(said["result"].is_null() != said["error"].is_null(), "{said}");
                return if said["error"].is_null() { said["result"].take() } else { said["error"].take() };
            }
            self.told.push(said);
        }
    }

    /// Why a call came to nothing, in a word.
    fn refused(&mut self, method: &str, params: Value) -> String {
        let answer = self.call(method, params);
        answer["data"]["reason"].as_str().unwrap_or_else(|| panic!("{method} went through: {answer}")).to_owned()
    }

    fn next(&self) -> Option<Value> {
        self.lines.recv_timeout(PATIENCE).ok()
    }

    /// The next thing it is told by `method` that has all of `like` in it.
    #[track_caller]
    fn told(&mut self, method: &str, like: Value) -> Value {
        loop {
            while self.seen < self.told.len() {
                let told = &self.told[self.seen];
                self.seen += 1;
                let has_all = like.as_object().unwrap().iter().all(|(key, value)| told["params"][key] == *value);
                if told["method"] == method && has_all {
                    return told["params"].clone();
                }
            }
            match self.next() {
                Some(told) => self.told.push(told),
                None => panic!("not told of {method} {like}: {:#?}", self.told),
            }
        }
    }

    /// Has the agent do `prompt` to its end. Gives how that was.
    #[track_caller]
    fn turn(&mut self, prompt: &str) -> String {
        let turn = self.call("prompt", json!({"text": prompt}))["turn"].clone();
        let ended = self.told("turn", json!({"turn": turn, "state": "ended"}));
        ended["ending"].as_str().unwrap().to_owned()
    }

    fn terminal(&mut self) -> &mut Terminal {
        match &mut self.program {
            Program::Beside(terminal) => terminal,
            Program::Headless(_) => panic!("there is none"),
        }
    }

    /// Goes away without a word, and with it what listens for the client.
    fn leave(&mut self) {
        self.listener.iter_mut().for_each(Listener::close);
        self.input = None;
        // The thread that reads would hold it open.
        self.socket.take().map(|socket| socket.shutdown(Shutdown::Both));
    }

    /// Waits for the client to end. Gives its exit code, and all that was told until then.
    fn ended(mut self) -> (u32, Vec<Value>) {
        while let Ok(told) = self.lines.recv_timeout(PATIENCE) {
            self.told.push(told);
        }
        let code = match self.program {
            Program::Headless(Process(ref mut child)) => {
                let started = Instant::now();
                while child.try_wait().unwrap().is_none() {
                    assert!(started.elapsed() < PATIENCE, "it does not end");
                    std::thread::sleep(Duration::from_millis(10));
                }
                u32::try_from(child.wait().unwrap().code().expect("not by a signal")).unwrap()
            }
            Program::Beside(terminal) => terminal.ended().0,
        };
        (code, self.told)
    }
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Everything goes to the host, whether there is a terminal or not.
fn all_to_host() -> Value {
    json!({"requests": {"permissions": "host", "forms": "host", "sign_in": "host"}})
}

/// All that the agent said to `told`, in one.
fn words(told: &[Value]) -> String {
    let said = told.iter().filter(|it| it["method"] == "message" && it["params"]["by"] == "agent");
    said.filter_map(|it| it["params"]["text"].as_str()).collect()
}

#[test]
fn a_session_is_driven_in_the_same_words_with_a_terminal_and_without() {
    let [headless, beside] = BOTH.map(|way| {
        let mut host = Host::begin(way);
        let begun = host.start(&[], json!({"policy": all_to_host()}));
        assert_eq!((&begun["session"], &begun["agent"]["name"]), (&json!("sess/root:1"), &json!("fake-agent")));
        assert_eq!((&begun["applied"], &begun["settings"][0]["value"]), (&json!([]), &json!("fake-1")));
        assert_eq!(host.refused("prompt", json!({"text": "work"})), "held");
        assert_eq!(host.call("release", json!({})), json!({}));

        assert_eq!(host.turn("work"), "finished");
        let turn = host.call("prompt", json!({"text": "wait"}))["turn"].clone();
        host.told("tool", json!({"turn": turn, "title": "sleep", "status": "running"}));
        assert_eq!(host.refused("prompt", json!({"text": "more"})), "busy");
        host.call("cancel", json!({}));
        host.told("turn", json!({"turn": turn, "ending": "cancelled"}));

        host.call("prompt", json!({"text": "permit"}));
        let asked = host.told("request", json!({"kind": "permission", "to": "host"}));
        assert_eq!(asked["tool"]["input"]["command"], "cargo publish --token \"$TOKEN\"");
        assert_eq!(asked["options"][0], json!({"id": "yes", "name": "Allow once", "effect": "allow_once"}));
        let answer = json!({"request": asked["request"], "option": "yes"});
        assert_eq!(host.refused("answer", json!({"request": asked["request"], "option": "maybe"})), "invalid");
        assert_eq!(host.call("answer", answer.clone()), json!({}));
        assert_eq!(host.refused("answer", answer), "closed");
        host.told("turn", json!({"ending": "finished"}));

        host.call("prompt", json!({"text": "question"}));
        let asked = host.told("request", json!({"kind": "form"}));
        assert_eq!(asked["fields"][0], json!({"name": "branch", "label": "Branch", "required": true, "takes": "text"}));
        let answer = |content: Value| json!({"request": asked["request"], "content": content});
        assert_eq!(host.refused("answer", answer(json!({"push": true}))), "invalid");
        host.call("answer", answer(json!({"branch": "main", "push": true})));
        host.told("turn", json!({"ending": "finished"}));

        assert_eq!(host.call("set", json!({"setting": "model", "value": "fake-2-mini"})), json!({}));
        assert_eq!(host.refused("set", json!({"setting": "model", "value": "locked"})), "refused");
        assert_eq!(host.refused("set", json!({"setting": "model", "value": "none"})), "invalid");
        host.call("close", json!({}));
        let (code, told) = host.ended();
        assert_eq!(code, 0, "{way:?}");
        told
    });
    assert_eq!(headless, beside);
    let said = words(&headless);
    for expected in ["Mended.\nIt was a typo.", r#"Chose "yes""#, r#""branch":"main","push":true"#] {
        assert!(said.contains(expected), "{expected:?} is not in {said:?}");
    }
    assert_eq!(headless.last().unwrap()["method"], "ended");
}

#[test]
fn a_session_that_cannot_be_as_it_has_to_is_not_begun() {
    for way in BOTH {
        let wire = Wire::of(&format!("unmet-{way:?}"));
        let of = |mode: &str, need: &str| {
            json!({"policy": {"system_prompt": {"mode": mode, "text": "Be brief", "need": need},
                "effort": {"value": "none", "need": "preferred"}}})
        };
        let args = |capabilities| ["--log", wire.path(), "--capabilities", capabilities];
        let appends = r#"{"sessionCapabilities": {"systemPrompt": {}}}"#;

        let mut host = Host::begin(way);
        let unmet = host.start(&args(appends), of("override", "required"));
        assert_eq!(unmet["data"]["reason"], "unmet");
        assert_eq!(unmet["data"]["unmet"][0]["requirement"], "system_prompt");
        assert_eq!(unmet["message"], "system_prompt: fake_agent takes no system prompt in place of its own");
        assert_eq!((host.ended().0, wire.methods()), (1, vec!["initialize".to_owned()]));

        let mut host = Host::begin(way);
        let met = host.start(&args(appends), of("append", "required"));
        let sources: Vec<_> =
            met["applied"].as_array().unwrap().iter().map(|it| it["source"].as_str().unwrap()).collect();
        assert_eq!(sources, ["agent", "none"], "{met}");
        assert_eq!((host.call("release", json!({})), host.turn("hello")), (json!({}), "finished".to_owned()));
        assert_eq!(wire.sent("session/new")[0]["systemPrompt"]["content"][0]["text"], "Be brief");
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0);
    }
}

#[test]
fn what_is_wrong_with_a_start_is_said_before_the_agent_is_started() {
    let wire = Wire::of("wrong");
    let args = ["--log", wire.path()];
    let wrong = [
        (json!({"policy": {"sistem_prompt": 1}}), "unknown field `sistem_prompt`"),
        (json!({"protocol": 2}), "protocol 2 is not known"),
        (json!({"cwd": "here"}), "cwd: it has to be the whole path"),
        (json!({"agent": {"name": "nobody"}}), "there is no \"nobody\", but agy, claude"),
        (json!({"servers": {"a": {"command": "sh", "trust": true}}}), "unknown field `trust` in \"a\""),
        (json!({"policy": {"requests": {"permissions": "terminal"}}}), "no terminal here to ask in"),
        (json!({"policy": {"tools": {"allow": {"a": ["b"]}}}}), "there is no server \"a\""),
    ];
    for (more, why) in wrong {
        let mut host = Host::begin(Way::Headless);
        let answer = host.start(&args, more);
        assert!(answer["message"].as_str().unwrap().contains(why), "{answer}");
        assert_eq!(host.ended().0, 2);
    }
    let mut host = Host::begin(Way::Headless);
    host.write("{");
    assert_eq!(host.next().unwrap()["error"]["data"]["reason"], "parse");
    let mut host = Host::begin(Way::Headless);
    assert_eq!(host.refused("prompt", json!({"text": "a"})), "not_started");
    let mut host = Host::begin(Way::Headless);
    host.leave();
    assert_eq!(host.ended().0, 2, "it is gone before it said anything");
    assert_eq!(wire.methods(), Vec::<String>::new());
}

#[test]
fn an_agent_that_fails_at_its_start_is_told_of() {
    for way in BOTH {
        let mut host = Host::begin(way);
        let answer = host.start(&[], json!({"agent": {"command": "/no/such-agent"}}));
        assert_eq!(answer["data"]["reason"], "failed", "{answer}");
        let (code, told) = host.ended();
        assert_eq!((code, &told.last().unwrap()["method"]), (1, &json!("ended")));
        assert!(told.last().unwrap()["params"]["failure"].is_string());
    }
}

#[test]
fn a_request_is_answered_where_it_goes_and_nowhere_else() {
    let policy = json!({"policy": {"requests": {"permissions": "host", "forms": "terminal"}}});
    let mut host = Host::started(Way::Beside, &[], policy);
    host.call("prompt", json!({"text": "permit"}));
    let asked = host.told("request", json!({"to": "host"}));
    host.terminal().wait_root("blocked permission cargo publish");
    host.terminal().wait_screen("not here, but where it was started from");
    host.terminal().press(&format!("{TAB}{DOWN}{ENTER}"));
    host.terminal().press("mine");
    host.terminal().wait_screen("mine");
    host.call("answer", json!({"request": asked["request"], "option": "no"}));
    host.told("request_closed", json!({"request": asked["request"], "by": "host"}));
    host.told("turn", json!({"ending": "finished"}));
    // What is typed and what the host says come by two ways, in no order.
    host.terminal().press("\x03");
    host.terminal().wait("the draft to be gone", |held| !held.shows("mine"));

    host.call("prompt", json!({"text": "question"}));
    let asked = host.told("request", json!({"kind": "form", "to": "terminal"}));
    let answer = json!({"request": asked["request"], "content": {"branch": "main"}});
    assert_eq!(host.refused("answer", answer), "not_yours");
    host.terminal().wait_screen("enter confirm");
    host.terminal().press(&format!("dev{}{ENTER}", DOWN.repeat(2)));
    host.told("request_closed", json!({"by": "person"}));
    host.told("turn", json!({"ending": "finished"}));
    assert!(words(&host.told).contains(r#""branch":"dev""#));

    let mut host = Host::started(Way::Headless, &[], json!({"policy": {"requests": {"permissions": "refuse"}}}));
    host.call("prompt", json!({"text": "permit"}));
    let asked = host.told("request", json!({"to": "refuse"}));
    host.told("request_closed", json!({"by": "policy"}));
    assert_eq!(host.refused("answer", json!({"request": asked["request"], "option": "yes"})), "closed");
    host.told("message", json!({"text": r#"Chose "no""#}));
    host.told("turn", json!({"ending": "finished"}));

    // The agent might keep this one, so it is cancelled.
    host.call("prompt", json!({"text": "permit or never"}));
    host.told("request", json!({"to": "refuse"}));
    host.told("request_closed", json!({"by": "policy"}));
    host.told("turn", json!({"ending": "cancelled"}));
    assert!(!words(&host.told).contains("never"));
}

#[test]
fn the_person_takes_part_once_the_host_lets_them() {
    let mut host = Host::begin(Way::Beside);
    host.start(
        &[],
        json!({"policy": {"model": {"value": "fake-1", "locked": true}, "commands": {"allow": ["compact"]}}}),
    );
    host.terminal().wait_root("idle");
    host.terminal().press(&format!("hello{ENTER}"));
    host.terminal().wait_screen("Nothing can be asked yet");
    host.call("release", json!({}));
    host.terminal().press(ENTER);
    let turn = host.told("turn", json!({"state": "began"}));
    assert_eq!((&turn["by"], &turn["text"]), (&json!("person"), &json!("hello")));
    host.told("turn", json!({"state": "ended"}));

    assert_eq!(host.turn("from afar"), "finished");
    host.terminal().wait_screen("You said: from afar");
    host.terminal().wait("no command: the session is the host's to go on with", |held| held.resumes.is_empty());
    host.terminal().press(&format!("/plan it{ENTER}"));
    host.terminal().wait_screen("leaves this command out");
    host.terminal().press(&format!("\x03/new{ENTER}"));
    host.terminal().wait_screen("no other can be opened here");
    host.terminal().press(&format!("/model fake-2-mini{ENTER}"));
    host.terminal().wait_screen("keeps it as it is");
    host.terminal().press("\x03\x03");
    let (code, told) = host.ended();
    assert_eq!((code, &told.last().unwrap()["method"]), (0, &json!("ended")));
}

#[test]
fn a_session_is_signed_in_for_before_it_begins() {
    let mut host = Host::begin(Way::Headless);
    host.write(
        &json!({"jsonrpc": "2.0", "id": "a", "method": "start", "params":
            {"protocol": 1, "agent": {"command": fake_agent(), "args": ["--auth"]}, "cwd": folder()}})
        .to_string(),
    );
    let asked = host.told("request", json!({"kind": "sign_in"}));
    assert_eq!(asked["ways"], json!([{"id": "browser", "name": "Sign in with a browser", "needs_terminal": false}]));
    host.told("state", json!({"records": [{"state": "blocked", "kind": "auth", "message": "Sign in to fake_agent"}]}));
    host.call("answer", json!({"request": "sign_in", "way": "browser"}));
    let begun = std::iter::from_fn(|| host.next()).find(|told| told["id"] == "a").unwrap();
    assert_eq!(begun["result"]["session"], "sess/root:1");
}

/// Where the simulated agent leaves that the person has signed in.
fn sign_in_file() -> PathBuf {
    std::env::temp_dir().join(format!("cadenza-host-signed-in-{}", std::process::id()))
}

/// Starts a session that has to be signed in for, with these `args` besides, and gives the ways there
/// are. The start is answered only after that, so it is not waited for.
fn ways_to_sign_in(way: Way, args: &[&str], requests: Value) -> (Host, Value) {
    let mut host = Host::begin(way);
    let file = sign_in_file();
    std::fs::remove_file(&file).ok();
    let args = [&["--auth-in", file.to_str().unwrap()], args].concat();
    let agent = json!({"command": fake_agent(), "args": args});
    let params = json!({"protocol": 1, "agent": agent, "cwd": folder(), "policy": {"requests": requests}});
    host.write(&json!({"jsonrpc": "2.0", "id": "start", "method": "start", "params": params}).to_string());
    let ways = host.told("request", json!({"kind": "sign_in"}))["ways"].clone();
    (host, ways)
}

#[test]
fn what_a_subagent_says_is_not_taken_for_the_agents_own_words() {
    let mut host = Host::started(Way::Beside, &[], json!({}));
    assert_eq!(host.turn("marked subagent"), "finished");
    let of = |method: &str| -> Vec<Value> {
        let told = host.told.iter().filter(|told| told["method"] == method);
        told.map(|told| told["params"].clone()).collect()
    };
    assert_eq!(
        of("subagent"),
        [json!({"session": "sess/root:1", "subagent": "child:1", "title": "Reviewer", "turn": 1})]
    );
    let said = of("message").into_iter().map(|it| (it["session"].clone(), it["text"].clone()));
    let expected = [("child:1", "All"), ("child:1", " good"), ("sess/root:1", "Reviewed")];
    assert_eq!(said.collect::<Vec<_>>(), expected.map(|(session, text)| (json!(session), json!(text))));
    host.terminal().wait_screen("[Reviewer] All good");
    host.terminal().wait_root("done Reviewed");
}

#[test]
fn a_command_to_sign_in_is_there_only_for_the_person_at_the_terminal() {
    let by_command = json!({"id": "code", "name": "Sign in with a code", "needs_terminal": true});
    let by_browser = json!({"id": "browser", "name": "Sign in with a browser", "needs_terminal": false});
    let begun = |host: &mut Host| std::iter::from_fn(|| host.next()).find(|told| told["id"] == "start").unwrap();

    let (mut host, ways) = ways_to_sign_in(Way::Beside, &["--auth"], json!({}));
    assert_eq!(ways, json!([by_command, by_browser]));
    host.terminal().wait_screen("Sign in with a code");
    host.terminal().press(&format!("{DOWN}{ENTER}"));
    host.terminal().wait_screen("The code?");
    host.terminal().press("right\r");
    assert_eq!(begun(&mut host)["result"]["session"], "sess/root:1");

    // Where the program is asked, the other way is the only one, and it works.
    for (way, requests) in [(Way::Headless, json!({})), (Way::Beside, json!({"sign_in": "host"}))] {
        let (mut host, ways) = ways_to_sign_in(way, &["--auth"], requests);
        assert_eq!(ways, json!([by_browser]), "{way:?}");
        host.write(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "answer", "params":
            {"request": "sign_in", "way": "browser"}})
            .to_string(),
        );
        assert_eq!(begun(&mut host)["result"]["session"], "sess/root:1", "{way:?}");
    }

    // There may be none, and then it can only say no.
    let (mut host, ways) = ways_to_sign_in(Way::Headless, &[], json!({}));
    assert_eq!(ways, json!([]));
    host.write(r#"{"jsonrpc": "2.0", "id": 1, "method": "answer", "params": {"request": "sign_in"}}"#);
    assert_eq!(begun(&mut host)["error"]["data"]["reason"], "failed");
    assert_eq!((host.ended().0, sign_in_file().exists()), (1, false));

    // An agent that offers it all the same is not given a terminal that is not there.
    let (mut host, ways) = ways_to_sign_in(Way::Headless, &["--auth-unasked"], json!({}));
    assert_eq!(ways, json!([by_command]));
    assert_eq!(host.refused("answer", json!({"request": "sign_in", "way": "code"})), "invalid");
}

#[test]
fn a_form_is_not_asked_for_where_nobody_is_to_fill_it_in() {
    let mut host = Host::started(Way::Headless, &[], json!({"policy": {"requests": {"forms": "refuse"}}}));
    assert_eq!(host.turn("question"), "finished");
    assert_eq!(words(&host.told), "Nobody to ask");
    // Nor is an agent that asks for one all the same answered with more than that there is none.
    assert_eq!(host.turn("question unasked"), "finished");
    assert!(words(&host.told).contains("-32602"), "{}", words(&host.told));
    assert!(host.told.iter().all(|told| told["method"] != "request"), "the host is told of no form");

    // One that the host is asked for and turns down is known to it.
    let mut host = Host::started(Way::Headless, &[], json!({}));
    host.call("prompt", json!({"text": "question"}));
    let asked = host.told("request", json!({"kind": "form", "to": "host"}));
    host.call("answer", json!({"request": asked["request"]}));
    host.told("request_closed", json!({"by": "host"}));
    host.told("turn", json!({"ending": "finished"}));
    assert!(words(&host.told).contains(r#""action":"decline""#));
}

#[test]
fn a_question_in_a_method_of_the_agents_own_is_a_form_like_any_other() {
    let cancelled = r#"Answer: {"outcome":"cancelled"}"#;
    for way in BOTH {
        let mut host = Host::started(way, &[], json!({"policy": all_to_host()}));

        // Choices, and the person's own words beside them.
        host.call("prompt", json!({"text": "own question"}));
        let asked = host.told("request", json!({"kind": "form", "to": "host"}));
        assert_eq!(asked["session"], "sess/root:1");
        assert_eq!(asked["message"], "Please answer the following questions.");
        let own_words = |name: &str| json!({"name": name, "label": "Other", "required": false, "takes": "text"});
        assert_eq!(
            asked["fields"],
            json!([
                {
                    "name": "question_0",
                    "label": "Which environment?",
                    "required": false,
                    "takes": "one",
                    "choices": [{"value": "Staging", "name": "Staging"}, {"value": "Production", "name": "Production"}],
                },
                own_words("question_0_custom"),
                {
                    "name": "question_1",
                    "label": "Which checks?",
                    "required": false,
                    "takes": "many",
                    "choices": [{"value": "Format", "name": "Format"}, {"value": "Tests", "name": "Tests"}],
                    "least": 0,
                    "default": [],
                },
                own_words("question_1_custom"),
            ])
        );
        let answer = |content: Value| json!({"request": asked["request"], "content": content});
        assert_eq!(host.refused("answer", answer(json!({"question_0": "Elsewhere"}))), "invalid");
        let content = json!({"question_0": "Staging", "question_1": ["Tests"], "question_1_custom": "Lint"});
        assert_eq!(host.call("answer", answer(content)), json!({}));
        host.told("request_closed", json!({"request": asked["request"], "by": "host", "outcome": "answered"}));
        host.told("turn", json!({"ending": "finished"}));
        let expected =
            r#"{"outcome":"accepted","answers":{"Which checks?":["Tests","Lint"],"Which environment?":["Staging"]}}"#;
        assert!(words(&host.told).contains(expected), "{way:?}: {}", words(&host.told));

        // Declined.
        host.call("prompt", json!({"text": "own question"}));
        let asked = host.told("request", json!({"kind": "form", "to": "host"}));
        assert_eq!(host.call("answer", json!({"request": asked["request"]})), json!({}));
        host.told("request_closed", json!({"request": asked["request"], "by": "host", "outcome": "declined"}));
        host.told("turn", json!({"ending": "finished"}));
        assert!(words(&host.told).contains(cancelled), "{way:?}");

        // Stopped with the turn.
        let before = host.told.len();
        host.call("prompt", json!({"text": "own question cancel"}));
        let asked = host.told("request", json!({"kind": "form", "to": "host"}));
        assert_eq!(host.call("cancel", json!({})), json!({}));
        host.told("request_closed", json!({"request": asked["request"], "by": "host", "outcome": "cancelled"}));
        host.told("turn", json!({"ending": "cancelled"}));
        assert!(words(&host.told[before..]).contains(cancelled), "{way:?}");

        // One that cannot be answered gets an error, and nobody is asked.
        let before = host.told.len();
        assert_eq!(host.turn("own question bad"), "finished");
        assert!(host.told[before..].iter().all(|told| told["method"] != "request"), "{way:?}");
        assert!(words(&host.told[before..]).contains("-32602"), "{way:?}: {}", words(&host.told[before..]));

        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{way:?}");

        // Nobody is asked where forms are refused either, and the agent is told so.
        let mut host = Host::started(way, &[], json!({"policy": {"requests": {"forms": "refuse"}}}));
        assert_eq!(host.turn("own question"), "finished");
        assert!(host.told.iter().all(|told| told["method"] != "request"), "{way:?}");
        assert!(words(&host.told).contains("-32602"), "{way:?}: {}", words(&host.told));
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{way:?}");
    }

    let mut policy = all_to_host();
    policy["requests"]["timeout"] = json!(1);
    let mut host = Host::started(Way::Headless, &[], json!({"policy": policy}));
    host.call("prompt", json!({"text": "own question"}));
    host.told("request", json!({"kind": "form", "to": "host"}));
    host.told("turn", json!({"ending": "finished"}));
    assert_eq!(closed(&host), ["timeout", "declined"]);
    assert!(words(&host.told).contains(cancelled));
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
}

#[test]
fn what_is_said_besides_a_label_reaches_the_host() {
    let mut host = Host::started(Way::Headless, &[], json!({"policy": all_to_host()}));
    host.call("prompt", json!({"text": "described question"}));
    let asked = host.told("request", json!({"kind": "form", "to": "host"}));
    let fields = &asked["fields"];
    assert_eq!([&fields[0]["detail"], &fields[1]["detail"]], ["Which environment?", "Which checks?"]);
    assert_eq!(
        fields[0]["choices"],
        json!([
            {"value": "Staging", "name": "Staging", "detail": "The test servers"},
            {"value": "Production", "name": "Production"},
        ])
    );
    assert_eq!(host.call("answer", json!({"request": asked["request"]})), json!({}));
    host.told("turn", json!({"ending": "finished"}));
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
}

#[test]
fn a_form_for_the_secrets_of_devins_cloud_is_refused_without_asking_anyone() {
    for way in BOTH {
        let mut host = Host::started(way, &[], json!({"policy": all_to_host()}));
        assert_eq!(host.turn("cloud setup"), "finished");
        assert!(host.told.iter().all(|told| told["method"] != "request"), "{way:?}");
        assert!(words(&host.told).contains("this form is not offered"), "{way:?}: {}", words(&host.told));
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{way:?}");
    }
}

#[test]
fn a_way_into_bypass_is_neither_the_hosts_nor_cadenzas_to_choose() {
    let mut host = Host::started(Way::Headless, &[], json!({"policy": all_to_host()}));
    host.call("prompt", json!({"text": "leave plan"}));
    let asked = host.told("request", json!({"kind": "permission", "to": "host"}));
    let ids: Vec<_> = asked["options"].as_array().unwrap().iter().map(|option| &option["id"]).collect();
    assert_eq!(ids, ["plan_normal", "no"]);
    let answer = |option: &str| json!({"request": asked["request"], "option": option});
    assert_eq!(host.refused("answer", answer("plan_bypass")), "invalid");
    assert_eq!(host.call("answer", answer("plan_normal")), json!({}));
    host.told("turn", json!({"ending": "finished"}));
    assert!(words(&host.told).contains(r#"Chose "plan_normal""#), "{}", words(&host.told));
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);

    // Nobody answers in time, or nobody is to be asked: the answer is no.
    for requests in [json!({"permissions": "host", "timeout": 1}), json!({"permissions": "refuse"})] {
        let mut host = Host::started(Way::Headless, &[], json!({"policy": {"requests": requests}}));
        assert_eq!(host.turn("leave plan"), "finished");
        assert!(words(&host.told).contains(r#"Chose "no""#), "{requests}: {}", words(&host.told));
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0);
    }
}

#[test]
fn an_agent_that_tries_its_model_again_is_heard_and_the_prompt_goes_to_it_once() {
    let wire = Wire::of("retrying");
    let mut host = Host::started(Way::Headless, &["--log", wire.path()], json!({}));
    assert_eq!(host.turn("retrying"), "finished");
    let notices: Vec<_> = host.told.iter().filter(|told| told["method"] == "notice").collect();
    assert_eq!(notices.len(), 1, "{:#?}", host.told);
    let notice = &notices[0]["params"];
    assert_eq!([&notice["level"], &notice["text"]], ["warning", "Trying the model again: HTTP 429"]);
    assert_eq!(words(&host.told), "Done.");
    assert_eq!(wire.prompts().len(), 1);
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
}

#[test]
fn an_mcp_form_in_a_method_of_the_agents_own_is_a_form_like_any_other() {
    for way in BOTH {
        let mut host = Host::started(way, &[], json!({"policy": all_to_host()}));

        // Accept with typed fields (enum, integer, boolean).
        host.call("prompt", json!({"text": "mcp elicit"}));
        let asked = host.told("request", json!({"kind": "form", "to": "host"}));
        assert_eq!(asked["session"], "sess/root:1");
        assert_eq!(asked["message"], "Deploy settings");
        let answer = |content: Value| json!({"request": asked["request"], "content": content});
        assert_eq!(host.refused("answer", answer(json!({"env": "staging"}))), "invalid");
        assert_eq!(host.call("answer", answer(json!({"env": "prod", "replicas": 3, "confirm": true}))), json!({}));
        host.told("request_closed", json!({"request": asked["request"], "by": "host", "outcome": "answered"}));
        host.told("turn", json!({"ending": "finished"}));
        let expected = r#"{"outcome":"accept","content":{"confirm":true,"env":"prod","replicas":3}}"#;
        assert!(words(&host.told).contains(expected), "{way:?}: {}", words(&host.told));

        // Declined.
        let before = host.told.len();
        host.call("prompt", json!({"text": "mcp elicit"}));
        let asked = host.told("request", json!({"kind": "form", "to": "host"}));
        assert_eq!(host.call("answer", json!({"request": asked["request"]})), json!({}));
        host.told("request_closed", json!({"request": asked["request"], "by": "host", "outcome": "declined"}));
        host.told("turn", json!({"ending": "finished"}));
        assert!(words(&host.told[before..]).contains(r#"{"outcome":"decline"}"#), "{way:?}");

        // Stopped with the turn.
        let before = host.told.len();
        host.call("prompt", json!({"text": "mcp elicit cancel"}));
        let asked = host.told("request", json!({"kind": "form", "to": "host"}));
        assert_eq!(host.call("cancel", json!({})), json!({}));
        host.told("request_closed", json!({"request": asked["request"], "by": "host", "outcome": "cancelled"}));
        host.told("turn", json!({"ending": "cancelled"}));
        assert!(words(&host.told[before..]).contains(r#"{"outcome":"cancel"}"#), "{way:?}");

        // URL mode is rejected without asking anyone.
        let before = host.told.len();
        assert_eq!(host.turn("mcp elicit url"), "finished");
        assert!(host.told[before..].iter().all(|told| told["method"] != "request"), "{way:?}");
        assert!(words(&host.told[before..]).contains("-32602"), "{way:?}: {}", words(&host.told[before..]));

        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{way:?}");

        // With forms refused, nobody is asked and the agent gets -32602.
        let mut host = Host::started(way, &[], json!({"policy": {"requests": {"forms": "refuse"}}}));
        assert_eq!(host.turn("mcp elicit"), "finished");
        assert!(host.told.iter().all(|told| told["method"] != "request"), "{way:?}");
        assert!(words(&host.told).contains("-32602"), "{way:?}: {}", words(&host.told));
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{way:?}");
    }

    // Timeout declines it cleanly.
    let mut policy = all_to_host();
    policy["requests"]["timeout"] = json!(1);
    let mut host = Host::started(Way::Headless, &[], json!({"policy": policy}));
    host.call("prompt", json!({"text": "mcp elicit"}));
    host.told("request", json!({"kind": "form", "to": "host"}));
    host.told("turn", json!({"ending": "finished"}));
    assert_eq!(closed(&host), ["timeout", "declined"]);
    assert!(words(&host.told).contains(r#"{"outcome":"decline"}"#));
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
}

#[test]
fn an_interaction_that_the_agent_resolves_closes_once_and_rejects_late_answers() {
    for (prompt, content) in
        [("own question resolve", json!({"question_0": "Staging"})), ("mcp elicit resolve", json!({"env": "prod"}))]
    {
        for way in BOTH {
            let mut host = Host::started(way, &[], json!({"policy": all_to_host()}));
            host.call("prompt", json!({"text": prompt}));
            let asked = host.told("request", json!({"kind": "form", "to": "host"}));
            let closed_event = host
                .told("request_closed", json!({"request": asked["request"], "by": "agent", "outcome": "cancelled"}));
            assert_eq!(closed_event["request"], asked["request"]);
            host.told("turn", json!({"ending": "finished"}));
            // Duplicate `interaction_resolved` notifications still close the request only once.
            let closes: Vec<_> = host
                .told
                .iter()
                .filter(|it| it["method"] == "request_closed" && it["params"]["request"] == asked["request"])
                .collect();
            assert_eq!(closes.len(), 1, "{prompt} {way:?}: {closes:?}");
            // Any answer after the agent withdrew gets `closed`.
            assert_eq!(
                host.refused("answer", json!({"request": asked["request"], "content": content})),
                "closed",
                "{prompt} {way:?}"
            );
            assert!(words(&host.told).contains("Resolved:"), "{prompt} {way:?}");
            host.call("close", json!({}));
            assert_eq!(host.ended().0, 0, "{prompt} {way:?}");
        }
    }
}

#[test]
fn xai_subagents_appear_with_title_tools_start_and_end_during_turn_and_on_resume() {
    let mut host = Host::started(Way::Headless, &[], json!({}));
    assert_eq!(host.turn("xai subagents"), "finished");
    let subagents: Vec<_> =
        host.told.iter().filter(|it| it["method"] == "subagent").map(|it| it["params"].clone()).collect();
    assert_eq!(
        subagents,
        vec![
            json!({"session": "sess/root:1", "subagent": "xai:1", "title": "Check drawings", "doing": "working", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "xai:1", "doing": "finished", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "xai:2", "title": "Failing helper", "doing": "working", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "xai:2", "doing": "failed", "why": "API error", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "xai:3", "title": "Cancelled helper", "doing": "working", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "xai:3", "doing": "cancelled", "turn": 1}),
        ]
    );
    let sub_tool = host.told.iter().find(|it| it["method"] == "tool" && it["params"]["session"] == "xai:1").unwrap();
    assert_eq!(sub_tool["params"]["title"], "host__draw");
    let sub_msg = host.told.iter().find(|it| it["method"] == "message" && it["params"]["session"] == "xai:1").unwrap();
    assert_eq!(sub_msg["params"]["text"], "Drawing ok.");
    // State right after turn end has root done, agent-1 done, agent-2 error, and agent-3 cleared.
    let state = host.told("state", json!({}));
    let records = state["records"].as_array().unwrap();
    assert!(
        records.iter().all(|r| r["state"] != "working"),
        "no finished or cancelled subagent stays working: {records:?}"
    );
    assert_eq!(records.len(), 3, "root + completed + failed; cancelled is gone: {records:?}");
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);

    // Resume replays `_x.ai/session/update` with history: true and leaves no active subagent.
    let mut resumed = Host::started(Way::Headless, &[], json!({"session": {"id": "xai-earlier"}}));
    let subagents: Vec<_> =
        resumed.told.iter().filter(|it| it["method"] == "subagent").map(|it| it["params"].clone()).collect();
    assert_eq!(
        subagents,
        vec![
            json!({"session": "xai-earlier", "subagent": "xai:old", "title": "Check drawings", "doing": "working", "history": true}),
            json!({"session": "xai-earlier", "subagent": "xai:old", "doing": "finished", "history": true}),
        ]
    );
    let sub_tool =
        resumed.told.iter().find(|it| it["method"] == "tool" && it["params"]["session"] == "xai:old").unwrap();
    assert_eq!((&sub_tool["params"]["title"], &sub_tool["params"]["history"]), (&json!("host__draw"), &json!(true)));
    let sub_msg =
        resumed.told.iter().find(|it| it["method"] == "message" && it["params"]["session"] == "xai:old").unwrap();
    assert_eq!((&sub_msg["params"]["text"], &sub_msg["params"]["history"]), (&json!("Looks right."), &json!(true)));
    let records =
        resumed.told.iter().rfind(|it| it["method"] == "state").unwrap()["params"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "only root idle on resume: {records:?}");
    resumed.call("close", json!({}));
    assert_eq!(resumed.ended().0, 0);
}

#[test]
fn grok_appended_prompt_goes_in_rules_and_stays_with_the_session_on_resume() {
    let append = |text: &str, need: &str| json!({"system_prompt": {"mode": "append", "text": text, "need": need}});
    let override_ = |text: &str, need: &str| json!({"system_prompt": {"mode": "override", "text": text, "need": need}});
    let nothing = json!({});
    let appends = json!({"systemPrompt": {}});

    // New Grok 2.0.25 session with append sends _meta.rules and reports profile.
    let first = Tried::of("grok", ["", "2.0.25"], &nothing, &[], &append("Be brief", "required"), &[]);
    assert_eq!((first.source("system_prompt"), first.told("Be brief")), ("profile", vec!["meta"]));
    assert_eq!(first.opens()[0]["params"]["_meta"], json!({"rules": "Be brief"}));
    let fp = first.begun["fingerprint"].clone();

    // Resume with matching fingerprint keeps profile.
    let same = Tried::with(
        "grok",
        ["", "2.0.25"],
        &json!({"loadSession": true}),
        &[],
        &append("Be brief", "required"),
        Some(&json!({"id": "calm-otter", "fingerprint": fp})),
        &[],
    );
    assert_eq!((same.source("session"), same.source("system_prompt")), ("given", "profile"));

    // Resume with another policy's fingerprint or without a fingerprint reports system_prompt as none
    // because Grok keeps the rules the session was created with.
    for session in [
        json!({"id": "calm-otter", "fingerprint": "0123456789abcdef", "need": "preferred"}),
        json!({"id": "calm-otter", "need": "preferred"}),
    ] {
        let required = Tried::with(
            "grok",
            ["", "2.0.25"],
            &json!({"loadSession": true}),
            &[],
            &append("Other", "required"),
            Some(&session),
            &[],
        );
        assert_eq!((required.source("system_prompt"), required.opens().len()), ("unmet", 0), "{session}");

        let preferred = Tried::with(
            "grok",
            ["", "2.0.25"],
            &json!({"loadSession": true}),
            &[],
            &append("Other", "preferred"),
            Some(&session),
            &[],
        );
        assert_eq!((preferred.source("session"), preferred.source("system_prompt")), ("none", "none"), "{session}");
        let detail = preferred.begun["applied"]
            .as_array()
            .unwrap()
            .iter()
            .find(|it| it["requirement"] == "system_prompt")
            .unwrap()["detail"]
            .as_str()
            .unwrap();
        assert!(detail.contains("goes on with the one that the session was made with"), "{detail}");
    }

    // Moving from append to override still applies systemPromptOverride on resume.
    let to_override = Tried::with(
        "grok",
        ["", "2.0.25"],
        &json!({"loadSession": true}),
        &[],
        &override_("New override", "preferred"),
        Some(&json!({"id": "calm-otter", "fingerprint": fp, "need": "preferred"})),
        &[],
    );
    assert_eq!((to_override.source("session"), to_override.source("system_prompt")), ("none", "profile"));
    assert_eq!(to_override.opens()[0]["params"]["_meta"], json!({"systemPromptOverride": "New override"}));

    // Newer Grok without ACP reports expected on new session, and ACP systemPrompt wins over _meta.rules.
    let newer = Tried::of("grok", ["", "2.1.0"], &nothing, &[], &append("Be brief", "required"), &[]);
    assert_eq!((newer.source("system_prompt"), newer.told("Be brief")), ("expected", vec!["meta"]));
    let by_acp = Tried::of("grok", ["", "2.1.0"], &appends, &[], &append("Be brief", "required"), &[]);
    assert_eq!((by_acp.source("system_prompt"), by_acp.told("Be brief")), ("agent", vec!["protocol"]));
    assert_eq!(by_acp.opens()[0]["params"].get("_meta"), None);
}

/// How the only request there was came to its end: who closed it, and to what.
#[track_caller]
fn closed(host: &Host) -> [&str; 2] {
    let closed: Vec<_> = host.told.iter().filter(|told| told["method"] == "request_closed").collect();
    assert_eq!(closed.len(), 1, "{closed:?}");
    ["by", "outcome"].map(|key| closed[0]["params"][key].as_str().unwrap())
}

#[test]
fn a_request_that_nobody_answers_in_time_is_refused_once() {
    let mut policy = all_to_host();
    policy["requests"]["timeout"] = json!(1);
    let wait_too_long = |way: Way, prompt: &str, outcome: &str, said: &str, ending: &str| {
        let mut host = Host::started(way, &[], json!({"policy": policy}));
        host.call("prompt", json!({"text": prompt}));
        let asked = host.told("request", json!({"to": "host"}));
        assert_eq!(host.told("turn", json!({"state": "ended"}))["ending"], ending, "{prompt} {way:?}");
        assert_eq!(host.refused("answer", json!({"request": asked["request"]})), "closed", "{prompt} {way:?}");
        assert_eq!(closed(&host), ["timeout", outcome], "{prompt} {way:?}");
        assert!(words(&host.told).contains(said), "{prompt} {way:?}");
    };
    let answer_at = |after: Duration| {
        let mut host = Host::started(Way::Headless, &[], json!({"policy": policy}));
        host.call("prompt", json!({"text": "permit"}));
        let asked = host.told("request", json!({}));
        std::thread::sleep(after);
        let answered = host.call("answer", json!({"request": asked["request"], "option": "yes"}));
        host.told("turn", json!({"ending": "finished"}));
        let is_in_time = answered == json!({});
        assert!(is_in_time || answered["data"]["reason"] == "closed", "{answered}");
        let (expected, chosen) = if is_in_time { (["host", "allowed"], "yes") } else { (["timeout", "refused"], "no") };
        std::thread::sleep(Duration::from_millis(1200).saturating_sub(after));
        assert_eq!(host.call("find", json!({"key": "none"})), json!({"state": "unknown"}));
        assert_eq!((closed(&host), &*words(&host.told)), (expected, &*format!("Chose \"{chosen}\"")), "{after:?}");
    };
    std::thread::scope(|scope| {
        let (wait_too_long, answer_at) = (&wait_too_long, &answer_at);
        for way in BOTH {
            scope.spawn(move || wait_too_long(way, "permit", "refused", r#"Chose "no""#, "finished"));
            scope.spawn(move || wait_too_long(way, "permit or never", "cancelled", "", "cancelled"));
            scope.spawn(move || wait_too_long(way, "question", "declined", r#""action":"decline""#, "finished"));
        }
        // Long before, and as the time is just up.
        for after in [0, 994, 996, 998, 1000, 1002] {
            scope.spawn(move || answer_at(Duration::from_millis(after)));
        }
    });
}

#[test]
fn a_session_that_nobody_signs_in_for_in_time_does_not_begin() {
    let policy = json!({"requests": {"sign_in": "host", "timeout": 1}});
    let agent = json!({"command": fake_agent(), "args": ["--auth"]});
    let params = json!({"protocol": 1, "agent": agent, "cwd": folder(), "policy": policy});
    let start = json!({"jsonrpc": "2.0", "id": "start", "method": "start", "params": params}).to_string();
    for way in BOTH {
        let mut host = Host::begin(way);
        host.write(&start);
        let answer = loop {
            let said = host.next().expect("it is answered");
            if said["id"] == "start" {
                break said;
            }
            host.told.push(said);
        };
        assert_eq!((closed(&host), &answer["error"]["data"]["reason"]), (["timeout", "declined"], &json!("failed")));
        assert_eq!(answer["error"]["message"], "Authentication required");
        let (code, told) = host.ended();
        assert_eq!((code, &told.last().unwrap()["method"]), (1, &json!("ended")), "{way:?}");
    }
}

#[test]
fn a_prompt_with_a_key_is_sent_once_and_what_came_of_it_is_told() {
    let folder = std::env::temp_dir().join(format!("cadenza-keys-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "BEFORE").unwrap();
    let wire = Wire::of("keys");
    let takes = r#"{"promptCapabilities": {"embeddedContext": true}}"#;
    let mut host = Host::begin(Way::Headless);
    host.start(&["--log", wire.path(), "--capabilities", takes], json!({"cwd": folder}));
    let hello = json!({"text": "hello", "key": "a"});
    assert_eq!(host.refused("prompt", hello.clone()), "held");
    assert_eq!(host.call("find", json!({"key": "a"})), json!({"state": "unknown"}), "it was not taken");
    host.call("release", json!({}));

    let wait = json!({"text": "wait", "key": "w"});
    let turn = host.call("prompt", wait.clone())["turn"].clone();
    let under_way = json!({"turn": turn, "state": "began"});
    assert_eq!(host.call("prompt", wait.clone()), under_way);
    assert_eq!(host.call("find", json!({"key": "w"})), under_way);
    assert_eq!(host.refused("prompt", hello.clone()), "busy");
    assert_eq!(host.call("find", json!({"key": "a"})), json!({"state": "unknown"}), "busy takes nothing");
    host.told("tool", json!({"title": "sleep"}));
    host.call("cancel", json!({}));
    host.told("turn", json!({"state": "ended"}));
    let ended = json!({"turn": turn, "state": "ended", "ending": "cancelled"});
    assert_eq!([host.call("prompt", wait), host.call("find", json!({"key": "w"}))], [ended.clone(), ended]);

    // The same words are another prompt under another key, and with none.
    let mut turns = vec![host.call("prompt", hello.clone())["turn"].as_u64()];
    host.told("turn", json!({"state": "ended"}));
    for again in [json!({"text": "hello", "key": "b"}), json!({"text": "hello"}), json!({"text": "hello"})] {
        turns.push(host.call("prompt", again)["turn"].as_u64());
        host.told("turn", json!({"state": "ended"}));
    }
    assert!(turns.is_sorted_by(|one, next| one < next), "{turns:?}");

    // A file is known by its path. What is in it may be the agent's work by now.
    let with_file = |field: &str| json!({"text": "Look", "key": field, field: ["a.txt"]});
    for field in ["files", "embed"] {
        let missing = json!({"text": "Look", "key": field, field: ["none.txt"]});
        assert_eq!(host.refused("prompt", missing), "invalid");
        let turn = host.call("prompt", with_file(field))["turn"].clone();
        host.told("turn", json!({"turn": turn, "state": "ended"}));
        std::fs::write(folder.join("a.txt"), "AFTER").unwrap();
        let ended = json!({"turn": turn, "state": "ended", "ending": "finished"});
        assert_eq!(host.call("prompt", with_file(field)), ended, "{field}");
    }
    let mut other = with_file("files");
    other["embed"] = json!(["a.txt"]);
    for conflict in [json!({"text": "bye", "key": "a"}), json!({"text": "Look", "key": "embed"}), other] {
        assert_eq!(host.refused("prompt", conflict), "conflict");
    }
    assert_eq!(wire.prompts().len(), 7, "{:?}", wire.prompts());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_host_that_comes_back_learns_what_became_of_its_prompt_and_it_is_not_sent_again() {
    for way in [Way::HeadlessAt, Way::Beside] {
        let wire = Wire::of(&format!("back-{way:?}"));
        let policy = json!({"policy": {"requests": {"permissions": "host"}, "on_disconnect": {"wait": 20}}});
        let mut host = Host::started(way, &["--log", wire.path()], policy);
        let session = json!("sess/root:1");

        // It is gone before it hears that its prompt was taken, and the agent asks when it is not there.
        let permit = json!({"text": "permit late", "key": "a"});
        host.write(&json!({"jsonrpc": "2.0", "id": 9, "method": "prompt", "params": permit}).to_string());
        host.leave();
        std::thread::sleep(Duration::from_millis(700));
        host.listen();
        let back = host.told("reconnected", json!({}));
        assert_eq!((&back["session"], &back["requests"][0]["tool"]["title"]), (&session, &json!("cargo publish")));
        assert!(back["applied"].is_array() && back["settings"].is_array(), "all that `start` was answered with");
        host.told("state", json!({}));
        let turn = json!({"turn": back["turn"], "state": "began"});
        assert_eq!([host.call("prompt", permit.clone()), host.call("find", json!({"key": "a"}))], [turn.clone(), turn]);
        host.call("answer", json!({"request": back["requests"][0]["request"], "option": "yes"}));
        host.told("message", json!({"text": r#"Chose "yes""#}));
        host.told("turn", json!({"turn": back["turn"], "ending": "finished"}));

        // Nothing more is asked of the agent until the host lets it.
        assert_eq!(host.refused("prompt", json!({"text": "hello", "key": "b"})), "held");
        host.call("release", json!({}));
        let begun = host.call("prompt", json!({"text": "hello", "key": "b"}))["turn"].clone();
        host.told("turn", json!({"turn": begun, "state": "ended"}));

        // Away and back once more, with nothing under way.
        host.leave();
        host.listen();
        let back = host.told("reconnected", json!({}));
        assert_eq!((&back["turn"], &back["requests"]), (&json!(null), &json!([])));
        let ended = json!({"turn": begun, "state": "ended", "ending": "finished"});
        assert_eq!(host.call("prompt", json!({"text": "hello", "key": "b"})), ended);
        assert_eq!(wire.prompts().len(), 2, "{way:?}");
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{way:?}");
    }
}

#[test]
fn a_host_that_does_not_come_back_leaves_nothing_behind() {
    for way in [Way::HeadlessAt, Way::Beside] {
        let wire = Wire::of(&format!("not-back-{way:?}"));
        let policy = json!({"policy": {"requests": {"permissions": "host"}, "on_disconnect": {"wait": 1}}});
        let mut host = Host::started(way, &["--log", wire.path()], policy);
        host.call("prompt", json!({"text": "permit"}));
        host.told("request", json!({}));
        host.leave();
        let left = Instant::now();
        assert_eq!(host.ended().0, 0, "{way:?}");
        assert!(left.elapsed() >= Duration::from_secs(1), "it waits as long as it is to");
        assert_eq!((wire.prompts().len(), is_running(wire.path())), (1, false), "{way:?}");
    }

    // One that can be reached and says nothing is not back.
    let policy = json!({"policy": {"on_disconnect": {"wait": 1}}});
    let mut host = Host::started(Way::HeadlessAt, &[], policy.clone());
    host.leave();
    host.listen();
    let (code, told) = host.ended();
    let told: Vec<_> = told.iter().filter_map(|told| told["method"].as_str()).collect();
    assert_eq!((code, told), (0, vec!["reconnected", "state", "ended"]));

    // Without a socket there is nowhere to come back to.
    let mut host = Host::begin(Way::Headless);
    let refused = host.start(&[], policy);
    assert_eq!(refused["data"]["reason"], "invalid", "{refused}");
    let why = refused["message"].as_str().unwrap();
    assert!(why.contains("given to --host") && !why.contains("whole path"), "{refused}");
    assert_eq!(host.ended().0, 2);
}

#[test]
fn a_client_that_is_started_anew_says_that_it_does_not_know_a_prompt() {
    let [before, after] = ["before", "after"].map(|name| Wire::of(&format!("anew-{name}")));
    let session = json!({"session": {"id": "calm-otter"}});
    let mut host = Host::started(Way::Headless, &["--log", before.path()], session.clone());
    let prompt = json!({"text": "Thanks", "key": "a"});
    host.write(&json!({"jsonrpc": "2.0", "id": 9, "method": "prompt", "params": prompt}).to_string());
    // Only then is it sure that the prompt got there.
    host.told("message", json!({"by": "agent", "text": "You said after a while: Thanks"}));
    let Program::Headless(Process(client)) = &mut host.program else { panic!("it has no terminal") };
    client.kill().unwrap();
    host.leave();

    let mut host = Host::started(Way::Headless, &["--log", after.path()], session);
    assert_eq!(host.call("find", json!({"key": "a"})), json!({"state": "unknown"}));
    assert_eq!((before.prompts().len(), after.prompts().len()), (1, 0), "to ask for it sends nothing");
    // What the agent has kept of the session is what there is to go by.
    let said = |told: &&Value| told["params"]["by"] == "person" && told["params"]["history"] == true;
    assert!(host.told.iter().filter(said).any(|told| told["params"]["text"] == "Thanks"));
}

#[test]
fn tools_are_not_approved_while_the_host_is_away() {
    let policy = json!({"approve": {"tools": {"docs": ["read"]}}, "on_disconnect": {"wait": 20},
        "requests": {"permissions": "host"}});
    let args = [&CLAUDE[..], &["--capabilities", "{}"]].concat();
    let (mut host, _, config) = with_docs_at(Way::HeadlessAt, "claude", &args, &policy);
    let accept = json!({"accept": ["servers"]});
    host.call("release", accept.clone());
    let read = json!({"call": claudes("mcp__docs__read"), "after": 400});
    assert_eq!(asked_for(&mut host, read.clone()).0["to"], "approve");

    host.call("prompt", json!({"text": format!("ask {read}")}));
    host.leave();
    std::thread::sleep(Duration::from_millis(700));
    host.listen();
    let back = host.told("reconnected", json!({}));
    let asked = &back["requests"][0];
    assert_eq!((&asked["to"], &asked["tool"]["name"]), (&json!("host"), &json!("read")), "it waits for the host");
    host.call("answer", json!({"request": asked["request"], "option": "1 reject_once"}));
    host.told("turn", json!({"state": "ended"}));
    host.call("release", accept);
    assert_eq!(asked_for(&mut host, read).0["to"], "approve", "the host is back, and has let it go on");
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn once_the_host_is_gone_nothing_is_left_behind() {
    for (at, way) in BOTH.into_iter().flat_map(|way| ["idle", "wait", "permit"].map(|at| (at, way))) {
        let wire = Wire::of(&format!("gone-{at}-{way:?}"));
        let mut host = Host::started(way, &["--log", wire.path()], json!({"policy": all_to_host()}));
        if at != "idle" {
            host.call("prompt", json!({"text": at}));
            host.told(if at == "wait" { "tool" } else { "request" }, json!({}));
        }
        let said = wire.prompts().len();
        host.leave();
        let (code, _) = host.ended();
        assert_eq!((code, wire.prompts().len()), (0, said), "{at} {way:?}");
        assert!(!is_running(wire.path()), "{at} {way:?}");
    }
}

/// Whether anything runs that has `argument` in its command.
fn is_running(argument: &str) -> bool {
    let all = Command::new("ps").args(["-A", "-ww", "-o", "command"]).output().unwrap().stdout;
    String::from_utf8_lossy(&all).contains(argument)
}

#[test]
fn the_person_goes_on_without_the_host_where_it_says_so() {
    let mut policy = all_to_host();
    policy["on_disconnect"] = json!("refuse");
    for (prompt, answered) in [("permit", true), ("permit or never", false)] {
        let mut host = Host::started(Way::Beside, &[], json!({"policy": policy}));
        host.call("prompt", json!({"text": prompt}));
        host.told("request", json!({}));
        host.terminal().wait_root("blocked permission cargo publish");
        host.leave();
        let Program::Beside(mut terminal) = host.program else { panic!("there is a terminal") };
        terminal.wait_root(if answered { r#"done Chose "no""# } else { "idle" });
        terminal.press(&format!("hello{ENTER}"));
        terminal.wait_screen("You said: hello");
        terminal.wait("no other answer", |held| held.shows("Chose") == answered);
        assert_eq!(terminal.leave().0, 0);
    }
}

#[test]
fn work_stops_when_a_setting_does_not_stay_as_it_has_to() {
    for (way, need) in BOTH.into_iter().flat_map(|way| ["required", "preferred"].map(|need| (way, need))) {
        let locked = json!({"policy": {"model": {"value": "fake-1", "locked": true, "need": need}}});
        let mut host = Host::started(way, &[], locked);
        host.call("prompt", json!({"text": "take another model"}));
        let drift = host.told("drift", json!({"requirement": "model", "wanted": "fake-1", "found": "fake-2-mini"}));
        assert_eq!(drift["held"], need == "required");
        if need == "preferred" {
            host.call("cancel", json!({}));
            host.told("turn", json!({"ending": "cancelled"}));
            assert_eq!(host.turn("hello"), "finished");
            continue;
        }
        host.told("turn", json!({"ending": "cancelled"}));
        assert_eq!(host.refused("prompt", json!({"text": "hello"})), "held");
        assert_eq!(host.refused("release", json!({})), "unmet");
        host.call("set", json!({"setting": "model", "value": "fake-1"}));
        assert_eq!((host.call("release", json!({})), host.turn("hello")), (json!({}), "finished".to_owned()));
    }
}

#[test]
fn a_session_of_before_is_gone_on_with_under_the_policy_it_was_made_under() {
    let policy = json!({"system_prompt": {"mode": "append", "text": "Be brief"}});
    let can = r#"{"loadSession": true, "sessionCapabilities": {"systemPrompt": {}}}"#;
    let args = ["--capabilities", can];
    let mut first = Host::begin(Way::Headless);
    let fingerprint = first.start(&args, json!({"policy": policy}))["fingerprint"].clone();
    for (fingerprint, is_met) in [(fingerprint, true), (json!("0123456789abcdef"), false), (Value::Null, false)] {
        let mut host = Host::begin(Way::Headless);
        let session = json!({"id": "calm-otter", "fingerprint": fingerprint});
        let answer = host.start(&args, json!({"policy": policy, "session": session}));
        if !is_met {
            assert_eq!(answer["data"]["unmet"][0]["requirement"], "session", "{answer}");
            continue;
        }
        let history = host.told("message", json!({"by": "agent"}));
        assert_eq!((&history["text"], &history["history"]), (&json!("It is **mended**."), &json!(true)));
        assert_eq!(host.refused("release", json!({})), "unmet");
        assert_eq!(host.call("release", json!({"accept": ["session"]})), json!({}));
        assert_eq!(host.turn("Go on"), "finished");
        assert_eq!(host.told.last().unwrap()["params"]["history"], Value::Null);
    }
}

#[test]
fn a_session_that_goes_from_one_policy_to_another_is_not_said_to_be_under_the_new_one() {
    let told = |text| json!({"system_prompt": {"mode": "append", "text": text, "need": "preferred"}});
    let args = ["--capabilities", r#"{"loadSession": true, "sessionCapabilities": {"systemPrompt": {}}}"#];
    let made_under =
        |policy: Value| Host::begin(Way::Headless).start(&args, json!({"policy": policy}))["fingerprint"].clone();
    let kept = json!([["session", "none"], ["system_prompt", "none"]]);
    for (before, after, applied) in [
        (json!({}), told("Be brief"), &kept),
        (told("Be brief"), told("Be kind"), &kept),
        (told("Be brief"), json!({}), &json!([["session", "none"]])),
        (json!({}), json!({}), &json!([])),
    ] {
        let session = json!({"id": "calm-otter", "fingerprint": made_under(before), "need": "preferred"});
        let report = Host::begin(Way::Headless).start(&args, json!({"policy": after, "session": session}));
        let parts = report["applied"].as_array().unwrap().iter().map(|it| json!([it["requirement"], it["source"]]));
        assert_eq!(&Value::Array(parts.collect()), applied, "{report}");
    }
}

#[test]
fn the_mode_of_a_session_of_before_is_told_and_set_before_it_is_let_go_on() {
    let cases = [(json!(null), Some("default")), (json!("plan"), Some("plan")), (json!("ask"), None)];
    for (way, (asked, found)) in BOTH.into_iter().flat_map(|way| cases.clone().map(|case| (way, case))) {
        let wire = Wire::of(&format!("mode-{way:?}-{asked}"));
        let mut host = Host::begin(way);
        let policy = match asked.is_null() {
            true => json!({}),
            false => json!({"mode": {"value": asked, "locked": true}}),
        };
        let more = json!({"policy": policy, "session": {"id": "calm-otter"}});
        let begun = host.start(&["--modes", "--log", wire.path()], more);
        let Some(found) = found else {
            assert_eq!(begun["data"]["unmet"][0]["requirement"], "mode", "{begun}");
            assert_eq!(wire.prompts().len(), 0);
            continue;
        };
        let mode = begun["settings"].as_array().unwrap().iter().find(|setting| setting["about"] == "mode");
        assert_eq!(mode.map(|mode| &mode["value"]), Some(&json!(found)), "{begun}");
        assert_eq!(host.refused("prompt", json!({"text": "hello"})), "held");
        host.call("release", json!({}));
        assert_eq!((host.turn("hello"), wire.prompts().len()), ("finished".to_owned(), 1));
    }
}

#[test]
fn a_server_of_the_host_is_not_taken_to_work_until_the_host_says_so() {
    let wire = Wire::of("given");
    let mut host = Host::begin(Way::Headless);
    let servers = json!({"host": {"command": "sh", "args": ["-c", "exit 1"], "env": {"KEY": "a"}}});
    let begun = host.start(&["--log", wire.path()], json!({"servers": servers}));
    assert_eq!(
        (&begun["applied"][0]["requirement"], &begun["applied"][0]["source"]),
        (&json!("servers"), &json!("given"))
    );
    let unmet = host.call("release", json!({}));
    assert_eq!(unmet["data"]["unmet"][0]["requirement"], "servers");
    assert_eq!(host.refused("prompt", json!({"text": "servers"})), "held");
    assert_eq!(host.refused("release", json!({"accept": ["server"]})), "invalid");
    host.call("release", json!({"accept": ["servers"]}));
    assert_eq!((host.turn("servers"), wire.prompts().len()), ("finished".to_owned(), 1));
    assert!(words(&host.told).contains("bin/sh"), "the whole path of it");
}

#[test]
fn a_host_server_that_failed_during_start_or_while_held_cannot_be_accepted() {
    let servers = json!({"host": {"command": "/usr/bin/true"}});
    let failure =
        json!({"requirement": "servers", "source": "none", "need": "required", "detail": "host: Command not found"});
    for (at, way) in [("--server-on-open", Way::Headless), ("--server-on-set", Way::Beside)] {
        let mut host = Host::begin(way);
        let start = host.start(&["--named", CODEX, at, "host"], json!({"servers": servers}));
        let error = if at == "--server-on-open" {
            start
        } else {
            assert_eq!(start["applied"][0]["source"], "given");
            host.call("set", json!({"setting": "model", "value": "fake-2-mini"}));
            host.terminal().wait_screen("Command not found");
            host.call("release", json!({"accept": ["servers"]}))
        };
        let notice = host.told("server", json!({"server": "host", "state": "failed", "why": "Command not found"}));
        assert!(notice["history"].is_null());
        assert_eq!(error["data"]["reason"], "unmet");
        assert_eq!(error["data"]["unmet"], json!([failure]));
        if at == "--server-on-open" {
            assert_eq!(host.ended().0, 1);
        } else {
            assert_eq!(host.refused("prompt", json!({"text": "hello"})), "held");
            host.call("close", json!({}));
        }
    }
}

#[test]
fn only_a_failure_from_codex_for_a_server_of_the_host_changes_the_requirement() {
    let servers = json!({"host": {"command": "/usr/bin/true"}});
    for (name, server) in [(CODEX, "personal"), (CLAUDE[1], "host")] {
        let mut host = Host::begin(Way::Headless);
        let start = host.start(&["--named", name, "--server-on-open", server], json!({"servers": servers}));
        assert_eq!(start["applied"][0]["source"], "given", "{start}");
        if name == CODEX {
            host.told("server", json!({"server": "personal", "state": "failed"}));
        } else {
            host.told("tool", json!({"status": "failed"}));
        }
        assert_eq!(host.call("release", json!({"accept": ["servers"]})), json!({}));
        host.call("close", json!({}));
    }
}

#[test]
fn a_failed_inherited_server_loses_approval_even_without_servers_from_the_host() {
    let args = ["--named", CODEX, "--version", "2.18.0"];
    let policy = json!({"approve": {"tools": {"docs": ["read"]}}, "requests": {"permissions":"refuse"}});
    let docs = json!({"mcpServers": {"docs": {"command": "/usr/bin/true"}}});
    let read = json!({"call": {"_meta": {"is_mcp_tool_call":true}, "rawInput":{"server":"docs","tool":"read"}}});
    for servers in [json!({}), json!({"other":{"command":"/usr/bin/true"}})] {
        let (mut host, config) = known_as("codex", &args);
        std::fs::write(config.join("cadenza/mcp.json"), docs.to_string()).unwrap();
        let start = host.start(&[], json!({"agent":{"name":"codex"},"policy":policy,"servers":servers}));
        assert!(start["session"].is_string(), "{start}");
        let accept = if servers["other"].is_null() { json!(["approve"]) } else { json!(["approve", "servers"]) };
        host.call("release", json!({"accept":accept}));
        assert_eq!(asked_for(&mut host, read.clone()).2, "0 allow_once");
        assert_eq!(host.turn("fail server docs"), "finished");
        assert_eq!(asked_for(&mut host, read.clone()).2, "1 reject_once");
        if !servers["other"].is_null() {
            host.turn("fail server other");
            let unmet = host.call("release", json!({"accept":accept}));
            assert_eq!(unmet["data"]["unmet"][0]["detail"], "other: Command not found", "{unmet}");
        }
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
}

#[test]
fn a_subagents_server_failure_blocks_the_name_everywhere_but_keeps_the_main_report() {
    let args = ["--named", CODEX, "--version", "2.18.0"];
    let policy = json!({"approve":{"tools":{"docs":["read"],"other":["read"]}}, "requests":{"permissions":"refuse"}});
    let (mut host, _, config) = with_docs("codex", &args, &policy);
    let accept = json!({"accept":["servers","approve"]});
    host.call("release", accept.clone());
    assert_eq!(host.turn("child failed server docs"), "finished");
    assert_eq!(each(&host.told, "server", "session"), ["child:1"]);
    assert_eq!(host.call("release", accept), json!({}));
    let call = |server| json!({"_meta":{"is_mcp_tool_call":true}, "rawInput":{"server":server,"tool":"read"}});
    for session in ["child:1", "sess/root:1", "child:2"] {
        assert_eq!(asked_for(&mut host, json!({"session":session,"call":call("docs")})).2, "1 reject_once");
        assert_eq!(asked_for(&mut host, json!({"session":session,"call":call("other")})).2, "0 allow_once");
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn after_release_a_failed_server_loses_approval_and_is_still_failed_on_reconnect() {
    let args = ["--named", CODEX, "--version", "2.18.0"];
    let policy = json!({"approve": {"tools": {"docs": ["read"], "other": ["read"]}},
        "requests": {"permissions": "refuse"}, "on_disconnect": {"wait": 20}});
    let (mut host, _, config) = with_docs_at(Way::HeadlessAt, "codex", &args, &policy);
    let accept = json!({"accept": ["approve", "servers"]});
    assert_eq!(host.call("release", accept.clone()), json!({}));
    let tool = |server: &str| json!({"call": {"_meta": {"is_mcp_tool_call": true}, "rawInput": {"server": server, "tool": "read"}}});
    assert_eq!(asked_for(&mut host, tool("docs")).0["to"], "approve");
    assert_eq!(host.turn("fail server docs"), "finished");
    assert_eq!(each(&host.told, "server", "server"), vec![json!("docs")]);
    assert_eq!(asked_for(&mut host, tool("docs")).0["to"], "refuse");
    assert_eq!(asked_for(&mut host, tool("other")).0["to"], "approve");
    host.leave();
    host.listen();
    let report = host.told("reconnected", json!({}));
    let server = report["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "servers").unwrap();
    assert_eq!(server["source"], "none");
    assert_eq!(server["detail"], "docs: Command not found");
    assert_eq!(host.refused("release", accept), "unmet");
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn a_file_goes_as_a_link_and_whole_only_where_the_host_wants_that() {
    let root = std::env::temp_dir().join(format!("cadenza-files-{}", std::process::id()));
    std::fs::create_dir_all(root.join("project")).unwrap();
    std::fs::create_dir_all(root.join("elsewhere")).unwrap();
    let root = root.canonicalize().unwrap();
    let project = root.join("project");
    let write = |name: &str, data: &[u8]| std::fs::write(project.join(name), data).unwrap();
    write(".qwenignore", b"ignored.txt\n");
    write("unnamed.txt", b"UNNAMED");
    let longest = "a".repeat(64 * 1024);
    let texts = [
        ("plain.txt", "plain.txt", "PLAIN"),
        ("notă #1 100%.txt", "not%C4%83%20%231%20100%25.txt", "NOTĂ"),
        ("ignored.txt", "ignored.txt", "IGNORED"),
        ("../elsewhere/out.txt", "../elsewhere/out.txt", "ELSEWHERE"),
        ("longest.txt", "longest.txt", &*longest),
    ];
    texts.iter().for_each(|(name, _, text)| write(name, text.as_bytes()));
    let others = [
        ("too long.txt", "too%20long.txt", "it is longer than 64 KiB", [&*longest, "a"].concat().into_bytes()),
        ("no text.pdf", "no%20text.pdf", "it is not text in UTF-8", b"%PDF\xff".to_vec()),
        ("zero.bin", "zero.bin", "it is not text in UTF-8", b"a\0b".to_vec()),
    ];
    others.iter().for_each(|(name, _, _, data)| write(name, data));

    let uri = |path: &str| format!("file://{}/{path}", project.to_str().unwrap());
    let link = |(name, path): (&str, &str)| json!({"type": "resource_link", "name": name.rsplit('/').next(), "uri": uri(path)});
    let named = texts.map(|(name, path, _)| (name, path)).into_iter().chain(others.each_ref().map(|it| (it.0, it.1)));
    let named: Vec<_> = named.collect();
    let said = json!({"type": "text", "text": "Look"});
    let links: Vec<_> = std::iter::once(said.clone()).chain(named.iter().copied().map(link)).collect();
    let whole =
        texts.iter().map(|(_, path, text)| json!({"type": "resource", "resource": {"uri": uri(path), "text": text}}));
    let whole: Vec<_> = std::iter::once(said).chain(whole).collect();

    let takes = r#"{"promptCapabilities": {"embeddedContext": true}}"#;
    for (agent, capabilities) in [("qwen-code", takes), ("qwen-code", "{}"), ("another", takes), ("another", "{}")] {
        let wire = Wire::of(&format!("files-{agent}-{}", capabilities.len()));
        let args = ["--log", wire.path(), "--named", agent, "--version", "0.31.0", "--capabilities", capabilities];
        let mut host = Host::begin(Way::Headless);
        let begun = host.start(&args, json!({"cwd": project}));
        let is_taken = capabilities == takes;
        assert_eq!((&begun["takes_embeds"], &begun["loses_links"]), (&json!(is_taken), &json!(agent == "qwen-code")));
        host.call("release", json!({}));

        let mut say = |field: &str, names: &[&str]| {
            let said = host.call("prompt", json!({"text": "Look", field: names}));
            if said["turn"].is_u64() {
                host.told("turn", json!({"state": "ended"}));
            }
            said
        };
        assert!(say("files", &named.iter().map(|(name, _)| *name).collect::<Vec<_>>())["turn"].is_u64());
        assert_eq!(wire.prompts(), [json!(links)], "{agent} {capabilities}");
        let log = std::fs::read_to_string(wire.path()).unwrap();
        for text in texts.map(|(_, _, text)| text).into_iter().chain(["UNNAMED"]) {
            assert!(!log.contains(text), "a link says nothing of what is in the file");
        }

        for (name, _, why, _) in &others {
            let refused = say("embed", &["plain.txt", name]);
            assert_eq!(refused["message"], format!("embed: {name} cannot be read: {why}"));
        }
        let said = say("embed", &texts.map(|(name, _, _)| name));
        if is_taken {
            assert_eq!(wire.prompts(), [json!(links), json!(whole)], "{agent}");
        } else {
            assert_eq!(said["data"]["reason"], "no_embeds");
            assert_eq!(wire.prompts().len(), 1);
        }
        assert!(!std::fs::read_to_string(wire.path()).unwrap().contains("UNNAMED"));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn what_the_person_has_set_up_is_there_only_as_the_policy_has_it() {
    let config = std::env::temp_dir().join(format!("cadenza-config-{}", std::process::id()));
    std::fs::create_dir_all(config.join("cadenza")).unwrap();
    let write = |name: &str, what: Value| std::fs::write(config.join("cadenza").join(name), what.to_string()).unwrap();
    write("agents.json", json!({"agents": {"opencode": {"command": fake_agent()}}}));
    write(
        "mcp.json",
        json!({"mcpServers": {"both": {"command": "/usr/bin/false"}, "own": {"command": "/usr/bin/false"}}}),
    );

    let of_host = r#""both" "/usr/bin/true" [] []"#;
    let with_own = format!(r#""own" "/usr/bin/false" [] [], {of_host}"#);
    for (policy, servers) in [(json!({}), &*with_own), (json!({"inherit": {"need": "preferred"}}), of_host)] {
        let mut host = Host::begin_with(Way::Headless, &[("XDG_CONFIG_HOME", config.to_str().unwrap())]);
        let is_empty = policy != json!({});
        let start = json!({"protocol": 1, "agent": {"name": "opencode"}, "cwd": folder(), "policy": policy,
            "servers": {"both": {"command": "/usr/bin/true"}}});
        let begun = host.call("start", start);
        let parts: Vec<_> = begun["applied"].as_array().unwrap().iter().map(|it| it["requirement"].clone()).collect();
        host.call("release", json!({"accept": parts}));

        host.turn("servers");
        assert_eq!(words(&host.told), format!("Given: {servers}"));

        host.told.clear();
        host.seen = 0;
        host.turn("environment");
        let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
        let empty = environment["OPENCODE_CONFIG_DIR"].as_str().map(PathBuf::from);
        assert_eq!(empty.is_some(), is_empty, "{environment}");
        assert_eq!(environment["OSC7577_TOKEN"], "", "it is for the client alone");
        if let Some(empty) = &empty {
            assert_eq!(std::fs::read_dir(empty).unwrap().count(), 0);
        }
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0);
        assert!(empty.is_none_or(|empty| !empty.exists()), "it stays behind");
    }
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn a_test_that_fails_shows_no_key_of_whoever_runs_it() {
    // The first is named as what an agent is told by, and the fake one says what it has of those.
    let keys = ["OPENCODE_MADE_UP_KEY", "MADE_UP_KEY"];
    if std::env::var_os(keys[0]).is_some() {
        let mut host = Host::started(Way::Headless, &[], json!({}));
        host.turn("environment");
        panic!("{:#?}", host.told);
    }
    let mut fails = Command::new(std::env::current_exe().unwrap());
    fails.args(["--exact", "a_test_that_fails_shows_no_key_of_whoever_runs_it"]);
    let failed = fails.envs(keys.map(|name| (name, "made-up-7f3a"))).output().unwrap();
    let shown = [failed.stdout, failed.stderr].map(|output| String::from_utf8(output).unwrap()).concat();
    assert!(!failed.status.success() && shown.contains("OSC7577_TOKEN"), "it has not come to what it shows");
    assert!(!shown.contains("made-up-7f3a"), "it shows a key");
}

/// A program that drives the agent known as `name`, which is the fake one with `args`, and its folder.
fn known_as(name: &str, args: &[&str]) -> (Host, PathBuf) {
    known_at(Way::Headless, name, args)
}

fn known_at(way: Way, name: &str, args: &[&str]) -> (Host, PathBuf) {
    let config = configured(name, args, json!({}));
    (Host::begin_with(way, &[("XDG_CONFIG_HOME", config.to_str().unwrap())]), config)
}

fn configured(name: &str, args: &[&str], env: Value) -> PathBuf {
    // Two tests at the same time are not to share it.
    let test = std::thread::current().name().unwrap_or(name).to_owned();
    let config = std::env::temp_dir().join(format!("cadenza-config-{test}-{}", std::process::id()));
    std::fs::create_dir_all(config.join("cadenza")).unwrap();
    let agents = json!({"agents": {name: {"command": fake_agent(), "args": args, "env": env}}});
    std::fs::write(config.join("cadenza/agents.json"), agents.to_string()).unwrap();
    config
}

#[test]
fn muse_leaves_the_judge_to_the_user_unless_the_policy_says_how_to_answer() {
    const JUDGE: &str = "MUSE_DISABLE_APPROVAL_JUDGE";
    let ask = json!({"requests":{"permissions":"host"}});
    let approve = json!({"approve":{"tools":{"docs":["fetch"]}}});
    for (name, policy, inherited, settings, expected) in [
        ("muse", json!({}), None, json!({}), Value::Null),
        ("muse", json!({"requests":{"forms":"refuse"}}), None, json!({}), Value::Null),
        ("muse", ask.clone(), None, json!({}), json!("1")),
        ("muse", approve, None, json!({}), json!("1")),
        ("muse", ask.clone(), Some("0"), json!({}), json!("0")),
        ("muse", ask.clone(), None, json!({JUDGE:"0"}), json!("0")),
        ("other", ask, None, json!({}), Value::Null),
    ] {
        let config = configured(name, &MUSE, settings);
        let mut env = vec![("XDG_CONFIG_HOME", config.to_str().unwrap())];
        if let Some(value) = inherited {
            env.push((JUDGE, value));
        }
        let mut host = Host::begin_with(Way::Headless, &env);
        let servers = json!({"docs":{"command":"/usr/bin/true"}});
        host.start(&[], json!({"agent":{"name":name}, "servers":servers, "policy":policy}));
        host.call("release", json!({"accept":["servers"]}));
        host.turn("environment");
        let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
        assert_eq!(environment[JUDGE], expected, "{name} {policy}");
        host.turn("arguments");
        assert!(!words(&host.told).contains("--trust-workspace"));
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
}

#[test]
fn what_an_agent_reads_is_there_for_it_alone_and_only_for_as_long_as_it_runs() {
    let (mut host, config) = known_as("qwen", &[]);
    let policy = json!({"system_prompt": {"mode": "override", "text": "Be brief", "need": "preferred"}});
    host.call("start", json!({"protocol": 1, "agent": {"name": "qwen"}, "cwd": folder(), "policy": policy}));
    host.call("release", json!({}));
    host.turn("environment");
    let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
    let file = PathBuf::from(environment["QWEN_SYSTEM_MD"].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Be brief");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let private = file.parent().unwrap();
    assert_eq!((mode(private), mode(&file)), (0o500, 0o600));
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    assert!(!private.exists(), "it stays behind");
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn an_agent_that_says_only_its_version_is_known_by_it_and_told_in_its_own_place() {
    let policy = json!({"system_prompt": {"mode": "override", "text": "Be brief"}});
    let earlier = json!({"id": "calm-otter", "need": "preferred"});
    for (session, opens) in [(json!(null), "session/new"), (earlier, "session/load")] {
        let log = std::env::temp_dir().join(format!("cadenza-log-version-{}", std::process::id()));
        let (mut host, config) = known_as("grok", &["--only-version", "2.0.25", "--log", log.to_str().unwrap()]);
        let begun = host.call(
            "start",
            json!({"protocol": 1, "agent": {"name": "grok"}, "cwd": folder(), "policy": policy, "session": session}),
        );
        let prompt = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "system_prompt");
        assert_eq!(prompt.unwrap()["source"], "profile", "{begun}");
        assert_eq!((&begun["agent"]["name"], &begun["agent"]["version"]), (&Value::Null, &json!("2.0.25")));
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0);
        let written = std::fs::read_to_string(&log).unwrap();
        let mut told = written.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
        let opened = told.find(|told| told["method"] == opens).unwrap();
        assert_eq!(opened["params"]["_meta"], json!({"systemPromptOverride": "Be brief"}), "{opens}");
        std::fs::remove_file(log).unwrap();
        std::fs::remove_dir_all(config).unwrap();
    }
}

/// What came of a start of the agent known as `name`.
struct Tried {
    /// What the start was answered with.
    begun: Value,
    /// The arguments, and the environment that is an agent's, of each process of the agent, in order.
    starts: Vec<String>,
    /// What the last of them was sent.
    sent: Vec<Value>,
}

impl Tried {
    /// Starts `name`, which says it is `named` in `version` and can do `sessions`, under `policy`.
    fn of(name: &str, named: [&str; 2], sessions: &Value, more: &[&str], policy: &Value, checked: &[Value]) -> Self {
        let capabilities = json!({"loadSession": true, "sessionCapabilities": sessions});
        Self::with(name, named, &capabilities, more, policy, None, checked)
    }

    /// Starts `name` with full `agentCapabilities` and an optional `session` to resume.
    fn with(
        name: &str,
        named: [&str; 2],
        capabilities: &Value,
        more: &[&str],
        policy: &Value,
        session: Option<&Value>,
        checked: &[Value],
    ) -> Self {
        let test = std::thread::current().name().unwrap_or(name).to_owned();
        let root = std::env::temp_dir().join(format!("cadenza-tried-{test}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("cadenza")).unwrap();
        let [starts, log] = ["starts", "log"].map(|name| root.join(name).to_str().unwrap().to_owned());
        let write = |name: &str, what: &Value| std::fs::write(root.join("cadenza").join(name), what.to_string());
        let files = r#"[ -n "$QWEN_SYSTEM_MD" ] && cat "$QWEN_SYSTEM_MD" 2>/dev/null; \
if [ -n "$CODEX_CONFIG" ]; then f=$(printf '%s' "$CODEX_CONFIG" | sed -n 's/.*"model_instructions_file":"\([^"]*\)".*/\1/p'); [ -n "$f" ] && cat "$f" 2>/dev/null; fi; \
if [ -n "$OPENCODE_CONFIG_CONTENT" ]; then f=$(printf '%s' "$OPENCODE_CONFIG_CONTENT" | sed -n 's/.*"instructions":\["\([^"]*\)".*/\1/p'); [ -n "$f" ] && cat "$f" 2>/dev/null; fi; \
if [ -n "$VIBE_AGENT_PATHS" ]; then d=$(printf '%s' "$VIBE_AGENT_PATHS" | sed -n 's/^\["\([^"]*\)"\]$/\1/p'); [ -n "$d" ] && find "$d" -type f -exec cat {} + 2>/dev/null; fi"#;
        let own = "env | grep -E '^(CODEX_CONFIG|OPENCODE_[A-Z_]+|QWEN_SYSTEM_MD|VIBE_[A-Z_]+)='";
        let start =
            format!(r#"{{ echo "$@"; {own}; {files}; echo ====; }} >> '{starts}'; exec '{}' "$@""#, fake_agent());
        let can = capabilities.to_string();
        let args =
            ["-c", &start, "sh", "--named", named[0], "--version", named[1], "--capabilities", &can, "--log", &log];
        let args = [&args[..], more].concat();
        write("agents.json", &json!({"agents": {name: {"command": "/bin/sh", "args": args}}})).unwrap();

        write("checked.json", &json!({"checked": checked})).unwrap();

        let mut host = Host::begin_with(Way::Headless, &[("XDG_CONFIG_HOME", root.to_str().unwrap())]);
        let mut start = json!({"protocol": 1, "agent": {"name": name}, "cwd": folder(), "policy": policy});
        if let Some(session) = session {
            start["session"] = session.clone();
        }
        let begun = host.call("start", start);
        if begun["session"].is_string() {
            let accept: Vec<_> = begun["applied"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|part| part["source"] == "given")
                .map(|part| part["requirement"].clone())
                .collect();
            assert_eq!(host.call("release", json!({"accept": accept})), json!({}), "{begun}");
            assert_eq!(host.turn("hello"), "finished");
            host.call("close", json!({}));
        }
        host.ended();

        let starts = std::fs::read_to_string(&starts).unwrap();
        let starts = starts.split_terminator("====\n").map(str::to_owned).collect();
        let sent = std::fs::read_to_string(&log).unwrap();
        let sent = sent.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        std::fs::remove_dir_all(root).unwrap();
        Self { begun, starts, sent }
    }

    /// Where the report says that `part` comes from, or that it is unmet.
    fn source(&self, part: &str) -> &str {
        let is_it = |it: &&Value| it["requirement"] == part;
        let unmet = self.begun["data"]["unmet"].as_array().into_iter().flatten().find(is_it);
        let applied = self.begun["applied"].as_array().into_iter().flatten().find(is_it);
        unmet.map(|_| "unmet").or(applied.and_then(|it| it["source"].as_str())).unwrap_or("not said")
    }

    /// Every `session/new` or `session/load` sent to the last process.
    fn opens(&self) -> Vec<&Value> {
        self.sent
            .iter()
            .filter(|sent| matches!(sent["method"].as_str(), Some("session/new" | "session/load")))
            .collect()
    }

    /// Every way in which the last process was told `text` on its final open: at its start (args, env, files),
    /// beside the protocol (`_meta`), or by it (`systemPrompt`).
    fn told(&self, text: &str) -> Vec<&'static str> {
        let opened = self.opens();
        let last_open = opened.last();
        let [meta, prompt] = ["_meta", "systemPrompt"]
            .map(|field| last_open.is_some_and(|opened| opened["params"][field].to_string().contains(text)));
        let last = self.starts.last().unwrap();
        let is_started_so = last.contains(text);
        [(is_started_so, "start"), (meta, "meta"), (prompt, "protocol")]
            .into_iter()
            .filter_map(|(is_so, way)| is_so.then_some(way))
            .collect()
    }
}

const CODEX: &str = "@agentclientprotocol/codex-acp";

#[test]
fn a_system_prompt_goes_one_way_alone_and_by_the_protocol_where_the_agent_takes_it() {
    let nothing = json!({});
    let appends = json!({"systemPrompt": {}});
    let overrides = json!({"systemPrompt": {"mode": {"override": {}}}});
    // The agent, what it says it is and can do; then where the prompt comes from as it is required and as
    // it is preferred, the way it is told in the second, and how many times the agent was started.
    let cases = [
        ("codex", [CODEX, "2.17.0"], &appends, "profile", "profile", "start", 1),
        ("codex", [CODEX, "2.17.0"], &overrides, "agent", "agent", "protocol", 2),
        ("codex", [CODEX, "2.17.1"], &overrides, "agent", "agent", "protocol", 2),
        ("codex", [CODEX, "2.17.1"], &appends, "expected", "expected", "start", 1),
        ("codex", [CODEX, "2.17.1"], &nothing, "expected", "expected", "start", 1),
        ("codex", [CODEX, "nightly"], &nothing, "expected", "expected", "start", 1),
        ("codex", [CODEX, "2.16.9"], &nothing, "unmet", "given", "start", 1),
        ("codex", ["another-codex", "2.17.0"], &nothing, "unmet", "given", "start", 1),
        ("opencode", ["OpenCode", "9.0.0"], &overrides, "agent", "agent", "protocol", 2),
        ("qwen", ["qwen-code", "9.0.0"], &overrides, "agent", "agent", "protocol", 2),
        ("vibe", ["mistral-vibe", "9.0.0"], &appends, "agent", "agent", "protocol", 2),
        ("vibe", ["@mistralai/mistral-vibe", "9.0.0"], &nothing, "unmet", "none", "start", 1),
        // What goes along with the session is known in time: there is no need to start them again.
        ("agy", ["Antigravity ACP Server", "9.0.0"], &appends, "agent", "agent", "protocol", 1),
        ("agy", ["Antigravity ACP Server", "9.0.0"], &nothing, "expected", "expected", "meta", 1),
        ("agy", ["Antigravity ACP Server", "1.6.2"], &nothing, "unmet", "given", "meta", 1),
        ("grok", ["", "9.0.0"], &overrides, "agent", "agent", "protocol", 1),
        ("grok", ["", "9.0.0"], &appends, "expected", "expected", "meta", 1),
        ("grok", ["grok-acp", "9.0.0"], &nothing, "expected", "expected", "meta", 1),
        ("grok", ["", "2.0.24"], &nothing, "unmet", "given", "meta", 1),
        ("claude", ["@agentclientprotocol/claude-agent-acp", "9.0.0"], &overrides, "agent", "agent", "protocol", 1),
        ("claude", ["@agentclientprotocol/claude-agent-acp", "9.0.0"], &nothing, "unmet", "none", "", 1),
    ];
    for (name, named, sessions, required, preferred, way, starts) in cases {
        let mode = if ["agy", "vibe"].contains(&name) { "append" } else { "override" };
        for (need, source) in [("required", required), ("preferred", preferred)] {
            let policy = json!({"system_prompt": {"mode": mode, "text": "Be brief", "need": need}});
            let tried = Tried::of(name, named, sessions, &[], &policy, &[]);
            let case = format!("{name} {named:?} {sessions} {need}: {}", tried.begun);
            assert_eq!((tried.source("system_prompt"), tried.starts.len()), (source, starts), "{case}");
            if source == "unmet" {
                let opened = if name == "vibe" { 1 } else { 0 };
                assert_eq!(tried.opens().len(), opened, "{case}");
            } else {
                assert_eq!(tried.opens().len(), 1, "{case}");
                assert_eq!(tried.told("Be brief").join(" and "), way, "{case}");
            }
        }
    }
}

#[test]
fn a_meta_extension_announces_a_prompt_and_never_sends_it_twice() {
    const AGY: &str = "Antigravity ACP Server";
    let meta_only = json!({"loadSession": true, "_meta": {"antigravity": {"systemPrompt": {"append": true}}}});
    let both = json!({
        "loadSession": true,
        "sessionCapabilities": {"systemPrompt": {}},
        "_meta": {"antigravity": {"systemPrompt": {"append": true}}},
    });
    let policy = |need: &str| json!({"system_prompt": {"mode": "append", "text": "Be brief", "need": need}});

    // Antigravity 1.6.4 with _meta announcement (and older/unparseable versions too): agent, _meta only.
    for version in ["1.6.0", "1.6.4", "nightly"] {
        let tried = Tried::with("agy", [AGY, version], &meta_only, &[], &policy("required"), None, &[]);
        assert_eq!(tried.source("system_prompt"), "agent", "{version}: {}", tried.begun);
        assert_eq!((tried.opens().len(), tried.told("Be brief")), (1, vec!["meta"]), "{version}");
        let detail = tried.begun["applied"][0]["detail"].as_str().unwrap_or("");
        assert!(detail.contains("title for the session"), "{detail}");
    }

    // Local check failure overrides _meta announcement.
    let first = Tried::with("agy", [AGY, "1.6.4"], &meta_only, &[], &policy("required"), None, &[]);
    let way = first.begun["agent"]["way"].clone();
    let failed = [json!({
        "agent": "agy",
        "name": AGY,
        "version": "1.6.4",
        "way": way,
        "met": [],
        "failed": {"system_prompt": "append: the prompt does not reach the model"},
    })];
    let blocked = Tried::with("agy", [AGY, "1.6.4"], &meta_only, &[], &policy("required"), None, &failed);
    assert_eq!((blocked.source("system_prompt"), blocked.opens().len()), ("unmet", 0));
    let acp_still_works = Tried::with("agy", [AGY, "1.6.4"], &both, &[], &policy("required"), None, &failed);
    assert_eq!(
        (acp_still_works.source("system_prompt"), acp_still_works.told("Be brief")),
        ("agent", vec!["protocol"])
    );

    // Both ACP and _meta at start: ACP wins and _meta is not sent.
    let at_start = Tried::with("agy", [AGY, "1.6.4"], &both, &[], &policy("required"), None, &[]);
    assert_eq!((at_start.source("system_prompt"), at_start.told("Be brief")), ("agent", vec!["protocol"]));
    assert_eq!(at_start.opens()[0]["params"].get("_meta"), None);

    // Resumed session created on the native _meta way, now announcing both: keeps _meta only.
    let native_fp = first.begun["fingerprint"].clone();
    let acp_fp = at_start.begun["fingerprint"].clone();
    assert_ne!(native_fp, acp_fp);
    let resumed_native = Tried::with(
        "agy",
        [AGY, "1.6.4"],
        &both,
        &[],
        &policy("required"),
        Some(&json!({"id": "calm-otter", "fingerprint": native_fp})),
        &[],
    );
    assert_eq!((resumed_native.source("system_prompt"), resumed_native.told("Be brief")), ("agent", vec!["meta"]));
    assert_eq!(resumed_native.opens()[0]["params"].get("systemPrompt"), None);

    // Resumed session created on the ACP way, announcing both: keeps ACP only.
    let resumed_acp = Tried::with(
        "agy",
        [AGY, "1.6.4"],
        &both,
        &[],
        &policy("required"),
        Some(&json!({"id": "calm-otter", "fingerprint": acp_fp})),
        &[],
    );
    assert_eq!((resumed_acp.source("system_prompt"), resumed_acp.told("Be brief")), ("agent", vec!["protocol"]));
    assert_eq!(resumed_acp.opens()[0]["params"].get("_meta"), None);

    // Refusal when both are announced on a new session: preferred retries without ACP or _meta and reports none.
    let refused_both = Tried::with("agy", [AGY, "1.6.4"], &both, &["--no-prompt"], &policy("preferred"), None, &[]);
    assert_eq!(refused_both.source("system_prompt"), "none", "{}", refused_both.begun);
    assert_eq!(refused_both.opens().len(), 2);
    assert_eq!(refused_both.opens()[0]["params"].get("_meta"), None, "first attempt sent ACP only");
    assert_eq!(refused_both.told("Be brief"), Vec::<&str>::new(), "retried open has no prompt anywhere");

    // Refusal on _meta-only or resumed native _meta must not retry or claim none while _meta still carries the prompt.
    let refused_meta =
        Tried::with("agy", [AGY, "1.6.4"], &meta_only, &["--no-prompt"], &policy("preferred"), None, &[]);
    assert_eq!(refused_meta.begun["data"]["reason"], "failed", "{}", refused_meta.begun);
    assert_eq!(refused_meta.opens().len(), 1);
    let preferred_native = Tried::with("agy", [AGY, "1.6.4"], &meta_only, &[], &policy("preferred"), None, &[]);
    let refused_resumed = Tried::with(
        "agy",
        [AGY, "1.6.4"],
        &both,
        &["--no-prompt"],
        &policy("preferred"),
        Some(&json!({"id": "calm-otter", "fingerprint": preferred_native.begun["fingerprint"]})),
        &[],
    );
    assert_eq!(refused_resumed.begun["data"]["reason"], "failed", "{}", refused_resumed.begun);
    assert_eq!(refused_resumed.opens().len(), 1);
}

#[test]
fn unsure_parts_wait_for_accept_at_release_on_tested_and_newer_versions() {
    // OpenCode turn_off without inherit: {} is unsure (given), waiting for accept at release when required.
    for version in ["2.6.7", "2.7.0"] {
        let (mut host, config) = known_as("opencode", &["--named", "OpenCode", "--version", version]);
        let policy = json!({"turn_off": {"web_search": "required"}});
        let begun = host
            .call("start", json!({"protocol": 1, "agent": {"name": "opencode"}, "cwd": folder(), "policy": policy}));
        let web = &begun["applied"][0];
        assert_eq!(
            (&web["requirement"], &web["source"]),
            (&json!("turn_off.web_search"), &json!("given")),
            "{version}: {begun}"
        );
        if version == "2.7.0" {
            assert!(
                web["detail"].as_str().unwrap().contains("2.6.7") && web["detail"].as_str().unwrap().contains("2.7.0"),
                "{web}"
            );
        }
        assert_eq!(host.refused("release", json!({})), "unmet", "{version}");
        assert_eq!(host.call("release", json!({"accept": ["turn_off.web_search"]})), json!({}), "{version}");
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
}

#[test]
fn codex_turns_off_page_reading_with_search_without_waiting_for_accept() {
    for (version, source) in [("2.17.0", "profile"), ("2.18.0", "profile"), ("9.0.0", "expected")] {
        let (mut host, config) = known_as("codex", &["--named", CODEX, "--version", version]);
        let policy = json!({"turn_off": {"web_search": "required", "web_fetch": "required"}});
        let begun =
            host.call("start", json!({"protocol": 1, "agent": {"name": "codex"}, "cwd": folder(), "policy": policy}));
        let applied = begun["applied"].as_array().unwrap();
        let source_of =
            |name: &str| applied.iter().find(|it| it["requirement"] == name).unwrap()["source"].as_str().unwrap();
        assert_eq!(source_of("turn_off.web_search"), source, "{begun}");
        assert_eq!(source_of("turn_off.web_fetch"), source, "{begun}");
        assert_eq!(host.call("release", json!({})), json!({}), "{version}");
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
    for (need, source) in [("required", "unmet"), ("preferred", "none")] {
        let policy = json!({"turn_off": {"web_fetch": need}});
        let tried = Tried::of("codex", [CODEX, "2.18.0"], &json!({}), &[], &policy, &[]);
        assert_eq!(tried.source("turn_off.web_fetch"), source, "{}", tried.begun);
    }
}

#[test]
fn an_agent_that_removed_a_cli_option_stops_at_start_with_its_own_reason() {
    let test = std::thread::current().name().unwrap_or("cli").to_owned();
    let root = std::env::temp_dir().join(format!("cadenza-cli-{test}-{}", std::process::id()));
    std::fs::create_dir_all(root.join("cadenza")).unwrap();
    let log = root.join("log");
    let script = format!(
        r#"for arg in "$@"; do if [ "$arg" = "--exclude-tools" ]; then echo "error: unknown option --exclude-tools" >&2; exit 2; fi; done; exec '{}' --log '{}' "$@""#,
        fake_agent(),
        log.display()
    );
    let agents = json!({"agents": {"qwen": {"command": "/bin/sh", "args": ["-c", script, "sh"]}}});
    std::fs::write(root.join("cadenza/agents.json"), agents.to_string()).unwrap();

    let mut host = Host::begin_with(Way::Headless, &[("XDG_CONFIG_HOME", root.to_str().unwrap())]);
    let policy = json!({"turn_off": {"web_search": "required"}});
    let start = json!({"protocol": 1, "agent": {"name": "qwen"}, "cwd": folder(), "policy": policy});
    let answer = host.call("start", start);
    assert_eq!(answer["data"]["reason"], "failed", "{answer}");
    assert!(answer["message"].as_str().unwrap().contains("unknown option --exclude-tools"), "{answer}");
    assert_eq!(host.ended().0, 1);
    assert!(!log.exists(), "no session or prompt ever reached the agent");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn what_else_an_agent_was_started_with_stays_as_its_prompt_goes_by_the_protocol() {
    let policy = json!({
        "system_prompt": {"mode": "override", "text": "Be brief"},
        "tools": {"need": "preferred"},
        "inherit": {"need": "preferred"},
    });
    let overrides = json!({"systemPrompt": {"mode": {"override": {}}}});
    let tried = Tried::of("opencode", ["OpenCode", "2.6.7"], &overrides, &[], &policy, &[]);
    assert_eq!((tried.source("system_prompt"), tried.told("Be brief")), ("agent", vec!["protocol"]));
    let [first, second] = &tried.starts[..] else { panic!("it is started twice: {:?}", tried.starts) };
    let rules = r#""permissions":[{"action":"*","resource":"*","effect":"deny"}]"#;
    assert_eq!([first, second].map(|start| start.contains(rules)), [true, true], "{second}");
    assert_eq!([first, second].map(|start| start.contains("Be brief")), [true, false], "{second}");
}

#[test]
fn an_agent_that_does_not_do_as_it_said_begins_without_the_prompt_or_not_at_all() {
    let overrides = json!({"systemPrompt": {"mode": {"override": {}}}});
    for need in ["required", "preferred"] {
        let policy = json!({"system_prompt": {"mode": "override", "text": "Be brief", "need": need}});
        let tried = Tried::of("codex", [CODEX, "2.17.1"], &overrides, &["--no-prompt"], &policy, &[]);
        if need == "required" {
            assert!(tried.begun["message"].as_str().unwrap().contains("No system prompt here"), "{}", tried.begun);
            continue;
        }
        assert_eq!(tried.source("system_prompt"), "none");
        let why = &tried.begun["applied"][0]["detail"];
        assert_eq!(why, "the agent opened no session with it: No system prompt here", "{}", tried.begun);
        assert_eq!(tried.sent.iter().filter(|sent| sent["method"] == "session/prompt").count(), 1);
    }
}

#[test]
fn a_new_version_is_known_to_work_once_it_was_checked_on_this_computer() {
    let tried = |version: &str, need: &str, checked: &[Value]| {
        let policy = json!({"system_prompt": {"mode": "override", "text": "Be brief", "need": need}});
        Tried::of("codex", [CODEX, version], &json!({}), &[], &policy, checked)
    };
    let way = tried("2.17.1", "preferred", &[]).begun["agent"]["way"].clone();
    for (running, way, version, met, required, preferred) in [
        ("2.17.1", &way, "2.17.1", json!(["system_prompt"]), "profile", "profile"),
        ("2.17.1", &way, "2.17.2", json!(["system_prompt"]), "expected", "expected"),
        ("2.17.1", &way, "2.17.1", json!([]), "expected", "expected"),
        // It was checked with a Cadenza that told it in another way.
        ("2.17.1", &json!("0123456789abcdef"), "2.17.1", json!(["system_prompt"]), "expected", "expected"),
        // An older version needs a local check to pass; without one it stops.
        ("2.16.0", &way, "2.16.0", json!([]), "unmet", "given"),
        ("2.16.0", &way, "2.16.0", json!(["system_prompt"]), "profile", "profile"),
    ] {
        let checked = [json!({"agent": "codex", "name": CODEX, "version": version, "way": way, "met": met})];
        assert_eq!(tried(running, "required", &checked).source("system_prompt"), required, "{running} {checked:?}");
        assert_eq!(tried(running, "preferred", &checked).source("system_prompt"), preferred, "{running} {checked:?}");
    }
}

/// What `probe/verify.py` writes in `file` of a version of Codex, where it finds of each part what was
/// wrong and what was not certain, and then may break off.
fn check(file: &Path, version: &str, way: &Value, found: &[(&str, &[&str], &[&str])], breaks: bool) -> Vec<Value> {
    const LOOK: &str = r#"
import json, sys
import verify
came = json.loads(sys.argv.pop())
def look(name, model, args, found):
    found.build = came["build"]
    for part, wrong, unsure in came["found"]:
        found.came_to(part, set(wrong), set(unsure))
    if came["breaks"]:
        raise BrokenPipeError
    return True
verify.look = look
verify.main()
"#;
    let build = json!({"agent": "codex", "name": CODEX, "version": version, "way": way});
    let came = json!({"build": build, "found": found, "breaks": breaks}).to_string();
    let mut python = Command::new("python3");
    python.args(["-c", LOOK, "--cadenza", "/nowhere", "--record", file.to_str().unwrap(), "codex", &came]);
    python.env_clear().envs(environment()).env("PYTHONPATH", folder().join("../../probe"));
    let output = python.env("PYTHONDONTWRITEBYTECODE", "1").output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let written: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    written["checked"].as_array().unwrap().clone()
}

#[test]
fn what_failed_in_a_check_on_this_computer_is_not_taken_for_met_in_any_version() {
    const WEB: &str = "turn_off.web_search";
    const AGENTS: &str = "turn_off.subagents";
    const SEEN: &str = "web_search is still there";
    let come_to = |version: &str, need: &str, checked: &[Value]| {
        let policy = json!({"turn_off": {"web_search": need, "subagents": need}});
        let tried = Tried::of("codex", [CODEX, version], &json!({}), &[], &policy, checked);
        ([WEB, AGENTS].map(|part| tried.source(part).to_owned()), tried)
    };
    let way = come_to("2.17.0", "required", &[]).1.begun["agent"]["way"].clone();
    let file = std::env::temp_dir().join(format!("cadenza-checked-{}", std::process::id()));

    // One check after another of the same agent: what each found and whether it broke off; and then where
    // both parts come from in the version that is known here and in a new one, as they are preferred.
    type Found<'a> = &'a [(&'a str, &'a [&'a str], &'a [&'a str])];
    let checks: [(Found, bool, [&str; 2], [&str; 2]); 8] = [
        // Only one of them was looked at: nothing is said against the other.
        (&[(AGENTS, &[], &[])], false, ["profile", "profile"], ["expected", "profile"]),
        // What was seen before it broke off was seen.
        (&[(WEB, &[SEEN], &[])], true, ["none", "profile"], ["none", "profile"]),
        // A success seen before an interruption cannot clear the recorded failure.
        (&[(WEB, &[], &[])], true, ["none", "profile"], ["none", "profile"]),
        // That a later one cannot tell, or does not come to it, does away with nothing that failed.
        (&[(WEB, &[], &["nobody has looked at it"])], false, ["none", "profile"], ["none", "profile"]),
        (&[(AGENTS, &[], &[])], false, ["none", "profile"], ["none", "profile"]),
        // One that passes does.
        (&[(WEB, &[], &[]), (AGENTS, &[], &[])], false, ["profile", "profile"], ["profile", "profile"]),
        // What was kept to and is not certain any more has nothing but what is known here.
        (&[(WEB, &[], &["nobody has looked at it"])], false, ["profile", "profile"], ["expected", "profile"]),
        (&[(WEB, &[SEEN], &[]), (AGENTS, &[SEEN], &[])], false, ["none", "none"], ["none", "none"]),
    ];
    for (found, breaks, known, new) in checks {
        for (version, expected) in [("2.17.0", known), ("2.17.1", new)] {
            let checked = check(&file, version, &way, found, breaks);
            let case = format!("{version} {found:?}: {checked:?}");
            let (sources, tried) = come_to(version, "preferred", &checked);
            assert_eq!(sources, expected, "{case}");
            assert_eq!(tried.sent.iter().filter(|sent| sent["method"] == "session/prompt").count(), 1, "{case}");
            let details = tried.begun["applied"].as_array().unwrap().iter();
            for failed in details.filter(|it| it["source"] == "none") {
                let why = format!("a check of this version on this computer failed: {SEEN}");
                assert_eq!(failed["detail"], why, "{case}");
            }

            let (sources, tried) = come_to(version, "required", &checked);
            if !expected.contains(&"none") {
                assert_eq!(sources, expected, "{case}");
                continue;
            }
            assert_eq!(sources.map(|it| it == "unmet"), expected.map(|it| it == "none"), "{case}");
            assert!(tried.sent.iter().all(|sent| sent["method"] == "initialize"), "no session was opened: {case}");
        }
    }

    // It says nothing of another version, or of another way to tell the agent.
    let failed = |version: &str, way: &Value| {
        [json!({"agent": "codex", "name": CODEX, "version": version, "way": way, "met": [], "failed": {WEB: SEEN}})]
    };
    for checked in [failed("2.16.0", &way), failed("2.17.0", &json!("0123456789abcdef"))] {
        assert_eq!(come_to("2.17.0", "required", &checked).0, ["profile", "profile"], "{checked:?}");
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn what_a_check_finds_with_one_model_stands_beside_what_it_finds_with_another() {
    const BOTH: &str = r#"
import json, sys
from verify import Found
came = Found()
for wrong, unsure in json.loads(sys.argv[1]):
    found = Found()
    found.came_to("tools", set(wrong), set(unsure))
    came.beside(found)
print(json.dumps(came.parts["tools"]))
"#;
    let (kept, unsure, wrong) = (json!([[], []]), json!([[], ["it was not called"]]), json!([["it is there"], []]));
    for (one, other, expected) in [
        (&kept, &kept, json!("")),
        (&kept, &unsure, json!("")),
        (&unsure, &unsure, json!(null)),
        (&kept, &wrong, json!("it is there")),
        (&unsure, &wrong, json!("it is there")),
    ] {
        for found in [json!([one, other]), json!([other, one])] {
            let mut python = Command::new("python3");
            python.args(["-c", BOTH, &found.to_string()]);
            python.env_clear().envs(environment()).env("PYTHONPATH", folder().join("../../probe"));
            let output = python.env("PYTHONDONTWRITEBYTECODE", "1").output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(serde_json::from_slice::<Value>(&output.stdout).unwrap(), expected, "{found}");
        }
    }
}

#[test]
fn a_prompt_that_failed_in_the_agents_own_way_still_goes_by_the_protocol() {
    let overrides = json!({"systemPrompt": {"mode": {"override": {}}}});
    let policy = json!({"system_prompt": {"mode": "override", "text": "Be brief"}});
    let tried =
        |sessions: &Value, checked: &[Value]| Tried::of("codex", [CODEX, "2.17.0"], sessions, &[], &policy, checked);
    let way = tried(&json!({}), &[]).begun["agent"]["way"].clone();
    let failed = [json!({"agent": "codex", "name": CODEX, "version": "2.17.0", "way": way, "met": [],
        "failed": {"system_prompt": "override: the prompt does not reach the model"}})];
    assert_eq!(tried(&json!({}), &failed).source("system_prompt"), "unmet");
    let by_protocol = tried(&overrides, &failed);
    assert_eq!((by_protocol.source("system_prompt"), by_protocol.told("Be brief")), ("agent", vec!["protocol"]));
}

#[test]
fn each_function_that_is_turned_off_is_reported_by_itself() {
    let tried = |version: &str, need: &str, checked: &[Value]| {
        let policy = json!({"turn_off": {"web_search": need, "subagents": need, "screen": "preferred"}});
        let tried = Tried::of("codex", [CODEX, version], &json!({}), &[], &policy, checked);
        let sources =
            ["web_search", "subagents", "screen"].map(|name| tried.source(&format!("turn_off.{name}")).to_owned());
        (sources, tried)
    };
    let (sources, known) = tried("2.17.0", "required", &[]);
    assert_eq!(sources, ["profile", "profile", "none"]);
    assert!(known.starts[0].contains(r#""web_search":"disabled""#), "{:?}", known.starts);
    assert!(known.starts[0].contains(r#""agents":{"enabled":false}"#), "{:?}", known.starts);
    let (sources, new) = tried("2.17.1", "required", &[]);
    assert_eq!(sources, ["expected", "expected", "none"]);
    assert_eq!(new.opens().len(), 1);
    assert_eq!(tried("2.17.1", "preferred", &[]).0, ["expected", "expected", "none"]);
    let (sources, older) = tried("2.16.9", "required", &[]);
    assert_eq!((sources[..2].concat(), older.sent.len()), ("unmetunmet".to_owned(), 1), "it is only greeted");

    let way = known.begun["agent"]["way"].as_str().unwrap();
    let checked =
        json!({"agent": "codex", "name": CODEX, "version": "2.17.1", "way": way, "met": ["turn_off.subagents"]});
    assert_eq!(
        tried("2.17.1", "preferred", &[checked]).0,
        ["expected", "profile", "none"],
        "each is checked by itself"
    );
}

/// The agent known as `name`, under `policy`, with the servers `docs` and `other`.
fn with_docs(name: &str, args: &[&str], policy: &Value) -> (Host, Value, PathBuf) {
    with_docs_at(Way::Headless, name, args, policy)
}

fn with_docs_at(way: Way, name: &str, args: &[&str], policy: &Value) -> (Host, Value, PathBuf) {
    let (mut host, config) = known_at(way, name, args);
    let server = json!({"command": "/usr/bin/true"});
    let servers = json!({"docs": server, "other": server});
    let start = json!({"protocol": 1, "agent": {"name": name}, "cwd": folder(), "servers": servers, "policy": policy});
    let begun = host.call("start", start);
    (host, begun, config)
}

const CLAUDE: [&str; 4] = ["--named", "@agentclientprotocol/claude-agent-acp", "--version", "0.119.2"];
const MUSE: [&str; 4] = ["--named", "muse", "--version", "1.5.5"];

const ANTIGRAVITY: [&str; 4] = ["--named", "Antigravity ACP Server", "--version", "1.6.4"];
/// The session of the subagent that the fake agent puts in front of the ids of calls.
const CHILD: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

/// As Antigravity says that it calls a tool of a server.
fn antigravitys(server: &str, tool: &str) -> Value {
    json!({"name": "call_mcp_tool", "rawInput": {"ServerName": server, "ToolName": tool}})
}

/// What the host was told by `method`, of each the field `field`.
fn each(told: &[Value], method: &str, field: &str) -> Vec<Value> {
    told.iter().filter(|told| told["method"] == method).map(|told| told["params"][field].clone()).collect()
}

#[test]
fn devin_marks_what_its_subagent_says_and_does_and_calls_the_main_session_root() {
    let mut host = Host::started(Way::Headless, &[], json!({}));
    let child = json!({"parentAgentId": "465db111"});
    let read = json!({"cognition.ai/subagent_context": child, "cognition.ai/inferenceToolName": "read"});
    let updates = json!([
        {"sessionUpdate":"tool_call_update","toolCallId":"465db111","status":"in_progress",
            "_meta":{"cognition.ai/subagent_started":{"agentId":"465db111","title":"Read fact","depth":1}}},
        {"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Checking."},
            "_meta":{"cognition.ai/subagent_context":child}},
        {"sessionUpdate":"tool_call","toolCallId":"call1","title":"Read fact.txt","_meta":read},
        {"sessionUpdate":"tool_call_update","toolCallId":"call1","status":"completed","_meta":read},
        {"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"SUBAGENT-FACT-99"},
            "_meta":{"cognition.ai/subagent_context":child}},
        {"sessionUpdate":"tool_call_update","toolCallId":"465db111","status":"completed",
            "_meta":{"cognition.ai/subagent_completed":{
                "agentId":"465db111","success":true,"summary":"SUBAGENT-FACT-99"}}},
        {"sessionUpdate":"usage_update","used":26,"size":272,
            "_meta":{"cognition.ai/subagent_context":{"parentAgentId":"root"}}}
    ]);
    assert_eq!(host.turn(&format!("updates {updates}")), "finished");
    let of = |method, field| each(&host.told, method, field);
    assert_eq!(of("subagent", "subagent"), ["465db111", "465db111"]);
    assert_eq!(of("subagent", "title")[0], "Read fact");
    assert_eq!(of("subagent", "doing"), ["working", "finished"]);
    assert_eq!(of("message", "by"), ["thought", "agent"]);
    assert_eq!(of("message", "session"), ["465db111", "465db111"]);
    assert_eq!(of("tool", "session"), ["465db111", "465db111"]);
    assert_eq!(of("tool", "origin"), ["agent", "agent"]);
    assert_eq!(of("usage", "session"), ["sess/root:1"]);
}

#[test]
fn muse_reports_the_result_while_the_call_itself_is_still_in_progress() {
    let mut host = Host::started(Way::Headless, &[], json!({}));
    let row = |kind, status| {
        json!({"sessionUpdate":kind,"toolCallId":"helper","title":"main/reader/1",
        "status":"in_progress","_meta":{"dev.muse":{"subagent":{
            "subagentId":"subagent-1","agentPath":"main/reader/1","controlStatus":status
        }}}})
    };
    let mut drained = row("tool_call_update", "resultReady");
    drained["_meta"]["dev.muse"]["subagent"]["result"] = json!({"drained":true});
    let updates = json!([
        row("tool_call", "accepted"),
        row("tool_call_update", "running"),
        row("tool_call_update", "running"),
        row("tool_call_update", "resultReady"),
        drained,
        {"sessionUpdate":"tool_call","toolCallId":"result","title":"subagentResult","status":"completed",
            "_meta":{"dev.muse":{"unknownItemKind":"subagentResult"}}}
    ]);
    assert_eq!(host.turn(&format!("updates {updates}")), "finished");
    assert_eq!(each(&host.told, "subagent", "subagent"), ["subagent-1"; 2]);
    assert_eq!(each(&host.told, "subagent", "title"), ["main/reader/1"; 2]);
    assert_eq!(each(&host.told, "subagent", "doing"), ["working", "finished"]);
    assert!(each(&host.told, "tool", "id").is_empty());
}

#[test]
fn what_antigravitys_subagent_calls_and_asks_for_is_told_as_its_own() {
    let policy = json!({"approve": {"tools": {"docs": ["read"]}}});
    let (mut host, _, config) = with_docs("agy", &ANTIGRAVITY, &policy);
    host.call("release", json!({"accept": ["servers"]}));
    let read = antigravitys("docs", "read");

    let call = format!("{CHILD}:call_1");
    let (request, by, chosen) = asked_for(&mut host, json!({"call": read, "ask": read, "id": call}));
    // It is approved as one of the session's own is.
    assert_eq!((&request["session"], &request["to"], &by), (&json!(CHILD), &json!("approve"), &json!("policy")));
    assert_eq!(chosen, "0 allow_once");
    assert_eq!(each(&host.told, "subagent", "subagent"), [CHILD]);
    assert_eq!(each(&host.told, "tool", "session"), [CHILD]);
    assert_eq!(each(&host.told, "tool", "id"), [call]);

    // A colon makes no subagent of an id by itself.
    host.told.clear();
    host.seen = 0;
    let (request, ..) = asked_for(&mut host, json!({"call": read, "ask": read, "id": "docs:call_2"}));
    assert_eq!(request["session"], "sess/root:1");
    assert_eq!(each(&host.told, "tool", "session"), ["sess/root:1"]);
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn a_question_of_antigravitys_own_is_not_approved_whatever_it_says_that_it_calls() {
    let policy = json!({"approve": {"tools": {"docs": ["read"]}}});
    let (mut host, _, config) = with_docs("agy", &ANTIGRAVITY, &policy);
    host.call("release", json!({"accept": ["servers"]}));
    let read = antigravitys("docs", "read");
    for id in ["interaction_1".to_owned(), format!("{CHILD}:interaction_2")] {
        let (request, by, chosen) = asked_for(&mut host, json!({"call": read, "ask": read, "id": id}));
        assert_eq!((&request["to"], &by, &*chosen), (&json!("host"), &json!("host"), "1 reject_once"), "{id}");
        assert_eq!(request["tool"]["name"], Value::Null, "{id}");
    }
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn the_ids_of_another_agents_calls_say_nothing_but_which_call_it_is() {
    let mut host = Host::started(Way::Headless, &[], json!({}));
    let (request, ..) = asked_for(&mut host, json!({"id": format!("{CHILD}:call_1")}));
    assert_eq!(request["session"], "sess/root:1");
    assert_eq!(each(&host.told, "subagent", "subagent"), Vec::<Value>::new());
}

#[test]
fn a_permission_that_antigravity_no_longer_waits_for_is_closed_once() {
    let (mut host, config) = known_as("agy", &ANTIGRAVITY);
    host.call("start", json!({"protocol": 1, "agent": {"name": "agy"}, "cwd": folder()}));
    host.call("release", json!({}));
    host.call("prompt", json!({"text": "stop an antigravity subagent"}));
    let request = host.told("request", json!({"session": CHILD}));
    host.call("cancel", json!({}));
    host.told("request_closed", json!({"request": request["request"]}));
    host.told("turn", json!({"ending": "cancelled"}));
    assert_eq!(host.refused("answer", json!({"request": request["request"], "option": "yes"})), "closed");
    assert_eq!(closed(&host), ["agent", "cancelled"]);
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn antigravity_does_not_update_itself_and_what_is_temporary_goes_with_it() {
    use std::os::unix::fs::PermissionsExt as _;

    let (mut host, config) = known_as("agy", &[]);
    host.call("start", json!({"protocol": 1, "agent": {"name": "agy"}, "cwd": folder()}));
    host.call("release", json!({}));
    host.turn("environment");
    let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
    assert_eq!(environment["AGY_CLI_DISABLE_AUTO_UPDATE"], "true");

    host.told.clear();
    host.seen = 0;
    host.turn("temporary folder");
    let folder = PathBuf::from(words(&host.told));
    assert!(folder.as_os_str().len() < 40, "too long for the sockets made in it: {folder:?}");
    assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(folder.join("left").exists());
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    assert!(!folder.exists(), "it stays behind");
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn what_the_person_has_set_for_antigravity_stands() {
    let (_, config) = known_as("agy", &[]);
    let own = config.join("temporary");
    std::fs::create_dir_all(&own).unwrap();
    let agents = json!({"agents": {"agy": {"command": fake_agent(), "env": {"TMPDIR": own}}}});
    std::fs::write(config.join("cadenza/agents.json"), agents.to_string()).unwrap();
    let env = [("XDG_CONFIG_HOME", config.to_str().unwrap()), ("AGY_CLI_DISABLE_AUTO_UPDATE", "0")];
    let mut host = Host::begin_with(Way::Headless, &env);
    host.call("start", json!({"protocol": 1, "agent": {"name": "agy"}, "cwd": folder()}));
    host.call("release", json!({}));
    host.turn("environment");
    let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
    assert_eq!(environment["AGY_CLI_DISABLE_AUTO_UPDATE"], "0");
    host.told.clear();
    host.seen = 0;
    host.turn("temporary folder");
    assert_eq!(PathBuf::from(words(&host.told)), own);
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    assert!(own.join("left").exists(), "what is the person's is not removed");
    std::fs::remove_dir_all(config).unwrap();
}

/// As Claude says which tool it is.
fn claudes(name: &str) -> Value {
    json!({"name": name, "_meta": {"claudeCode": {"toolName": name}}})
}

/// As Claude says it when it asks: with the server's own name, and where it has that server from.
fn claude_asks(name: &str, server: &str, source: &str) -> Value {
    let mut said = claudes(name);
    said["_meta"]["claudeCode"]["mcpServer"] = json!({"name": server, "source": source});
    said
}

/// Has the agent ask for a tool, as `said` has it. Gives what the host is told of the question, who closed
/// it, and what was chosen.
fn asked_for(host: &mut Host, said: Value) -> (Value, Value, String) {
    host.call("prompt", json!({"text": format!("ask {said}")}));
    let request = host.told("request", json!({}));
    if request["to"] == "host" {
        host.call("answer", json!({"request": request["request"], "option": "1 reject_once"}));
    }
    let closed = host.told("request_closed", json!({"request": request["request"]}));
    let chosen = host.told("message", json!({"by": "agent"}))["text"].as_str().unwrap().to_owned();
    host.told("turn", json!({"state": "ended"}));
    (request, closed["by"].clone(), chosen)
}

#[test]
fn devin_needs_the_hosts_word_about_the_server_on_every_version() {
    let policy = json!({"approve": {"tools": {"docs": ["fetch"]}}, "requests": {"permissions": "refuse"}});
    let call = json!({"_meta": {"cognition.ai/inferenceToolName":"mcp__docs__fetch",
        "cognition.ai/eventType":"mcp_tool_call","cognition.ai/toolName":"mcp__docs__fetch"}});
    let ask = json!({"_meta": {"cognition.ai/permissionRule": "mcp__docs__fetch"}});
    for version in ["3000.18.2", "3000.18.13", "3000.18.14"] {
        let args = ["--named", "affogato", "--version", version];
        let (mut host, begun, config) = with_docs("devin", &args, &policy);
        for part in ["servers", "approve"] {
            let applied = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == part).unwrap();
            assert_eq!(applied["source"], "given", "{begun}");
            assert!(applied["detail"].as_str().unwrap().contains("first turn"), "{applied}");
        }
        assert_eq!(host.refused("release", json!({"accept": ["servers"]})), "unmet");
        host.call("release", json!({"accept": ["servers", "approve"]}));
        let (request, _, chosen) = asked_for(&mut host, json!({"call":call,"ask":ask}));
        assert_eq!(request["tool"]["server"], "docs");
        assert_eq!(request["tool"]["name"], "fetch");
        assert_eq!(chosen, "0 allow_once");
        for name in ["exec", "mcp__docs__fetch"] {
            let own = json!({"_meta":{"cognition.ai/inferenceToolName":name}});
            let (request, _, chosen) = asked_for(&mut host, json!({"call":own}));
            assert_eq!(request["tool"]["origin"], "agent");
            assert_eq!(chosen, "1 reject_once");
        }
        let mut inner = call.clone();
        inner["_meta"]["cognition.ai/subagent_context"] = json!({"parentAgentId":"465db111"});
        let (request, _, chosen) = asked_for(&mut host, json!({"id":"child-fetch","call":inner,"ask":ask}));
        assert_eq!(request["session"], "465db111");
        assert_eq!(chosen, "0 allow_once");
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
}

#[test]
fn devin_marks_the_childs_call_but_asks_on_the_main_session() {
    let mut host = Host::started(Way::Headless, &[], json!({}));
    let call = json!({"title":"Ran touch","kind":"execute","rawInput":{"command":"touch subcmd.txt","workdir":"/tmp"},
        "_meta":{"cognition.ai/commandNames":["touch"],"cognition.ai/inferenceToolName":"exec",
                 "cognition.ai/subagent_context":{"parentAgentId":"5a436c24"}}});
    let ask = json!({"_meta":{
        "cognition.ai/editableCommand":"touch subcmd.txt","cognition.ai/permissionRule":"Exec(touch)"}});
    let (request, ..) = asked_for(&mut host, json!({"id":"call-79eee029","call":call,"ask":ask}));
    assert_eq!(request["session"], "5a436c24", "{request}");
    assert_eq!(request["tool"]["name"], "exec");
    assert_eq!(request["tool"]["title"], "Ran touch");
    assert_eq!(request["tool"]["input"]["command"], "touch subcmd.txt");
    for status in ["completed", "failed"] {
        let mut end = json!({"sessionUpdate":"tool_call_update","toolCallId":"call-79eee029","status":status});
        if status == "completed" {
            end["_meta"] = json!({"cognition.ai/subagent_context":{"parentAgentId":"5a436c24"}});
        }
        let (request, ..) = asked_for(&mut host, json!({"id":"call-79eee029","call":call,"updates":[end],"ask":ask}));
        assert_eq!(each(&host.told, "tool", "session").last().unwrap(), "5a436c24");
        assert_eq!(request["session"], "sess/root:1", "{request}");
        assert!(request["tool"]["name"].is_null(), "{request}");
    }
    let replaced = json!({"sessionUpdate":"tool_call","toolCallId":"call-79eee029","title":"Read",
        "_meta":{"cognition.ai/inferenceToolName":"read"}});
    let (request, ..) = asked_for(&mut host, json!({"id":"call-79eee029","call":call,"updates":[replaced]}));
    assert_eq!(request["session"], "sess/root:1", "{request}");
    assert_eq!(request["tool"]["name"], "read");
}

fn muse_read() -> Value {
    json!({"name":"mcp__docs__fetch","status":"pending","_meta":{"dev.muse":{"providerToolCallId":"call_1"}}})
}

#[test]
fn an_id_alone_cannot_borrow_a_muse_call_from_history() {
    let policy = json!({"approve":{"tools":{"docs":["fetch"]}}, "requests":{"permissions":"refuse"}});
    let mut history = muse_read();
    history["sessionUpdate"] = json!("tool_call");
    history["toolCallId"] = json!("t1");
    history["title"] = json!("Fetch");
    let record = history.to_string();
    let args = [MUSE[0], MUSE[1], MUSE[2], MUSE[3], "--earlier-call", &record];
    let (mut host, config) = known_as("muse", &args);
    let start = host.start(
        &[],
        json!({"agent":{"name":"muse"},"policy":policy,
        "servers":{"docs":{"command":"/usr/bin/true"}},"session":{"id":"calm-otter","need":"preferred"}}),
    );
    assert_eq!(start["session"], "calm-otter", "{start}");
    host.call("release", json!({"accept":["servers"]}));
    assert_eq!(asked_for(&mut host, json!({})).2, "1 reject_once");
    assert_eq!(asked_for(&mut host, json!({"ask":muse_read()})).2, "0 allow_once");
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn an_id_alone_cannot_borrow_a_finished_muse_call() {
    let policy = json!({"approve":{"tools":{"docs":["fetch"]}}, "requests":{"permissions":"refuse"}});
    let (mut host, _, config) = with_docs("muse", &MUSE, &policy);
    host.call("release", json!({"accept":["servers"]}));
    for status in ["completed", "failed"] {
        let end = json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":status});
        for said in [json!({"call":muse_read(),"updates":[end]}), json!({"call":muse_read(),"ask":{"status":status}})] {
            let (request, _, chosen) = asked_for(&mut host, said);
            assert_eq!(chosen, "1 reject_once", "{status}");
            assert!(request["tool"]["server"].is_null());
        }
        assert_eq!(asked_for(&mut host, json!({"ask":muse_read()})).2, "0 allow_once");
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn malformed_muse_subagent_data_does_not_hide_a_replacement_call() {
    let policy = json!({"approve":{"tools":{"docs":["fetch"]}}, "requests":{"permissions":"refuse"}});
    let (mut host, _, config) = with_docs("muse", &MUSE, &policy);
    host.call("release", json!({"accept":["servers"]}));
    for invalid in [Value::Null, json!(false), json!("child")] {
        let replace = json!({"sessionUpdate":"tool_call","toolCallId":"t1","name":"bash","title":"Run",
            "_meta":{"dev.muse":{"subagent":invalid}}});
        let (question, _, answer) = asked_for(&mut host, json!({"call":muse_read(),"updates":[replace]}));
        assert_eq!(answer, "1 reject_once");
        assert_eq!(question["tool"]["name"], "bash");
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn muse_can_ask_with_just_the_call_id_but_only_unambiguous_names_can_be_approved() {
    let policy = json!({"approve": {"tools": {"docs": ["fetch"]}}, "requests": {"permissions": "refuse"}});
    let (mut host, begun, config) = with_docs("muse", &MUSE, &policy);
    let applied = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "approve").unwrap();
    assert_eq!(applied["source"], "profile", "{begun}");
    host.call("release", json!({"accept": ["servers"]}));
    for (name, origin, chosen) in [
        ("mcp__docs__fetch", "server", "0 allow_once"),
        ("mcp__Docs__fetch", "server", "1 reject_once"),
        ("mcp__docs__write", "server", "1 reject_once"),
        ("bash", "agent", "1 reject_once"),
        ("mcp__my_docs__fetch", "unknown", "1 reject_once"),
        ("mcp__docs__my-tool", "unknown", "1 reject_once"),
        ("mcp__docs__fetch__10c71b556852", "unknown", "1 reject_once"),
    ] {
        let call = json!({"name":name,"status":"pending","_meta":{"dev.muse":{"providerToolCallId":"call_1"}}});
        let (asked, _, answer) = asked_for(&mut host, json!({"call":call}));
        assert_eq!(asked["tool"]["origin"], origin, "{asked}");
        assert_eq!(answer, chosen, "{asked}");
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
    for tool in ["my_tool", "my-tool", "a__b"] {
        let policy = json!({"approve":{"tools":{"docs":["fetch", tool]}, "need":"preferred"}});
        let (mut host, begun, config) = with_docs("muse", &MUSE, &policy);
        let applied = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "approve").unwrap();
        assert_eq!(applied["source"], "none", "{begun}");
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
}

#[test]
fn a_tool_to_approve_runs_whenever_it_is_asked_for_and_no_other_does() {
    // Nobody is there who answers for the rest.
    let policy = json!({"approve": {"tools": {"docs": ["read"]}}, "requests": {"permissions": "refuse"}});
    let (mut host, begun, config) = with_docs("claude", &CLAUDE, &policy);
    let approve = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "approve").unwrap();
    assert_eq!(approve["source"], "profile", "{begun}");
    host.call("release", json!({"accept": ["servers"]}));

    let read = claudes("mcp__docs__read");
    for _ in 0..2 {
        let (request, by, chosen) = asked_for(&mut host, json!({"call": read}));
        assert_eq!((&request["to"], &by), (&json!("approve"), &json!("policy")), "each time anew");
        assert_eq!(chosen, "0 allow_once");
    }
    let always = json!(["reject_always", "allow_always", "allow_once"]);
    assert_eq!(asked_for(&mut host, json!({"call": read, "options": always})).2, "2 allow_once", "never for good");
    let given = claude_asks("mcp__docs__read", "docs", "dynamic");
    assert_eq!(asked_for(&mut host, json!({"call": read, "ask": given})).2, "0 allow_once", "the session's");
    assert_eq!(asked_for(&mut host, json!({"call": read, "session": "child:1"})).2, "0 allow_once", "a subagent's too");

    for (why, said) in [
        ("another tool", json!({"call": claudes("mcp__docs__write")})),
        ("another server", json!({"call": claudes("mcp__other__read")})),
        ("its own", json!({"call": claudes("read")})),
        ("a server of the person's", json!({"call": read, "ask": claude_asks("mcp__docs__read", "docs", "user")})),
        ("one written the same", json!({"call": read, "ask": claude_asks("mcp__docs__read", "do/cs", "dynamic")})),
        ("not said whose", json!({"call": {"name": "mcp__docs__read"}})),
        ("only a title", json!({"call": {"rawInput": {"a": 1}}, "ask": {"title": "mcp__docs__read"}})),
        ("another by now", json!({"call": read, "ask": claudes("mcp__other__read")})),
        ("two ways to say yes", json!({"call": read, "options": ["allow_once", "allow_once", "reject_once"]})),
        ("only for good", json!({"call": read, "options": ["allow_always", "reject_once"]})),
    ] {
        let (request, by, chosen) = asked_for(&mut host, said);
        assert_eq!((&request["to"], &by), (&json!("refuse"), &json!("policy")), "{why}");
        assert!(chosen.ends_with("reject_once"), "{why}: {chosen}");
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();

    // The next session has none of it, unless it is asked for again.
    let (mut host, _, config) = with_docs("claude", &CLAUDE, &json!({}));
    host.call("release", json!({"accept": ["servers"]}));
    assert_eq!(asked_for(&mut host, json!({"call": read})).0["to"], "host");
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn a_tool_is_not_approved_where_it_is_not_known_that_the_agent_says_whose_it_is() {
    let approve = |need: &str| json!({"approve": {"tools": {"docs": ["read"]}, "need": need}});
    let read = json!({"call": claudes("mcp__docs__read")});
    let older = ["--named", CLAUDE[1], "--version", "0.100.0"];
    let other_name = ["--named", "other-adapter", "--version", "0.119.2"];
    for (name, args, source) in [
        ("claude", &older[..], "given"),
        ("claude", &other_name[..], "given"),
        ("kimi", &[][..], "none"),
        ("other", &[][..], "none"),
    ] {
        let (host, begun, config) = with_docs(name, args, &approve("required"));
        assert_eq!(begun["data"]["unmet"][0]["requirement"], "approve", "{name}: {begun}");
        host.ended();
        std::fs::remove_dir_all(config).unwrap();

        let (mut host, begun, config) = with_docs(name, args, &approve("preferred"));
        let applied = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "approve").unwrap();
        assert_eq!(applied["source"], source, "{name}: {begun}");
        host.call("release", json!({"accept": ["servers"]}));
        assert_eq!(asked_for(&mut host, read.clone()).0["to"], "host", "{name}");
        // What is only given, the host may take on itself.
        host.call("release", json!({"accept": ["servers", "approve"]}));
        let to = if source == "given" { "approve" } else { "host" };
        assert_eq!(asked_for(&mut host, read.clone()).0["to"], to, "{name}");
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }

    // A newer version is expected: it passes start and release without accept, approves named tools,
    // and never approves a new unknown tool.
    let newer = ["--named", CLAUDE[1], "--version", "0.120.0"];
    let policy = json!({"approve": {"tools": {"docs": ["read"]}}, "requests": {"permissions": "refuse"}});
    let (mut host, begun, config) = with_docs("claude", &newer, &policy);
    let applied = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "approve").unwrap();
    assert_eq!(applied["source"], "expected", "{begun}");
    assert_eq!(host.call("release", json!({"accept": ["servers"]})), json!({}));
    assert_eq!(asked_for(&mut host, read.clone()).0["to"], "approve");
    for unknown in [
        json!({"call": claudes("BrandNewTool")}),
        json!({"call": {"name": "brand_new_tool"}}),
        json!({"call": claudes("mcp__docs__brand_new")}),
    ] {
        assert_eq!(asked_for(&mut host, unknown).0["to"], "refuse");
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();

    // Under tools on a newer version, a new unknown tool is refused by policy while a listed ask tool reaches the host.
    let newer_modes = ["--named", CLAUDE[1], "--version", "0.120.0", "--modes"];
    let tools_policy = json!({"tools": {"ask": {"docs": ["write"]}}, "inherit": {}});
    let (mut host, begun, config) = with_docs("claude", &newer_modes, &tools_policy);
    let tools = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "tools").unwrap();
    assert_eq!(tools["source"], "expected", "{begun}");
    assert_eq!(host.call("release", json!({"accept": ["servers"]})), json!({}));
    assert_eq!(asked_for(&mut host, json!({"call": claudes("mcp__docs__write")})).0["to"], "host");
    for unknown in [
        json!({"call": claudes("BrandNewTool")}),
        json!({"call": {"name": "brand_new_tool"}}),
        json!({"call": claudes("mcp__docs__brand_new")}),
    ] {
        let (request, by, _) = asked_for(&mut host, unknown);
        assert_eq!((&request["to"], &by), (&json!("refuse"), &json!("policy")));
    }
    host.call("close", json!({}));
    host.ended();
    std::fs::remove_dir_all(config).unwrap();

    // Codex approve is unsure: given on tested and newer versions, waiting for accept at release, and none when older.
    let codex_read =
        json!({"call": {"_meta": {"is_mcp_tool_call": true}, "rawInput": {"server": "docs", "tool": "read"}}});
    for version in ["2.18.0", "9.0.0"] {
        let args = ["--named", CODEX, "--version", version];
        let (mut host, begun, config) = with_docs("codex", &args, &approve("required"));
        let applied = begun["applied"].as_array().unwrap().iter().find(|it| it["requirement"] == "approve").unwrap();
        assert_eq!(applied["source"], "given", "{version}: {begun}");
        assert_eq!(host.refused("release", json!({"accept": ["servers"]})), "unmet", "{version}");
        assert_eq!(host.call("release", json!({"accept": ["servers", "approve"]})), json!({}), "{version}");
        assert_eq!(asked_for(&mut host, codex_read.clone()).0["to"], "approve", "{version}");
        host.call("close", json!({}));
        host.ended();
        std::fs::remove_dir_all(config).unwrap();
    }
    let older_codex = ["--named", CODEX, "--version", "2.16.0"];
    let (host, begun, config) = with_docs("codex", &older_codex, &approve("required"));
    assert_eq!(begun["data"]["unmet"][0]["requirement"], "approve", "{begun}");
    host.ended();
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn a_host_is_told_whose_a_tool_is_and_which_subagent_calls_it() {
    let mut host = Host::started(Way::Headless, &[], json!({}));
    let grok = json!({"_meta": {"x.ai/requestingSessionId": "child:9", "x.ai/tool": {"name": "run_terminal_command"}}});
    let opencode = json!({"name": "bash", "_meta": {"opencode/child-session": {"id": "ses_2", "title": "Helper"}}});
    for (call, name, origin, server, subagent) in [
        (claudes("mcp__docs__fetch"), json!("fetch"), "server", json!("docs"), json!(null)),
        (
            claude_asks("mcp__my_docs__fetch", "my docs", "user"),
            json!("fetch"),
            "other_server",
            json!("my docs"),
            json!(null),
        ),
        (claudes("Bash"), json!("Bash"), "agent", json!(null), json!(null)),
        (grok, json!("run_terminal_command"), "agent", json!(null), json!("child:9")),
        (opencode, json!("bash"), "unknown", json!(null), json!("ses_2")),
        (json!({}), json!(null), "unknown", json!(null), json!(null)),
    ] {
        let content = json!([{"type": "content", "content": {"type": "text", "text": "It is outside the project"}}]);
        let (request, ..) = asked_for(&mut host, json!({"call": call, "ask": {"content": content}}));
        let expected = (&name, &json!(origin), &server, &subagent);
        let told = |tool: &Value| {
            let [name, origin, server, subagent] =
                ["name", "origin", "server", "subagent"].map(|key| tool[key].clone());
            assert_eq!((&name, &origin, &server, &subagent), expected, "{tool}");
        };
        told(&request["tool"]);
        told(host.told.iter().rfind(|told| told["method"] == "tool").map(|told| &told["params"]).unwrap());
        assert!(request["tool"]["content"].to_string().contains("outside the project"), "the reason: {request}");
    }
}

#[test]
fn an_agent_is_started_and_kept_as_it_has_to_be_for_a_list_of_tools() {
    let (mut host, config) = known_as("qwen", &["--modes"]);
    let policy = json!({"tools": {"need": "preferred"}, "inherit": {"need": "preferred"}});
    let begun =
        host.call("start", json!({"protocol": 1, "agent": {"name": "qwen"}, "cwd": folder(), "policy": policy}));
    let mode = begun["applied"].as_array().unwrap().iter().find(|applied| applied["requirement"] == "mode");
    assert_eq!(mode.map(|mode| &mode["source"]), Some(&json!("agent")), "{begun}");
    host.call("release", json!({}));
    host.turn("arguments");
    let arguments = words(&host.told);
    assert!(arguments.starts_with(r#"["--modes","--bare","--exclude-tools""#), "{arguments}");
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    std::fs::remove_dir_all(config).unwrap();
}

/// All that is in `folder` and beneath it: what each file holds, and when each was last changed.
fn all_in(folder: &Path) -> BTreeMap<PathBuf, (SystemTime, Vec<u8>)> {
    let mut all = BTreeMap::from([(folder.to_owned(), (folder.metadata().unwrap().modified().unwrap(), Vec::new()))]);
    for path in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
        if path.is_dir() {
            all.extend(all_in(&path));
        } else {
            all.insert(path.clone(), (path.metadata().unwrap().modified().unwrap(), std::fs::read(&path).unwrap()));
        }
    }
    all
}

#[test]
fn what_the_person_and_the_project_have_is_never_written_to() {
    let root = std::env::temp_dir().join(format!("cadenza-kept-{}", std::process::id()));
    let [home, project, own] = ["home", "project", "own"].map(|name| root.join(name));
    std::fs::create_dir_all(&own).unwrap();
    let write = |path: PathBuf, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let names = ["agy", "claude", "codex", "grok", "opencode", "qwen", "vibe"];
    let agents: Value = names
        .map(|name| (name.to_owned(), json!({"command": fake_agent(), "args": ["--modes"]})))
        .into_iter()
        .collect();
    write(home.join(".config/cadenza/agents.json"), &json!({"agents": agents}).to_string());
    let files = "AGENTS.md CLAUDE.md GEMINI.md QWEN.md opencode.json .claude/settings.json .codex/config.toml \
                 .config/opencode/opencode.json .gemini/settings.json .grok/config.toml .qwen/settings.json \
                 .vibe/config.toml";
    for file in [&home, &project].into_iter().flat_map(|folder| files.split(' ').map(|file| folder.join(file))) {
        write(file, "as it was");
    }
    let before = (all_in(&home), all_in(&project));

    let env = [("HOME", &home), ("XDG_CONFIG_HOME", &home.join(".config")), ("TMPDIR", &own)]
        .map(|(name, path)| (name, path.to_str().unwrap().to_owned()));
    let env = env.each_ref().map(|(name, path)| (*name, &**path));
    let earlier = json!({"id": "calm-otter", "need": "preferred"});
    for (name, session) in names.into_iter().flat_map(|name| [(name, json!(null)), (name, earlier.clone())]) {
        let begin = |need: &str| {
            let mut host = Host::begin_with(Way::Headless, &env);
            let by = if ["agy", "vibe"].contains(&name) { "append" } else { "override" };
            let policy = json!({
                "system_prompt": {"mode": by, "text": "Be brief", "need": need},
                "tools": {"allow": {"host": ["read"]}, "need": need},
                "inherit": {"need": need},
                "turn_off": {"web_search": need, "web_fetch": need, "subagents": need},
                "model": {"value": "fake-2-mini", "locked": true},
            });
            let start = json!({
                "protocol": 1,
                "agent": {"name": name},
                "cwd": project,
                "servers": {"host": {"command": "/usr/bin/true"}},
                "policy": policy,
                "session": session,
            });
            let begun = host.call("start", start);
            (host, begun)
        };
        // Nothing is known of this version, so that it cannot be as it has to.
        let (host, begun) = begin("required");
        assert!(begun["data"]["unmet"].is_array(), "{name}: {begun}");
        host.ended();

        let (mut host, begun) = begin("preferred");
        assert!(begun["session"].is_string(), "{name}: {begun}");
        host.call("release", json!({"accept": ["servers"]}));
        host.turn("permit or never");
        host.call("close", json!({}));
        host.ended();

        let (mut host, _) = begin("preferred");
        host.call("release", json!({"accept": ["servers"]}));
        host.call("prompt", json!({"text": "wait"}));
        host.told("tool", json!({}));
        host.leave();
        host.ended();
    }
    assert_eq!((all_in(&home), all_in(&project)), before);
    assert_eq!(std::fs::read_dir(own).unwrap().count(), 0, "what is made for an agent stays behind");
    std::fs::remove_dir_all(root).unwrap();
}

/// The one that is written down for others to go by.
/// What starts the example of a host in each language: they take the same arguments and print the same.
fn examples() -> [Vec<String>; 4] {
    let at = |file: &str| folder().join("examples").join(file).to_str().unwrap().to_owned();
    let built = PathBuf::from(fake_agent()).with_file_name("host").to_str().unwrap().to_owned();
    [
        vec!["python3".to_owned(), at("host.py")],
        vec!["node".to_owned(), at("host.ts")],
        vec!["go".to_owned(), "run".to_owned(), at("host.go")],
        vec![built],
    ]
}

#[test]
fn a_session_is_driven_the_same_from_every_language() {
    let agent = fake_agent();
    let missing = "agent did not start: Internal error: No such file or directory (os error 2) (failed)";
    let report = ["commands: cadenza", "effort: agent"];
    let sessions: [(&[&str], Vec<&str>, i32); 3] = [
        (
            &["--allow", "--limit", "1", &agent, "permit", "hello", "wait"],
            [&report[..], &[r#"Chose "yes""#, "[finished]", "You said: hello", "[finished]", "", "[cancelled]"]]
                .concat(),
            1,
        ),
        (&[&agent, "permit"], [&report[..], &[r#"Chose "no""#, "[finished]"]].concat(), 0),
        (&["/nowhere/agent", "hello"], vec![missing, "[failed]"], 1),
    ];
    std::thread::scope(|scope| {
        for example in examples() {
            let sessions = &sessions;
            scope.spawn(move || {
                for (args, lines, code) in sessions {
                    let mut command = Command::new(&example[0]);
                    command.args(&example[1..]).args(["--cadenza", env!("CARGO_BIN_EXE_cadenza-acp"), "--command"]);
                    command.args(*args).env_clear().envs(environment()).env("XDG_CONFIG_HOME", "/nowhere");
                    let ran = command.output().unwrap_or_else(|error| panic!("{} is needed: {error}", example[0]));
                    let said = String::from_utf8_lossy(&ran.stdout);
                    assert_eq!(
                        (said.lines().collect::<Vec<_>>(), ran.status.code()),
                        (lines.clone(), Some(*code)),
                        "{example:?}"
                    );
                }
            });
        }
    });
}

#[test]
fn the_example_in_python_fills_in_a_form_with_and_without_a_terminal() {
    let [python, ..] = examples();
    let agent = fake_agent();
    let args = [&python[1], "--cadenza", env!("CARGO_BIN_EXE_cadenza-acp"), "--command", "--allow"];
    let asks = ["--fill", r#"{"branch": "main"}"#, &agent, "permit", "question"];
    let expected = [
        "commands: cadenza",
        "effort: agent",
        r#"Chose "yes""#,
        "[finished]",
        r#"Answer: {"action":"accept","content":{"branch":"main"}}"#,
        "[finished]",
    ];

    let mut command = Command::new(&python[0]);
    command.args([&args[..], &asks].concat()).env_clear().envs(environment()).env("XDG_CONFIG_HOME", "/nowhere");
    let output = command.output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().collect::<Vec<_>>(), expected);

    let mut terminal = Terminal::run_program(&python[0], &[&args[..], &["--beside"], &asks].concat());
    // Only once the client has given the terminal back.
    for line in expected {
        terminal.wait_screen(line);
    }
    assert_eq!(terminal.ended().0, 0);
}

/// What OpenCode announces, by which its subagents are told of in its own way.
const CHILD_UPDATES: [&str; 2] =
    ["--capabilities", r#"{"loadSession": true, "_meta": {"opencode/child-session-updates": true}}"#];

#[test]
fn opencode_child_session_updates_carry_state_tools_and_permissions_under_the_subagent() {
    let mut host = Host::started(Way::Beside, &CHILD_UPDATES, json!({"policy": {"requests": {"permissions": "host"}}}));
    let turn = host.call("prompt", json!({"text": "opencode subagents"}))["turn"].clone();
    let asked = host.told("request", json!({"kind": "permission"}));
    assert_eq!(asked["session"], "ses_child_1", "{asked}");
    assert_eq!(asked["tool"]["id"], "ses_child_1:call_3", "{asked}");
    assert_eq!(asked["tool"]["subagent"], json!(null), "already under the subagent session: {asked}");
    host.terminal().wait("child blocked on permission", |held| {
        held.records.get("agent-1").is_some_and(|record| record.state == "blocked")
    });
    host.call("answer", json!({"request": asked["request"], "option": "yes"}));
    assert_eq!(host.told("turn", json!({"turn": turn, "state": "ended"}))["ending"], "finished");

    let of = |method: &str| -> Vec<Value> {
        host.told.iter().filter(|told| told["method"] == method).map(|told| told["params"].clone()).collect()
    };
    let subagents = of("subagent");
    assert_eq!(
        subagents,
        [
            json!({"session": "sess/root:1", "subagent": "ses_child_1", "title": "Shell Helper", "doing": "working", "turn": 1}),
            json!({"session": "ses_child_1", "subagent": "ses_child_2", "title": "Inner Helper", "doing": "working", "turn": 1}),
            json!({"session": "ses_child_1", "subagent": "ses_child_2", "title": "Inner Helper", "doing": "failed", "why": "Bad request", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "ses_child_3", "title": "Stopped Helper", "doing": "working", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "ses_child_3", "title": "Stopped Helper", "doing": "cancelled", "turn": 1}),
            json!({"session": "sess/root:1", "subagent": "ses_child_1", "title": "Shell Helper", "doing": "finished", "turn": 1}),
        ]
    );
    let tools = of("tool");
    assert!(tools.iter().all(|tool| tool["session"] == "ses_child_1" && tool["subagent"].is_null()), "{tools:?}");
    let said: Vec<_> =
        of("message").into_iter().map(|it| (it["session"].clone(), it["by"].clone(), it["text"].clone())).collect();
    assert_eq!(
        said,
        [
            (json!("ses_child_1"), json!("thought"), json!("Checking.")),
            (json!("ses_child_1"), json!("agent"), json!("Subagent done.")),
            (json!("sess/root:1"), json!("agent"), json!("Main done")),
        ]
    );
    host.terminal().wait_screen("[Shell Helper] Subagent done.");
    host.terminal().wait_root("done Main done");
    host.terminal().wait("child states final", |held| {
        held.records.get("agent-1").is_some_and(|record| record.state == "done")
            && held.records.get("agent-1/agent-2").is_some_and(|record| record.state == "error")
            && !held.records.contains_key("agent-3")
    });
}

#[test]
fn opencode_subagent_permission_survives_the_end_of_the_main_turn() {
    let mut host =
        Host::started(Way::Headless, &CHILD_UPDATES, json!({"policy": {"requests": {"permissions": "host"}}}));
    let turn = host.call("prompt", json!({"text": "opencode subagent after turn"}))["turn"].clone();
    let asked = host.told("request", json!({"kind": "permission"}));
    assert_eq!(asked["session"], "ses_child_bg", "{asked}");
    assert_eq!(host.told("turn", json!({"turn": turn, "state": "ended"}))["ending"], "finished");
    let closed_early = host.told.iter().any(|told| told["method"] == "request_closed");
    assert!(!closed_early, "a subagent's permission survives the main turn ending: {:?}", host.told);
    assert_eq!(host.call("answer", json!({"request": asked["request"], "option": "yes"})), json!({}));
    assert_eq!(host.told("message", json!({"session": "ses_child_bg"}))["text"], "Bg allowed.");
    let finished = host.told("subagent", json!({"subagent": "ses_child_bg", "doing": "finished"}));
    assert_eq!(finished["session"], "sess/root:1");
}

#[test]
fn opencode_child_session_replay_on_load_keeps_ids_and_leaves_nothing_active() {
    let mut host = Host::begin(Way::Beside);
    let begun = host.start(&["--child-history"], json!({"session": {"id": "calm-otter"}}));
    assert_eq!(begun["session"], "calm-otter", "{begun}");

    let history_subagents: Vec<_> =
        host.told.iter().filter(|told| told["method"] == "subagent").map(|told| told["params"].clone()).collect();
    assert_eq!(
        history_subagents,
        [
            json!({"session": "calm-otter", "subagent": "ses_child_1", "title": "Shell Helper", "doing": "working", "history": true}),
            json!({"session": "calm-otter", "subagent": "ses_child_1", "title": "Shell Helper", "doing": "finished", "history": true}),
            json!({"session": "calm-otter", "subagent": "ses_child_old", "title": "Interrupted Helper", "doing": "working", "history": true}),
        ]
    );
    let history_tool =
        host.told.iter().find(|told| told["method"] == "tool" && told["params"]["session"] == "ses_child_1").unwrap();
    assert_eq!(history_tool["params"]["id"], "ses_child_1:call_1");
    assert_eq!(history_tool["params"]["history"], true);
    assert_eq!(history_tool["params"]["subagent"], json!(null));
    host.terminal().wait_screen("[Shell Helper] Past helper output.");
    host.terminal()
        .wait("only root idle after load", |held| held.records.len() == 1 && held.root().as_deref() == Some("idle"));

    // A live follow-up on the same child session ID reuses it without duplicating.
    host.call("release", json!({}));
    assert_eq!(host.turn("opencode subagent followup"), "finished");
    host.terminal().wait_screen("[Shell Helper] Round 2.");
    host.terminal().wait("same child record finished", |held| {
        held.records.get("agent-1").is_some_and(|record| record.state == "done")
            && !held.records.contains_key("agent-2")
            && !held.records.contains_key("agent-3")
    });
}

#[test]
fn opencode_append_prompt_uses_a_private_file_beside_the_persons_config_and_switches_to_acp() {
    let config = std::env::temp_dir().join(format!("cadenza-opencode-append-{}", std::process::id()));
    std::fs::create_dir_all(config.join("cadenza")).unwrap();
    let agents = json!({"agents": {"opencode": {"command": fake_agent(), "args": ["--named", "OpenCode", "--version", "2.6.7"]}}});
    std::fs::write(config.join("cadenza/agents.json"), agents.to_string()).unwrap();

    let user_cfg = r#"{"model":"sim/one","instructions":["/user/extra.md"]}"#;
    let mut host = Host::begin_with(
        Way::Headless,
        &[("XDG_CONFIG_HOME", config.to_str().unwrap()), ("OPENCODE_CONFIG_CONTENT", user_cfg)],
    );
    let policy = json!({"system_prompt": {"mode": "append", "text": "Be brief."}});
    let begun =
        host.call("start", json!({"protocol": 1, "agent": {"name": "opencode"}, "cwd": folder(), "policy": policy}));
    assert_eq!(begun["applied"][0]["requirement"], "system_prompt", "{begun}");
    assert_eq!(begun["applied"][0]["source"], "profile", "{begun}");
    host.call("release", json!({}));

    host.turn("environment");
    let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
    let content: Value = serde_json::from_str(environment["OPENCODE_CONFIG_CONTENT"].as_str().unwrap()).unwrap();
    let instructions = content["instructions"].as_array().unwrap();
    assert_eq!(content["model"], "sim/one");
    assert_eq!(instructions.len(), 2, "{content}");
    assert_eq!(instructions[0], "/user/extra.md");
    let file = PathBuf::from(instructions[1].as_str().unwrap());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Be brief.");
    assert_eq!(environment.get("OPENCODE_CONFIG_DIR"), None, "the person's settings stay");

    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
    assert!(!file.exists(), "the private file is removed when the session ends");
    std::fs::remove_dir_all(config).unwrap();

    // When a future OpenCode announces ACP systemPrompt (append), it restarts and sends it over ACP alone.
    let appends = json!({"systemPrompt": {}});
    let tried = Tried::of("opencode", ["OpenCode", "9.0.0"], &appends, &[], &policy, &[]);
    assert_eq!((tried.source("system_prompt"), tried.starts.len()), ("agent", 2));
    assert_eq!(tried.told("Be brief."), ["protocol"]);

    // Newer OpenCode without ACP announcement uses the private instructions file as `expected`.
    let newer = Tried::of("opencode", ["OpenCode", "2.7.0"], &json!({}), &[], &policy, &[]);
    assert_eq!((newer.source("system_prompt"), newer.starts.len()), ("expected", 1));
    assert_eq!(newer.told("Be brief."), ["start"]);
}

/// A temporary directory that is always removed on drop, even when an assertion fails.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new(prefix: &str) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let path = PathBuf::from("/tmp").join(format!(
            "cdz-{prefix}-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn a_relative_socket_path_still_waits_for_the_host_after_entering_cwd() {
    let policy = json!({"policy": {"on_disconnect": {"wait": 20}}});
    for prefix in ["", "./"] {
        let dir = TempFolder::new("rel");
        let path = dir.path().join("host");
        let listener = Listener(Some(UnixListener::bind(&path).unwrap()), path);
        let relative = format!("{prefix}host");
        let client = headless(&["--host", &relative], &[]).current_dir(dir.path()).spawn().unwrap();
        let mut host = Host::at(listener, Program::Headless(Process(client)));
        let begun = host.start(&[], policy.clone());
        assert!(begun["session"].is_string(), "{relative}: {begun}");
        host.call("release", json!({}));
        assert_eq!(host.turn("hello"), "finished");

        host.leave();
        host.listen();
        let back = host.told("reconnected", json!({}));
        assert_eq!(back["session"], begun["session"], "{relative}: {back}");
        host.call("release", json!({}));
        assert_eq!(host.turn("again"), "finished");
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0, "{relative}");
    }
}

#[test]
fn a_relative_socket_whose_whole_path_is_too_long_refuses_wait_at_start() {
    let root = TempFolder::new("long");
    let deep = root.path().join("a".repeat(40)).join("b".repeat(40)).join("c".repeat(40));
    std::fs::create_dir_all(&deep).unwrap();
    // The test itself needs a short way there to listen.
    let short = root.path().join("short");
    std::os::unix::fs::symlink(&deep, &short).unwrap();
    let begin = |name: &str| {
        let path = short.join(name);
        let listener = Listener(Some(UnixListener::bind(&path).unwrap()), path);
        let client = headless(&["--host", name], &[]).current_dir(&deep).stdin(Stdio::null()).spawn().unwrap();
        Host::at(listener, Program::Headless(Process(client)))
    };

    let mut host = begin("wait");
    let refused = host.start(&[], json!({"policy": {"on_disconnect": {"wait": 20}}}));
    assert_eq!(refused["data"]["reason"], "invalid", "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("cannot be reached again"), "{refused}");
    assert_eq!(host.ended().0, 2);

    let mut host = begin("end");
    let begun = host.start(&[], json!({}));
    assert!(begun["session"].is_string(), "{begun}");
    host.call("close", json!({}));
    assert_eq!(host.ended().0, 0);
}

#[test]
fn the_host_example_fails_when_cadenza_exits_with_an_error() {
    let dir = TempFolder::new("exit7");
    let wrapper = dir.path().join("cadenza-exit-7");
    std::fs::write(&wrapper, format!("#!/bin/sh\n\"{}\" \"$@\"\nexit 7\n", env!("CARGO_BIN_EXE_cadenza-acp"))).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o700)).unwrap();

    let host_bin = PathBuf::from(fake_agent()).with_file_name("host");
    let ran = Command::new(&host_bin)
        .args(["--cadenza", wrapper.to_str().unwrap(), "--command", &fake_agent(), "hello"])
        .env_clear()
        .envs(environment())
        .env("XDG_CONFIG_HOME", "/nowhere")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(said.contains("You said: hello") && said.contains("[finished]"), "{said}");
    assert_eq!(ran.status.code(), Some(1), "host example hid child exit code 7; stdout:\n{said}");
}

#[test]
fn antigravity_under_another_name_is_contained_by_the_file_name_of_its_command() {
    let root = TempFolder::new("agy-alias");
    std::fs::create_dir_all(root.path().join("cadenza")).unwrap();
    std::fs::create_dir_all(root.path().join("opt/x")).unwrap();
    let command = root.path().join("opt/x/agy");
    std::os::unix::fs::symlink(fake_agent(), &command).unwrap();
    let agents = json!({"agents": {"work": {"command": command}}});
    std::fs::write(root.path().join("cadenza/agents.json"), agents.to_string()).unwrap();

    let short = TempFolder::new("short");
    let long = TempFolder::new("long-temporary-folder-for-antigravity-containment");
    for tmp in [None, Some(short.path()), Some(long.path())] {
        let mut env = vec![("XDG_CONFIG_HOME", root.path().to_str().unwrap())];
        if let Some(tmp) = tmp {
            env.push(("TMPDIR", tmp.to_str().unwrap()));
        }
        let mut host = Host::begin_with(Way::Headless, &env);
        host.call("start", json!({"protocol": 1, "agent": {"name": "work"}, "cwd": folder()}));
        host.call("release", json!({}));
        host.turn("environment");
        let environment: Value = serde_json::from_str(&words(&host.told)).unwrap();
        assert_eq!(environment["AGY_CLI_DISABLE_AUTO_UPDATE"], "true");

        host.told.clear();
        host.seen = 0;
        host.turn("temporary folder");
        let temporary = PathBuf::from(words(&host.told));
        if let Some(tmp) = tmp {
            assert_eq!(temporary.parent(), Some(tmp), "{temporary:?}");
        }
        let name = temporary.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("cdz-") && name.len() < 30, "{temporary:?}");
        assert_eq!(std::fs::metadata(&temporary).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(temporary.join("left").exists());
        host.call("close", json!({}));
        assert_eq!(host.ended().0, 0);
        assert!(!temporary.exists(), "the temporary folder stayed behind");
    }
}
