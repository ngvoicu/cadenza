//! An ACP agent that does what the prompt names, for the tests and to try the client with:
//! `cargo run --example fake_agent` is started by `cadenza-acp -- target/debug/examples/fake_agent`.
//!
//! It writes the protocol's JSON by hand, so that it checks the client against the protocol and
//! not against the library the client is built with.
//!
//! `--auth` makes it want a sign-in before it opens a session, by a browser, and `--auth-in <file>`
//! one by a command of its own, that asks for a code and leaves the file once it is right. That one it
//! offers only to a client that runs such commands, and with `--auth-unasked` to any, as Kimi does.
//! `--slow` makes it tell of a session a while before it opens it, as Devin does. `--modes` makes it
//! tell of modes in the protocol's older way, as Grok does. `--capabilities <json>` is what it says it
//! can do, and `--log <file>` where it writes down what it is sent. `--named <name>` and `--version <version>`
//! are what it says it is. `--no-prompt` makes it open no session with a system prompt, whatever it said.

#![allow(clippy::expect_used, reason = "a client that breaks the protocol is to fail loudly")]

use std::io::{BufRead as _, Write as _};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

/// The session that `session/new` opens first. Each one after it has a number of its own.
const FIRST: &str = "sess/root:1";
/// A session of before, that `session/load` opens again.
const EARLIER: &str = "calm-otter";
/// Another earlier session whose subagent is replayed in Grok's `_x.ai/session/update` form.
const XAI_EARLIER: &str = "xai-earlier";
/// The session of a subagent, as Antigravity puts it in front of the ids of that one's calls.
const CHILD: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

const MARKDOWN: &str = "\
## What was wrong

`take_word` read **past the end** of the text. See [the ACP docs](https://agentclientprotocol.com/protocol/v1/overview), \
or https://github.com/openai/codex/issues/1.

1. The length is now *checked*:

   ```rust
   // Never past the end.
   fn take_word(input: &str, len: usize) -> &str {
       let end = len.min(input.len());
       &input[..end]
   }
   ```

2. The tests cover it:
   - an empty text
   - a word that ends ~~before~~ with the text

| Test | Before | After |
|---|:-:|--:|
| `empty` | failed | 1 ms |
| `last word` | failed | 2 ms |

> Nothing else uses it.
";

/// The session that is open.
static CURRENT: Mutex<String> = Mutex::new(String::new());

fn current() -> String {
    CURRENT.lock().expect("no panic in it").clone()
}

fn open(session: &str) {
    *CURRENT.lock().expect("no panic in it") = session.to_owned();
}

/// What follows `name` among the arguments.
fn argument(name: &str) -> Option<String> {
    std::env::args().skip_while(|arg| arg != name).nth(1)
}

struct Agent {
    messages: Receiver<Value>,
    signed_in: bool,
    next_id: u64,
    model: String,
    effort: String,
    /// Whether it may ask for a form to be filled in.
    has_forms: bool,
    /// Whether the client asked for OpenCode's child-session updates.
    child_updates: bool,
    /// The names and programs of the servers the last session was given.
    servers: String,
    /// How many sessions were opened anew.
    opened: usize,
    /// The session whose subagent works on after the turn.
    behind: Option<String>,
}

/// The modes there are. Every session is in the first one when it is opened, an earlier one too.
fn modes() -> Option<Value> {
    let mode = |id: &str, name: &str| json!({"id": id, "name": name});
    let all = [mode("default", "Agent"), mode("plan", "Plan"), mode("ask", "Ask")];
    std::env::args().any(|arg| arg == "--modes").then(|| json!({"currentModeId": "default", "availableModes": all}))
}

/// Signs the person in where they run it, as the agent's command for that does.
fn sign_in(file: &str) -> std::process::ExitCode {
    assert_eq!(std::env::var_os("OSC7577_TOKEN"), None, "it is for the client alone");
    assert_eq!(std::env::var("FAKE_SIGN_IN").as_deref(), Ok("yes"), "what the method adds to the environment");
    writeln!(std::io::stdout(), "The code?").expect("a terminal");
    let code = std::io::stdin().lines().next().and_then(Result::ok);
    if code.as_deref() != Some("right") {
        return std::process::ExitCode::FAILURE;
    }
    std::fs::write(file, "").expect("a file");
    std::process::ExitCode::SUCCESS
}

fn main() -> std::process::ExitCode {
    if std::env::args().any(|arg| arg == "--sign-in") {
        return sign_in(&argument("--auth-in").expect("where to leave that it is done"));
    }
    let (sender, messages) = channel();
    std::thread::spawn(move || {
        let mut log = argument("--log").map(|log| std::fs::File::create(log).expect("a file"));
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            log.iter_mut().for_each(|log| writeln!(log, "{line}").expect("written down"));
            if sender.send(serde_json::from_str(&line).expect("a message")).is_err() {
                return;
            }
        }
    });
    let signed_in = !std::env::args().any(|arg| arg == "--auth");
    let (model, effort) = ("fake-1".to_owned(), "high".to_owned());
    let mut agent = Agent {
        messages,
        signed_in,
        next_id: 100,
        model,
        effort,
        has_forms: false,
        child_updates: false,
        servers: String::new(),
        opened: 0,
        behind: None,
    };
    while let Ok(message) = agent.messages.recv() {
        agent.signed_in &= argument("--auth-in").is_none_or(|file| std::path::Path::new(&file).exists());
        agent.answer(&message);
        agent.signed_in |= argument("--auth-in").is_some();
    }
    std::process::ExitCode::SUCCESS
}

fn write(message: Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{message}").and_then(|()| out.flush()).ok();
}

