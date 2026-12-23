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
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use support::{FULL_REPLY, TOKEN, Terminal, Wire, fake_agent};

const PATIENCE: Duration = Duration::from_secs(8);
const DOWN: &str = "\x1b[B";
const ENTER: &str = "\r";
const TAB: &str = "\t";

/// Without a terminal, or beside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Headless,
    Beside,
}

const BOTH: [Way; 2] = [Way::Headless, Way::Beside];

/// The program that drives the client. It knows nothing of it but what is written.
struct Host {
    program: Program,
    /// None once it is gone.
    input: Option<Box<dyn Write>>,
    socket: Option<UnixStream>,
    lines: Receiver<Value>,
    /// All it was told besides answers, and how much of that was looked at.
    told: Vec<Value>,
    seen: usize,
    calls: u64,
}

enum Program {
    Headless(Child),
    Beside(Terminal),
}

impl Host {
    fn begin(way: Way) -> Self {
        Self::begin_with(way, &[("XDG_CONFIG_HOME", "/nowhere")])
    }

    /// In an environment that has `env` besides.
    fn begin_with(way: Way, env: &[(&str, &str)]) -> Self {
        let mut socket = None;
        let (program, output, input): (_, Box<dyn Read + Send>, Box<dyn Write>) = match way {
            Way::Headless => {
                let mut command = Command::new(env!("CARGO_BIN_EXE_cadenza-acp"));
                command.arg("--headless").envs(env.iter().copied()).env("OSC7577_TOKEN", TOKEN);
                let pipes = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
                let mut child = pipes.spawn().unwrap();
                let (output, input) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
                (Program::Headless(child), Box::new(output), Box::new(input))
            }
            Way::Beside => {
                let name = format!("cadenza-host-{:?}-{}", std::thread::current().id(), std::process::id());
                let path = std::env::temp_dir().join(name.replace(['(', ')'], ""));
                let listener = UnixListener::bind(&path).unwrap();
                let args = ["--host", path.to_str().unwrap()];
                let terminal = Terminal::run_client(&args, env, Some(FULL_REPLY), "");
                let (stream, _) = listener.accept().unwrap();
                std::fs::remove_file(&path).unwrap();
                socket = Some(stream.try_clone().unwrap());
                (Program::Beside(terminal), Box::new(stream.try_clone().unwrap()), Box::new(stream))
            }
        };
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                sender.send(serde_json::from_str(&line).expect("a message a line")).ok();
            }
        });
        Self { program, input: Some(input), socket, lines, told: Vec::new(), seen: 0, calls: 0 }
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

    /// Goes away without a word.
    fn leave(&mut self) {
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
            Program::Headless(mut child) => {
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
    let all = Command::new("ps").args(["-A", "-o", "command"]).output().unwrap().stdout;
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
    assert!(words(&host.told).contains("/bin/sh"));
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

/// A program that drives the agent known as `name`, which is the fake one with `args`, and its folder.
fn known_as(name: &str, args: &[&str]) -> (Host, PathBuf) {
    // Two tests at the same time are not to share it.
    let test = std::thread::current().name().unwrap_or(name).to_owned();
    let config = std::env::temp_dir().join(format!("cadenza-config-{test}-{}", std::process::id()));
    std::fs::create_dir_all(config.join("cadenza")).unwrap();
    let agents = json!({"agents": {name: {"command": fake_agent(), "args": args}}});
    std::fs::write(config.join("cadenza/agents.json"), agents.to_string()).unwrap();
    (Host::begin_with(Way::Headless, &[("XDG_CONFIG_HOME", config.to_str().unwrap())]), config)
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
        let test = std::thread::current().name().unwrap_or(name).to_owned();
        let root = std::env::temp_dir().join(format!("cadenza-tried-{test}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("cadenza")).unwrap();
        let [starts, log] = ["starts", "log"].map(|name| root.join(name).to_str().unwrap().to_owned());
        let write = |name: &str, what: &Value| std::fs::write(root.join("cadenza").join(name), what.to_string());
        // Of the environment only what is an agent's: the rest may hold the keys of whoever runs this.
        let own = "env | grep -E '^(CODEX_CONFIG|OPENCODE_[A-Z_]+|QWEN_SYSTEM_MD|VIBE_[A-Z_]+)='";
        let start = format!(r#"{{ echo "$@"; {own}; echo ====; }} >> '{starts}'; exec '{}' "$@""#, fake_agent());
        let can = json!({"loadSession": true, "sessionCapabilities": sessions}).to_string();
        let args =
            ["-c", &start, "sh", "--named", named[0], "--version", named[1], "--capabilities", &can, "--log", &log];
        let args = [&args[..], more].concat();
        write("agents.json", &json!({"agents": {name: {"command": "/bin/sh", "args": args}}})).unwrap();

        write("checked.json", &json!({"checked": checked})).unwrap();

        let mut host = Host::begin_with(Way::Headless, &[("XDG_CONFIG_HOME", root.to_str().unwrap())]);
        let start = json!({"protocol": 1, "agent": {"name": name}, "cwd": folder(), "policy": policy});
        let begun = host.call("start", start);
        if begun["session"].is_string() {
            assert_eq!(host.call("release", json!({})), json!({}), "{begun}");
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

    /// Every way in which the last process was told `text`: at its start, beside the protocol, or by it.
    fn told(&self, text: &str) -> Vec<&'static str> {
        let opened = self.sent.iter().filter(|sent| sent["method"] == "session/new").collect::<Vec<_>>();
        assert!(opened.len() <= 1, "{opened:?}");
        let [meta, prompt] = ["_meta", "systemPrompt"]
            .map(|field| opened.iter().any(|opened| opened["params"][field].to_string().contains(text)));
        let last = self.starts.last().unwrap();
        // Some are given a file with it, and the others the text.
        let is_started_so = ["model_instructions_file", "QWEN_SYSTEM_MD", "VIBE_DEFAULT_AGENT", text]
            .iter()
            .any(|sign| last.contains(sign));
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
        ("codex", [CODEX, "2.17.1"], &appends, "unmet", "given", "start", 1),
        ("codex", [CODEX, "2.17.1"], &nothing, "unmet", "given", "start", 1),
        ("codex", ["another-codex", "2.17.0"], &nothing, "unmet", "given", "start", 1),
        ("opencode", ["OpenCode", "9.0.0"], &overrides, "agent", "agent", "protocol", 2),
        ("qwen", ["qwen-code", "9.0.0"], &overrides, "agent", "agent", "protocol", 2),
        ("vibe", ["mistral-vibe", "9.0.0"], &appends, "agent", "agent", "protocol", 2),
        ("vibe", ["mistral-vibe", "9.0.0"], &nothing, "unmet", "none", "start", 1),
        // What goes along with the session is known in time: there is no need to start them again.
        ("agy", ["Antigravity ACP Server", "9.0.0"], &appends, "agent", "agent", "protocol", 1),
        ("agy", ["Antigravity ACP Server", "9.0.0"], &nothing, "unmet", "given", "meta", 1),
        ("grok", ["", "9.0.0"], &overrides, "agent", "agent", "protocol", 1),
        ("grok", ["", "9.0.0"], &appends, "unmet", "given", "meta", 1),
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
                assert!(tried.sent.iter().all(|sent| sent["method"] == "initialize"), "{case}");
            } else {
                assert_eq!(tried.told("Be brief").join(" and "), way, "{case}");
            }
        }
    }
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
    let tried = |need: &str, checked: &[Value]| {
        let policy = json!({"system_prompt": {"mode": "override", "text": "Be brief", "need": need}});
        Tried::of("codex", [CODEX, "2.17.1"], &json!({}), &[], &policy, checked)
    };
    let way = tried("preferred", &[]).begun["agent"]["way"].clone();
    for (way, version, met, required, preferred) in [
        (&way, "2.17.1", json!(["system_prompt"]), "profile", "profile"),
        (&way, "2.17.2", json!(["system_prompt"]), "unmet", "given"),
        (&way, "2.17.1", json!([]), "unmet", "given"),
        // It was checked with a Cadenza that told it in another way.
        (&json!("0123456789abcdef"), "2.17.1", json!(["system_prompt"]), "unmet", "given"),
    ] {
        let checked = [json!({"agent": "codex", "name": CODEX, "version": version, "way": way, "met": met})];
        assert_eq!(tried("required", &checked).source("system_prompt"), required, "{checked:?}");
        assert_eq!(tried("preferred", &checked).source("system_prompt"), preferred, "{checked:?}");
    }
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
    assert!(known.starts[0].contains(r#""multi_agent":false"#), "{:?}", known.starts);
    let (sources, new) = tried("2.17.1", "required", &[]);
    assert_eq!((sources[..2].concat(), new.sent.len()), ("unmetunmet".to_owned(), 1), "it is only greeted");
    assert_eq!(tried("2.17.1", "preferred", &[]).0, ["given", "given", "none"]);

    let way = known.begun["agent"]["way"].as_str().unwrap();
    let checked =
        json!({"agent": "codex", "name": CODEX, "version": "2.17.1", "way": way, "met": ["turn_off.subagents"]});
    assert_eq!(tried("2.17.1", "preferred", &[checked]).0, ["given", "profile", "none"], "each is checked by itself");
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
                    command.args(*args).env("XDG_CONFIG_HOME", "/nowhere");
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
    let output = command.args([&args[..], &asks].concat()).env("XDG_CONFIG_HOME", "/nowhere").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).lines().collect::<Vec<_>>(), expected);

    let mut terminal = Terminal::run_program(&python[0], &[&args[..], &["--beside"], &asks].concat());
    // Only once the client has given the terminal back.
    for line in expected {
        terminal.wait_screen(line);
    }
    assert_eq!(terminal.ended().0, 0);
}