fn respond(id: &Value, result: Value) {
    write(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn fail(id: &Value, code: i32, message: &str) {
    write(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
}

fn update(session: &str, update: Value) {
    write(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
}

/// What Codex sends instead of a tool when a server of the session did not start.
fn server_failed(session: &str, server: &str) {
    let id = format!("mcp_startup.{server}.6bb5d4f4-1f19-474d-bf2f-6d894f39de19");
    let content = json!({"type": "content", "content": {"type": "text", "text": "Command not found"}});
    update(
        session,
        json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": "other",
        "title": format!("mcp__{server}__startup"), "status": "failed", "content": [content]}),
    );
}

fn say(text: &str) {
    update(&current(), json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}));
}

fn subagent(parent: &str, id: &str, title: &str, state: Value) {
    update(parent, json!({"sessionUpdate": "subagent_update", "sessionId": id, "title": title, "state": state}));
}

fn xai_notify(method: &str, session: &str, update: Value) {
    write(json!({"jsonrpc": "2.0", "method": method, "params": {"sessionId": session, "update": update}}));
}

/// An MCP server elicitation form as Grok asks for it over `_x.ai/mcp/elicit`.
fn mcp_elicit(tool_call_id: &str) -> Value {
    json!({
        "sessionId": current(),
        "toolCallId": tool_call_id,
        "serverName": "host",
        "message": "Deploy settings",
        "mode": "form",
        "requestedSchema": {
            "type": "object",
            "properties": {
                "env": {"type": "string", "title": "Environment", "enum": ["dev", "prod"]},
                "replicas": {"type": "integer", "title": "Replicas", "minimum": 1, "maximum": 10},
                "confirm": {"type": "boolean", "title": "Confirm", "default": false},
            },
            "required": ["env"],
        },
    })
}

fn child_status(root: &str, parent: &str, child: &str, depth: u32, title: &str, status: &str, error: Option<Value>) {
    let mut params = json!({
        "rootSessionId": root,
        "childSessionId": child,
        "parentSessionId": parent,
        "depth": depth,
        "title": title,
        "type": "status",
        "status": status,
    });
    if let Some(error) = error {
        params["error"] = error;
    }
    write(json!({"jsonrpc": "2.0", "method": "opencode/session/child_update", "params": params}));
}

fn child_update(root: &str, parent: &str, child: &str, depth: u32, title: &str, mut inner: Value) {
    inner["_meta"] =
        json!({"opencode/child-session": {"id": child, "parentID": parent, "depth": depth, "title": title}});
    write(json!({
        "jsonrpc": "2.0",
        "method": "opencode/session/child_update",
        "params": {
            "rootSessionId": root,
            "childSessionId": child,
            "parentSessionId": parent,
            "depth": depth,
            "title": title,
            "type": "update",
            "update": inner,
        },
    }));
}

/// Two questions as Grok puts them, the first with these choices.
fn own_question(environments: &Value) -> Value {
    let options = |labels: &Value| -> Vec<Value> {
        let labels = labels.as_array().expect("a list").iter();
        labels.map(|label| json!({"label": label, "description": ""})).collect()
    };
    json!({"sessionId": current(), "toolCallId": "q1", "mode": "default", "questions": [
        {"question": "Which environment?", "options": options(environments), "multiSelect": false},
        {"question": "Which checks?", "options": options(&json!(["Format", "Tests"])), "multiSelect": true},
    ]})
}

fn commands(session: &str) {
    let command = |name: &str, description: &str| json!({"name": name, "description": description});
    let mut plan = command("plan", "Plan without changing anything");
    plan["input"] = json!({"hint": "[what to plan]"});
    let commands = json!([command("compact", "Shorten the conversation"), plan, command("model", "The agent's own")]);
    update(session, json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}));
}

/// What the session of before had in it.
fn earlier() {
    let chunk = |kind: &str, text: &str| {
        update(EARLIER, json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
    };
    chunk("user_message_chunk", "Mend ");
    chunk("user_message_chunk", "the parser");
    if let Some(history) = argument("--earlier-call") {
        update(EARLIER, serde_json::from_str(&history).expect("a tool call"));
    }
    if std::env::args().any(|arg| arg == "--child-history") {
        child_status(EARLIER, EARLIER, "ses_child_1", 1, "Shell Helper", "created", None);
        child_status(EARLIER, EARLIER, "ses_child_1", 1, "Shell Helper", "running", None);
        child_update(
            EARLIER,
            EARLIER,
            "ses_child_1",
            1,
            "Shell Helper",
            json!({"sessionUpdate": "tool_call", "toolCallId": "ses_child_1:call_1", "name": "shell",
                "title": "Shell Helper: echo ok", "kind": "execute", "status": "completed"}),
        );
        child_update(
            EARLIER,
            EARLIER,
            "ses_child_1",
            1,
            "Shell Helper",
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Past helper output."}}),
        );
        child_status(EARLIER, EARLIER, "ses_child_1", 1, "Shell Helper", "completed", None);
        // One whose history stopped while running must not stay active after load.
        child_status(EARLIER, EARLIER, "ses_child_old", 1, "Interrupted Helper", "running", None);
    } else {
        subagent(EARLIER, "child:9", "Reviewer", json!({"state": "running"}));
    }
    let call = json!({"sessionUpdate": "tool_call", "toolCallId": "e1", "title": "cargo test", "status": "completed"});
    update(EARLIER, call);
    chunk("agent_message_chunk", "It is **mended**.");
    chunk("user_message_chunk", "Thanks");
    chunk("agent_message_chunk", "Any time.");
}

/// A file that is read, one that is changed, and a command that is run.
fn tools() {
    let written = |text: &str| json!([{"type": "content", "content": {"type": "text", "text": text}}]);
    let place = json!([{"path": "/work/src/parser.rs"}]);
    let body = |end: &str| {
        format!(
            "fn take_word(input: &str) -> &str {{\n    let start = 0;\n    let end = {end};\n    &input[start..end]\n}}\n"
        )
    };
    let diff = json!([{"type": "diff", "path": "/work/src/parser.rs",
        "oldText": body("start + len"), "newText": body("(start + len).min(input.len())")}]);
    let tests: String = (1..=8).map(|n| format!("test parser::case_{n} ... ok\n")).collect();
    for (id, kind, title, places, content) in [
        ("w1", "read", "Read src/parser.rs:40-88", place.clone(), written("40 lines")),
        ("w2", "edit", "Edit src/parser.rs", place, diff),
        ("w3", "execute", "cargo test parser", json!([]), written(&tests)),
    ] {
        update(
            &current(),
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": kind, "title": title,
            "status": "in_progress", "locations": places}),
        );
        pause();
        update(
            &current(),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
            "content": content}),
        );
    }
}

/// The names of `given`, each with the program it is and what that is told.
fn servers(given: &Value) -> String {
    let server =
        |server: &Value| format!("{} {} {} {}", server["name"], server["command"], server["args"], server["env"]);
    given.as_array().expect("servers").iter().map(server).collect::<Vec<_>>().join(", ")
}

fn pause() {
    std::thread::sleep(Duration::from_millis(50));
}

impl Agent {
    fn answer(&mut self, message: &Value) {
        let id = &message["id"];
        match message["method"].as_str() {
            Some("initialize") => {
                let capabilities = &message["params"]["clientCapabilities"];
                assert!(capabilities["subagents"].is_object() && capabilities["session"]["notices"].is_object());
                assert_eq!(capabilities["_meta"]["cognition.ai/subagentSupport"], true);
                self.has_forms = capabilities["elicitation"]["form"].is_object();
                self.child_updates = capabilities["_meta"]["opencode/child-session-updates"] == true;
                let has = |name: &str| std::env::args().any(|arg| arg == name);
                let may_command = capabilities["auth"]["terminal"] == true || has("--auth-unasked");
                let by_command = argument("--auth-in").filter(|_| may_command).map(|_| {
                    json!({"type": "terminal", "id": "code", "name": "Sign in with a code",
                        "args": ["--sign-in"], "env": {"FAKE_SIGN_IN": "yes"}})
                });
                let by_browser = has("--auth") || argument("--auth-in").is_none();
                let by_browser = by_browser.then(|| json!({"id": "browser", "name": "Sign in with a browser"}));
                let methods: Vec<Value> = by_command.into_iter().chain(by_browser).collect();
                let all = json!({"loadSession": true, "sessionCapabilities": {"list": {}, "close": {}}});
                let capabilities = argument("--capabilities")
                    .map_or(all, |capabilities| serde_json::from_str(&capabilities).expect("capabilities"));
                let mut greeting = json!({"protocolVersion": 1, "agentCapabilities": capabilities,
                    "authMethods": methods});
                match argument("--only-version") {
                    Some(version) => greeting["_meta"] = json!({"agentVersion": version}),
                    None => {
                        let or = |name: &str, other: &str| argument(name).unwrap_or_else(|| other.to_owned());
                        greeting["agentInfo"] =
                            json!({"name": or("--named", "fake-agent"), "version": or("--version", "1.0")});
                    }
                }
                respond(id, greeting);
            }
            Some("session/new" | "session/load")
                if (message["params"].get("systemPrompt").is_some() || message["params"].get("_meta").is_some())
                    && std::env::args().any(|arg| arg == "--no-prompt") =>
            {
                fail(id, -32602, "No system prompt here");
            }
            Some("session/new") if self.signed_in => {
                self.servers = servers(&message["params"]["mcpServers"]);
                let left = self.behind.take();
                left.iter().for_each(|left| self.go_on(left));
                self.opened += 1;
                open(&format!("sess/root:{}", self.opened));
                commands(&current());
                if let Some(server) = argument("--server-on-open") {
                    server_failed(&current(), &server);
                }
                if std::env::args().any(|arg| arg == "--slow") {
                    update(
                        &current(),
                        json!({"sessionUpdate": "config_option_update", "configOptions": self.options()}),
                    );
                    std::thread::sleep(Duration::from_millis(500));
                }
                respond(id, json!({"sessionId": current(), "configOptions": self.options(), "modes": modes()}));
                left.iter().for_each(|left| self.go_on(left));
            }
            Some("session/load") if message["params"]["sessionId"] == EARLIER => {
                self.servers = servers(&message["params"]["mcpServers"]);
                open(EARLIER);
                earlier();
                respond(id, json!({"configOptions": self.options(), "modes": modes()}));
                commands(EARLIER);
            }
            Some("session/load") if message["params"]["sessionId"] == XAI_EARLIER => {
                self.servers = servers(&message["params"]["mcpServers"]);
                open(XAI_EARLIER);
                let chunk = |session: &str, kind: &str, text: &str| {
                    update(session, json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
                };
                chunk(XAI_EARLIER, "user_message_chunk", "Check it");
                xai_notify(
                    "_x.ai/session/update",
                    XAI_EARLIER,
                    json!({
                        "sessionUpdate": "subagent_spawned",
                        "subagent_id": "xai:old",
                        "parent_session_id": XAI_EARLIER,
                        "child_session_id": "xai:old",
                        "subagent_type": "general-purpose",
                        "description": "Check drawings",
                    }),
                );
                xai_notify(
                    "_x.ai/session/update",
                    XAI_EARLIER,
                    json!({
                        "sessionUpdate": "subagent_finished",
                        "subagent_id": "xai:old",
                        "child_session_id": "xai:old",
                        "status": "completed",
                    }),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    XAI_EARLIER,
                    json!({"sessionUpdate": "background_tasks", "tasks": []}),
                );
                update(
                    "xai:old",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "xc1", "title": "host__draw", "status": "completed"}),
                );
                chunk("xai:old", "agent_message_chunk", "Looks right.");
                chunk(XAI_EARLIER, "agent_message_chunk", "Done.");
                respond(id, json!({"configOptions": self.options(), "modes": modes()}));
                commands(XAI_EARLIER);
            }
            Some("session/load") => fail(id, -32002, "No such session"),
            Some("session/list") => {
                let session = |id: &str, title: &str, at: &str| json!({"sessionId": id, "cwd": message["params"]["cwd"], "title": title, "updatedAt": at});
                let sessions = json!([
                    session(FIRST, "The one that is open", "2026-05-06T10:00:00Z"),
                    session("lost-fox", "Lost for good", "2026-01-02T10:00:00Z"),
                    session(EARLIER, "Mend the parser", "2026-03-04T10:00:00+02:00")
                ]);
                respond(id, json!({"sessions": sessions}));
            }
            Some("session/close") => respond(id, json!({})),
            Some("session/set_config_option") => {
                if let Some(server) = argument("--server-on-set") {
                    server_failed(&current(), &server);
                }
                let value = message["params"]["value"].as_str().expect("a value").to_owned();
                match message["params"]["configId"].as_str() {
                    _ if value == "locked" => return fail(id, -32602, "Not in your plan"),
                    Some("model") => self.model = value,
                    _ => self.effort = value,
                }
                respond(id, json!({"configOptions": self.options()}));
            }
            Some("session/set_mode") => match message["params"]["modeId"].as_str() {
                Some("ask") => fail(id, -32602, "Not in your plan"),
                _ => respond(id, json!({})),
            },
            Some("session/new") => fail(id, -32000, "Authentication required"),
            Some("authenticate") => {
                assert_eq!(message["params"]["methodId"], "browser", "one by a command is not for the agent");
                self.signed_in = true;
                argument("--auth-in").iter().for_each(|file| std::fs::write(file, "").expect("a file"));
                respond(id, json!({}));
            }
            Some("session/prompt") => {
                let prompt = message["params"]["prompt"][0]["text"].as_str().expect("a prompt").to_owned();
                let session = message["params"]["sessionId"].as_str().expect("a session");
                self.turn(id, session, &prompt);
            }
            _ => {}
        }
    }

    /// How the session is set up. One of its models has no effort to choose.
    fn options(&self) -> Value {
        let select = |id: &str, name: &str, current: &str, values: &[(&str, &str)]| {
            let values: Vec<Value> = values.iter().map(|(value, name)| json!({"value": value, "name": name})).collect();
            json!({"id": id, "name": name, "category": id, "type": "select", "currentValue": current, "options": values})
        };
        let models = [("fake-1", "Fake 1"), ("fake-2-mini", "Fake 2 Mini"), ("locked", "Fake 3")];
        let mut options = vec![select("model", "Model", &self.model, &models)];
        if self.model != "fake-2-mini" {
            options.push(select("thought_level", "Effort", &self.effort, &[("low", "Low"), ("high", "High")]));
        }
        json!(options)
    }

    fn turn(&mut self, id: &Value, session: &str, prompt: &str) {
        let mut reason = "end_turn";
        match prompt {
            "work" => {
                for (first, second) in [("in_progress", "pending"), ("completed", "in_progress")] {
                    let entry = |content, status| json!({"content": content, "priority": "medium", "status": status});
                    let entries = [entry("Read the code", first), entry("Mend it", second)];
                    update(&current(), json!({"sessionUpdate": "plan", "entries": entries}));
                    pause();
                }
                tools();
                update(
                    &current(),
                    json!({"sessionUpdate": "usage_update", "used": 26_400, "size": 272_000,
                    "cost": {"amount": 0.0761, "currency": "USD"}}),
                );
                say("Mended.\nIt was a typo.");
            }
            _ if let Some(server) = prompt.strip_prefix("fail server ") => server_failed(&current(), server),
            _ if let Some(server) = prompt.strip_prefix("child failed server ") => {
                server_failed("child:1", server);
                subagent(&current(), "child:1", "Helper", json!({"state": "running"}));
            }
            "servers" => say(&format!("Given: {}", self.servers)),
            "arguments" => say(&json!(std::env::args().skip(1).collect::<Vec<_>>()).to_string()),
            _ if let Some(sent) = prompt.strip_prefix("updates ") => {
                for item in serde_json::from_str::<Vec<Value>>(sent).expect("a list of session updates") {
                    update(&current(), item);
                }
            }
            "environment" => {
                let all = std::env::vars().filter(|(name, _)| {
                    name == "MUSE_DISABLE_APPROVAL_JUDGE"
                        || ["AGY_", "OPENCODE_", "QWEN_", "OSC"].iter().any(|of| name.starts_with(of))
                });
                say(&json!(all.collect::<std::collections::BTreeMap<_, _>>()).to_string());
            }
            // Where it writes what is temporary, with something left there.
            "temporary folder" => {
                let folder = std::env::var("TMPDIR").unwrap_or_default();
                std::fs::write(std::path::Path::new(&folder).join("left"), "").expect("it can write there");
                say(&folder);
            }
            // As Antigravity does when the work is cancelled: it says that the call of its subagent failed,
            // and goes on waiting for the permission.
            "stop an antigravity subagent" => {
                let call = format!("{CHILD}:call_1");
                let tool = json!({"toolCallId": call, "title": "touch x"});
                update(&current(), json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": "touch x"}));
                self.request_permission(&current(), &tool);
                self.until_cancelled();
                update(
                    &current(),
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": call, "status": "failed"}),
                );
                reason = "cancelled";
            }
            "warn" => {
                let chunk = |text: &str| {
                    let content = json!({"type": "text", "text": text});
                    update(
                        &current(),
                        json!({"sessionUpdate": "agent_message_chunk", "messageId": "m1", "content": content}),
                    );
                };
                // What it says of its own is another message than the answer.
                say("Nothing is known of this model.\n");
                chunk("It is ");
                let notice = json!({"sessionUpdate": "notice", "severity": "warning", "title": "The network is slow",
                    "description": "Trying again"});
                update(&current(), notice);
                chunk("mended.");
            }
            "begin" => update(&current(), json!({"sessionUpdate": "current_mode_update", "currentModeId": "default"})),
            "permit a long one" => {
                let command: String = (1..=40).map(|n| format!("rm part-{n}\n")).collect();
                let tool = json!({"toolCallId": "t1", "title": "Ran rm", "rawInput": {"command": command}});
                self.request_permission(&current(), &tool);
                self.response();
            }
            asked @ ("permit" | "permit late" | "permit or never") => {
                if asked == "permit late" {
                    // The person is at something else by then.
                    std::thread::sleep(Duration::from_millis(400));
                }
                // The question says only which call it is about, as Devin's does.
                let command = json!({"command": "cargo publish --token \"$TOKEN\""});
                update(
                    &current(),
                    json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "cargo publish",
                    "kind": "execute", "rawInput": command}),
                );
                let tool = json!({"toolCallId": "t1"});
                match asked {
                    "permit or never" => self.request_choice(&current(), &tool, "never", "reject_always"),
                    _ => self.request_permission(&current(), &tool),
                };
                reason = match self.response() {
                    Some(answer) if answer["outcome"]["outcome"] == "selected" => {
                        say(&format!("Chose {}", answer["outcome"]["optionId"]));
                        "end_turn"
                    }
                    _ => "cancelled",
                };
            }
            "permit twice" => {
                for _ in 0..2 {
                    self.request_permission(&current(), &json!({"toolCallId": "t1", "title": "ls"}));
                }
                self.response();
                self.response();
                say("Both answered");
            }
            "withdraw" => {
                let asked = self.request_permission(&current(), &json!({"toolCallId": "t1", "title": "ls"}));
                pause();
                write(json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": asked}}));
                self.response();
                say("Never mind");
            }
            "question" if !self.has_forms => say("Nobody to ask"),
            "question" | "question unasked" => {
                let schema = json!({
                    "type": "object",
                    "properties": {
                        "branch": {"type": "string", "title": "Branch"},
                        "push": {"type": "boolean", "title": "Push"},
                    },
                    "required": ["branch"],
                });
                let params = json!({
                    "sessionId": current(), "mode": "form", "message": "Which branch?", "requestedSchema": schema,
                });
                self.request("elicitation/create", params);
                let answer = self.response().expect("an answer");
                say(&format!("Answer: {}", answer));
            }
            // As Claude puts several questions: the text of each is only in what is said of its field.
            "described question" => {
                let choice = |name: &str, about: &str| json!({"const": name, "title": name, "description": about});
                let schema = json!({"type": "object", "properties": {
                    "question_0": {"type": "string", "title": "Where", "description": "Which environment?",
                        "oneOf": [choice("Staging", "The test servers"), choice("Production", "")]},
                    "question_1": {"type": "array", "title": "Checks", "description": "Which checks?",
                        "items": {"anyOf": [choice("Format", "rustfmt"), choice("Tests", "All of them")]}},
                }});
                let message = "Please answer the following questions.";
                let params =
                    json!({"sessionId": current(), "mode": "form", "message": message, "requestedSchema": schema});
                self.request("elicitation/create", params);
                let answer = self.response().expect("an answer");
                say(&format!("Answer: {answer}"));
            }
            // As Devin asks for what it needs to set up its cloud machines.
            "cloud setup" => {
                let schema = json!({"type": "object", "properties": {"token": {"type": "string"}}});
                let params = json!({"sessionId": current(), "mode": "form", "message": "Secrets",
                    "requestedSchema": schema, "_meta": {"cognition.ai/cloudSetupSecretValues": {}}});
                self.request("elicitation/create", params);
                let answer = self.response().expect("an answer");
                say(&format!("Answer: {answer}"));
            }
            // As Devin asks to leave its plan mode: more than one answer of once, and one of them is bypass.
            "leave plan" => {
                let options = json!([
                    {"optionId": "plan_bypass", "name": "Yes, implement plan and bypass permissions", "kind": "allow_once"},
                    {"optionId": "plan_normal", "name": "Yes, implement plan", "kind": "allow_once"},
                    {"optionId": "no", "name": "No", "kind": "reject_once"},
                ]);
                let tool = json!({"toolCallId": "t1", "title": "Exit plan mode"});
                let params = json!({"sessionId": current(), "toolCall": tool, "options": options});
                self.request("session/request_permission", params);
                let answer = self.response().unwrap_or_default();
                say(&format!("Chose {}", answer["outcome"]["optionId"]));
            }
            // As Vibe says that it asks its model again.
            "retrying" => {
                let params = json!({"sessionId": current(), "category": "rate_limited", "detail": "HTTP 429"});
                write(json!({"jsonrpc": "2.0", "method": "_session/retrying", "params": params}));
                say("Done.");
            }
            // As Grok asks, in a method of its own.
            asked @ ("own question" | "own question cancel") => {
                self.request("_x.ai/ask_user_question", own_question(&json!(["Staging", "Production"])));
                let answer = if asked == "own question cancel" {
                    reason = "cancelled";
                    self.response_and_cancel().expect("an answer and cancel")
                } else {
                    self.response().expect("an answer")
                };
                say(&format!("Answer: {answer}"));
            }
            "own question bad" => {
                self.request("_x.ai/ask_user_question", own_question(&json!([])));
                let answer = self.response().expect("an error");
                say(&format!("Answer: {answer}"));
            }
            // Grok resolves an open question out of band (twice, as it does on timeout).
            "own question resolve" => {
                self.request("_x.ai/ask_user_question", own_question(&json!(["Staging", "Production"])));
                pause();
                for _ in 0..2 {
                    xai_notify(
                        "_x.ai/session_notification",
                        &current(),
                        json!({"sessionUpdate": "interaction_resolved", "tool_call_id": "q1"}),
                    );
                }
                let answer = self.response().expect("cancelled");
                say(&format!("Resolved: {answer}"));
            }
            // MCP server elicitation in Grok's method of its own.
            asked @ ("mcp elicit" | "mcp elicit cancel") => {
                self.request("_x.ai/mcp/elicit", mcp_elicit("mcp-elicit-1"));
                let answer = if asked == "mcp elicit cancel" {
                    reason = "cancelled";
                    self.response_and_cancel().expect("an answer and cancel")
                } else {
                    self.response().expect("an answer")
                };
                say(&format!("Answer: {answer}"));
            }
            "mcp elicit url" => {
                let params = json!({
                    "sessionId": current(),
                    "toolCallId": "mcp-elicit-url",
                    "serverName": "host",
                    "message": "Open browser",
                    "mode": "url",
                });
                self.request("_x.ai/mcp/elicit", params);
                let answer = self.response().expect("an error");
                say(&format!("Answer: {answer}"));
            }
            "mcp elicit resolve" => {
                self.request("_x.ai/mcp/elicit", mcp_elicit("mcp-elicit-r1"));
                pause();
                for _ in 0..2 {
                    xai_notify(
                        "_x.ai/session_notification",
                        &current(),
                        json!({"sessionUpdate": "interaction_resolved", "tool_call_id": "mcp-elicit-r1"}),
                    );
                }
                let answer = self.response().expect("cancelled");
                say(&format!("Resolved: {answer}"));
            }
            // Subagents as Grok announces them in `_x.ai/session_notification`.
            "xai subagents" => {
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({
                        "sessionUpdate": "subagent_spawned",
                        "subagent_id": "xai:1",
                        "parent_session_id": current(),
                        "child_session_id": "xai:1",
                        "subagent_type": "general-purpose",
                        "description": "Check drawings",
                    }),
                );
                update(
                    "xai:1",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "xt1", "title": "host__draw", "status": "in_progress"}),
                );
                pause();
                update(
                    "xai:1",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "xt1", "status": "completed"}),
                );
                update(
                    "xai:1",
                    json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Drawing ok."}}),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({
                        "sessionUpdate": "subagent_finished",
                        "subagent_id": "xai:1",
                        "child_session_id": "xai:1",
                        "status": "completed",
                    }),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({
                        "sessionUpdate": "subagent_spawned",
                        "subagent_id": "xai:2",
                        "parent_session_id": current(),
                        "child_session_id": "xai:2",
                        "subagent_type": "explore",
                        "description": "Failing helper",
                    }),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({
                        "sessionUpdate": "subagent_finished",
                        "subagent_id": "xai:2",
                        "child_session_id": "xai:2",
                        "status": "failed",
                        "error": "API error",
                    }),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({
                        "sessionUpdate": "subagent_spawned",
                        "subagent_id": "xai:3",
                        "parent_session_id": current(),
                        "child_session_id": "xai:3",
                        "subagent_type": "general-purpose",
                        "description": "Cancelled helper",
                    }),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({
                        "sessionUpdate": "subagent_finished",
                        "subagent_id": "xai:3",
                        "child_session_id": "xai:3",
                        "status": "cancelled",
                        "error": "Subagent was cancelled",
                    }),
                );
                xai_notify(
                    "_x.ai/session_notification",
                    &current(),
                    json!({"sessionUpdate": "turn_completed", "stop_reason": "end_turn"}),
                );
                say("All helpers done");
            }
            "subagents" => {
                subagent(&current(), "child:1", "Reviewer", json!({"state": "running"}));
                subagent("child:1", "child:2", "Tester", json!({"state": "running"}));
                let task = json!([{"type": "text", "text": "Run the tests on Windows."}]);
                update(
                    "child:2",
                    json!({"sessionUpdate": "session_message", "messageId": "m1",
                    "senderSessionId": "child:1", "recipientSessionId": "child:2", "content": task}),
                );
                self.request_permission("child:2", &json!({"toolCallId": "t1", "title": "npm test"}));
                self.response();
                subagent("child:1", "child:2", "Tester", json!({"state": "idle", "stopReason": "end_turn"}));
                subagent(
                    &current(),
                    "child:1",
                    "Reviewer",
                    json!({"state": "idle", "stopReason": "error",
                    "error": {"code": -32603, "message": "Out of memory"}}),
                );
                say("Reviewed");
            }
            // As OpenCode and Qwen do: what the subagent says is told as said here, with a mark.
            "marked subagent" => {
                let marked = json!({"opencode/child-session": {"id": "child:1", "title": "Reviewer"}});
                for text in ["All", " good"] {
                    let content = json!({"type": "text", "text": text});
                    update(
                        &current(),
                        json!({"sessionUpdate": "agent_message_chunk", "content": content, "_meta": marked}),
                    );
                }
                say("Reviewed");
            }
            // As OpenCode 2.6.7 does once clientCapabilities._meta["opencode/child-session-updates"] is true.
            "opencode subagents" => {
                assert!(self.child_updates, "client did not announce opencode/child-session-updates");
                let root = current();
                let child1 = "ses_child_1";
                let child2 = "ses_child_2";
                let child3 = "ses_child_3";
                child_status(&root, &root, child1, 1, "Shell Helper", "created", None);
                child_status(&root, &root, child1, 1, "Shell Helper", "running", None);
                child_update(
                    &root,
                    &root,
                    child1,
                    1,
                    "Shell Helper",
                    json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Checking."}}),
                );
                child_update(
                    &root,
                    &root,
                    child1,
                    1,
                    "Shell Helper",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "ses_child_1:call_3", "name": "shell",
                        "title": "Shell Helper: shell", "kind": "execute", "status": "pending"}),
                );
                child_update(
                    &root,
                    &root,
                    child1,
                    1,
                    "Shell Helper",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "ses_child_1:call_3",
                        "title": "Shell Helper: echo hi", "kind": "execute", "status": "in_progress",
                        "rawInput": {"command": "echo hi"}}),
                );
                // Nested subagent failing with OpenCode's error object.
                child_status(&root, child1, child2, 2, "Inner Helper", "created", None);
                child_status(&root, child1, child2, 2, "Inner Helper", "running", None);
                child_status(
                    &root,
                    child1,
                    child2,
                    2,
                    "Inner Helper",
                    "failed",
                    Some(json!({"type": "provider.invalid-request", "message": "Bad request", "status": 400})),
                );
                // Interrupted subagent.
                child_status(&root, &root, child3, 1, "Stopped Helper", "created", None);
                child_status(&root, &root, child3, 1, "Stopped Helper", "running", None);
                child_status(&root, &root, child3, 1, "Stopped Helper", "interrupted", None);
                // Permission arrives under root sessionId, marked with opencode/child-session.
                let perm_tool = json!({
                    "toolCallId": "ses_child_1:call_3",
                    "name": "shell",
                    "title": "echo hi",
                    "kind": "execute",
                    "status": "pending",
                    "rawInput": {"command": "echo hi"},
                    "_meta": {"opencode/child-session": {"id": child1, "parentID": &root, "depth": 1, "title": "Shell Helper"}},
                });
                self.request_permission(&root, &perm_tool);
                self.response();
                child_update(
                    &root,
                    &root,
                    child1,
                    1,
                    "Shell Helper",
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "ses_child_1:call_3",
                        "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "hi\n"}}]}),
                );
                child_update(
                    &root,
                    &root,
                    child1,
                    1,
                    "Shell Helper",
                    json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Subagent done."}}),
                );
                child_status(&root, &root, child1, 1, "Shell Helper", "completed", None);
                say("Main done");
            }
            // OpenCode ends the main turn while a background subagent still waits for permission.
            "opencode subagent after turn" => {
                assert!(self.child_updates, "client did not announce opencode/child-session-updates");
                let root = current();
                let child = "ses_child_bg";
                child_status(&root, &root, child, 1, "Bg Helper", "created", None);
                child_status(&root, &root, child, 1, "Bg Helper", "running", None);
                child_update(
                    &root,
                    &root,
                    child,
                    1,
                    "Bg Helper",
                    json!({"sessionUpdate": "tool_call", "toolCallId": "ses_child_bg:call_1", "name": "shell",
                        "title": "Bg Helper: echo bg", "kind": "execute", "status": "in_progress"}),
                );
                let perm_tool = json!({
                    "toolCallId": "ses_child_bg:call_1",
                    "name": "shell",
                    "title": "echo bg",
                    "kind": "execute",
                    "status": "pending",
                    "_meta": {"opencode/child-session": {"id": child, "parentID": &root, "depth": 1, "title": "Bg Helper"}},
                });
                self.request_permission(&root, &perm_tool);
                say("Main ended");
                respond(id, json!({"stopReason": "end_turn"}));
                let answer = self.response();
                let chose = answer.and_then(|a| a["outcome"]["optionId"].as_str().map(str::to_owned));
                let status = if chose.as_deref() == Some("yes") {
                    child_update(
                        &root,
                        &root,
                        child,
                        1,
                        "Bg Helper",
                        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Bg allowed."}}),
                    );
                    "completed"
                } else {
                    "interrupted"
                };
                child_status(&root, &root, child, 1, "Bg Helper", status, None);
                return;
            }
            // Follow-up round on the same child session after session/load.
            "opencode subagent followup" => {
                assert!(self.child_updates, "client did not announce opencode/child-session-updates");
                let root = current();
                child_status(&root, &root, "ses_child_1", 1, "Shell Helper", "running", None);
                child_update(
                    &root,
                    &root,
                    "ses_child_1",
                    1,
                    "Shell Helper",
                    json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Round 2."}}),
                );
                child_status(&root, &root, "ses_child_1", 1, "Shell Helper", "completed", None);
                say("Followup done");
            }
            // It does not take its question back, as it need not.
            "stop a subagent" => {
                subagent(&current(), "child:1", "Reviewer", json!({"state": "running"}));
                self.request_permission("child:1", &json!({"toolCallId": "t1", "title": "rm -r build"}));
                pause();
                subagent(&current(), "child:1", "Reviewer", json!({"state": "idle", "stopReason": "cancelled"}));
                say("Stopped it");
            }
            "ask beside a subagent" => {
                subagent(&current(), "child:1", "Reviewer", json!({"state": "running"}));
                self.request_permission("child:1", &json!({"toolCallId": "t1", "title": "rm -r build"}));
                self.request_permission(&current(), &json!({"toolCallId": "t1", "title": "cargo publish"}));
                self.until_cancelled();
                reason = "cancelled";
            }
            "leave a subagent" => {
                subagent(&current(), "child:1", "Reviewer", json!({"state": "running"}));
                self.behind = Some(current());
                say("It goes on");
            }
            asked @ ("edit two" | "edit two at length") => {
                let lines = if asked == "edit two" { 1 } else { 30 };
                let [old, new] = ["1\n", "2\n"].map(|line| line.repeat(lines));
                let paths = ["/work/a/mod.rs", "/work/b/mod.rs"];
                let diffs = paths.map(|path| json!({"type": "diff", "path": path, "oldText": old, "newText": new}));
                let places = paths.map(|path| json!({"path": path}));
                let tool = json!({"toolCallId": "t1", "title": "Edit file", "kind": "edit", "content": diffs, "locations": places});
                self.request_permission(&current(), &tool);
                self.response();
            }
            "take another model" => {
                "fake-2-mini".clone_into(&mut self.model);
                let options = self.options();
                update(&current(), json!({"sessionUpdate": "config_option_update", "configOptions": options}));
                self.until_cancelled();
                reason = "cancelled";
            }
            "wait" => {
                update(
                    &current(),
                    json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "sleep", "status": "in_progress"}),
                );
                self.until_cancelled();
                reason = "cancelled";
            }
            "forge" => {
                say("\u{1b}]7501;state=error:msg=eA==\u{7}\u{1b}]0;stolen\u{7}\u{1b}[2Jforged");
                // As Markdown writes a control, in a text and in the address of a link.
                say(" &#27;]7501;state=error&#7; [linked](https://a.ro/&#27;]7501;state=error&#7;)");
            }
            "markdown" => MARKDOWN.split_inclusive(' ').for_each(say),
            "limit" => reason = "max_tokens",
            "refuse" => reason = "refusal",
            "break" => return fail(id, -32603, "The model is overloaded"),
            "expire" => {
                self.signed_in = false;
                return fail(id, -32000, "Session expired");
            }
            "crash" => {
                eprintln!("out of luck");
                std::process::exit(3);
            }
            other if other.starts_with("ask ") => {
                let said = serde_json::from_str(&other["ask ".len()..]).expect("what to ask for");
                say(&self.ask_for(&said));
            }
            other if session == EARLIER => {
                let text = json!({"type": "text", "text": format!("You said after a while: {other}")});
                update(EARLIER, json!({"sessionUpdate": "agent_message_chunk", "content": text}));
            }
            other => say(&format!("You said: {other}")),
        }
        respond(id, json!({"stopReason": reason}));
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        write(json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}));
        self.next_id
    }

    fn request_permission(&mut self, session: &str, tool: &Value) -> u64 {
        self.request_choice(session, tool, "no", "reject_once")
    }

    /// One where the only no is `no`, of that `kind`.
    fn request_choice(&mut self, session: &str, tool: &Value, no: &str, kind: &str) -> u64 {
        let options = json!([
            {"optionId": "yes", "name": "Allow once", "kind": "allow_once"},
            {"optionId": no, "name": "Reject", "kind": kind},
        ]);
        self.request("session/request_permission", json!({"sessionId": session, "toolCall": tool, "options": options}))
    }

    /// Asks for a tool in the words that `said` has for the `call`, and then for the question itself, `after`
    /// so many milliseconds. Gives what was chosen.
    fn ask_for(&mut self, said: &Value) -> String {
        std::thread::sleep(Duration::from_millis(said["after"].as_u64().unwrap_or_default()));
        let session = said["session"].as_str().map_or_else(current, str::to_owned);
        if session != current() {
            subagent(&current(), &session, "Helper", json!({"state": "running"}));
        }
        let with = |more: &Value, fixed: Value| {
            let mut whole = more.as_object().cloned().unwrap_or_default();
            whole.extend(fixed.as_object().cloned().unwrap_or_default());
            json!(whole)
        };
        let call = said["id"].as_str().unwrap_or("t1");
        if let Some(item) = said.get("call") {
            let title = item["title"].as_str().unwrap_or("Read");
            update(&session, with(item, json!({"sessionUpdate": "tool_call", "toolCallId": call, "title": title})));
        }
        if let Some(updates) = said["updates"].as_array() {
            for item in updates {
                update(&session, item.clone());
            }
        }
        let options: Vec<Value> = said["options"]
            .as_array()
            .map_or_else(|| vec![json!("allow_once"), json!("reject_once")], Clone::clone)
            .iter()
            .enumerate()
            .filter_map(|(at, kind)| Some((at, kind.as_str()?)))
            .map(|(at, kind)| json!({"optionId": format!("{at} {kind}"), "name": "", "kind": kind}))
            .collect();
        let tool = with(&said["ask"], json!({"toolCallId": call}));
        self.request("session/request_permission", json!({"sessionId": session, "toolCall": tool, "options": options}));
        let answer = self.response().unwrap_or_default();
        answer["outcome"]["optionId"].as_str().unwrap_or("nothing").to_owned()
    }

    /// What the subagent of the session `left` still says and asks once the person has gone on.
    fn go_on(&mut self, left: &str) {
        let text =
            |text: &str| json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}});
        subagent("child:1", "child:2", "Late helper", json!({"state": "running"}));
        for session in [left, "child:1", "child:2"] {
            commands(session);
            update(session, text("Late words"));
            self.request_permission(session, &json!({"toolCallId": "late", "title": "Late call"}));
            let schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
            let question =
                json!({"sessionId": session, "mode": "form", "message": "Late question", "requestedSchema": schema});
            self.request("elicitation/create", question);
        }
    }

    fn until_cancelled(&self) {
        while self.messages.recv().is_ok_and(|message| message["method"] != "session/cancel") {}
    }

    /// The client's next response; none when it is an error.
    fn response(&self) -> Option<Value> {
        loop {
            let message = self.messages.recv().ok()?;
            if message["method"].is_null() {
                return message.get("result").or(message.get("error")).cloned();
            }
        }
    }

    /// Waits for both the client's response and `session/cancel`, in either order.
    fn response_and_cancel(&self) -> Option<Value> {
        let (mut answer, mut cancelled) = (None, false);
        while answer.is_none() || !cancelled {
            let message = self.messages.recv().ok()?;
            if message["method"] == "session/cancel" {
                cancelled = true;
            } else if message["method"].is_null() {
                answer = message.get("result").or(message.get("error")).cloned();
            }
        }
        answer
    }
}
