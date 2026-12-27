//! Another program that drives a Cadenza session, without a terminal. It has an agent do one thing
//! after another, and prints what was applied of its policy, what the agent said, and how each turn
//! ended.
//!
//! ```sh
//! cargo run --example host -- claude "What is this project?"
//! ```
//!
//! It knows only the messages, and nothing of the packages Cadenza is made of.

#![allow(clippy::print_stdout, reason = "what it prints is what it is for")]

use std::collections::VecDeque;
use std::error::Error;
use std::io::{self, BufRead as _, BufReader, Lines, Write as _};
use std::process::{ChildStdin, ChildStdout, Command, ExitCode, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

type Outcome<T> = Result<T, Box<dyn Error>>;

/// What Cadenza is told by, and the number of the last call.
#[derive(Clone)]
struct Calls(Arc<Mutex<(ChildStdin, u64)>>);

impl Calls {
    fn send(&self, method: &str, params: &Value) -> io::Result<u64> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (input, last) = &mut *held;
        *last += 1;
        writeln!(input, "{}", json!({"jsonrpc": "2.0", "id": *last, "method": method, "params": params}))?;
        Ok(*last)
    }
}

struct Session {
    calls: Calls,
    output: Lines<BufReader<ChildStdout>>,
    /// What every permission is answered with.
    effect: &'static str,
    told: VecDeque<Value>,
}

impl Session {
    /// The next message. A request is answered right away: one can come before `start` is.
    fn read(&mut self) -> Outcome<Value> {
        let message: Value = serde_json::from_str(&self.output.next().ok_or("Cadenza is gone")??)?;
        let request = &message["params"];
        if message["method"] == "request" && request["to"] == "host" {
            // A real host decides by what it is asked. Without an option the answer is no.
            let mut answer = json!({"request": request["request"]});
            let mut options = request["options"].as_array().into_iter().flatten();
            if let Some(option) = options.find(|option| option["effect"] == self.effect) {
                answer["option"] = option["id"].clone();
            }
            self.calls.send("answer", &answer)?;
        }
        Ok(message)
    }

    /// Gives the result. What is told until it comes is kept for later.
    fn call(&mut self, method: &str, params: &Value) -> Outcome<Value> {
        let call = self.calls.send(method, params)?;
        loop {
            let mut message = self.read()?;
            if message.get("method").is_some() {
                self.told.push_back(message);
            } else if message["id"] == call {
                return match message.get("error") {
                    // The reason is a word for the program, and the message is for people.
                    Some(error) => {
                        Err(format!("{} ({})", text(&error["message"]), text(&error["data"]["reason"])).into())
                    }
                    None => Ok(message["result"].take()),
                };
            }
        }
    }

    /// Has the agent do `prompt`, for `limit` at most. Gives what it said, and the ending.
    fn turn(&mut self, prompt: &str, limit: Duration) -> Outcome<(String, String)> {
        let turn = self.call("prompt", &json!({"text": prompt}))?["turn"].take();
        let (_ended, ends) = channel::<()>();
        let calls = self.calls.clone();
        std::thread::spawn(move || {
            if ends.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
                calls.send("cancel", &json!({})).ok();
            }
        });
        let mut said = String::new();
        loop {
            let message = self.told.pop_front().map_or_else(|| self.read(), Ok)?;
            let happened = &message["params"];
            if happened["turn"] != turn {
                continue;
            }
            if message["method"] == "message" && happened["by"] == "agent" {
                said += text(&happened["text"]);
            } else if message["method"] == "turn" && happened["state"] == "ended" {
                return Ok((said, text(&happened["ending"]).to_owned()));
            }
        }
    }

    /// Whether each of `prompts` was done.
    fn run(&mut self, agent: &Value, prompts: &[String], limit: Duration) -> Outcome<bool> {
        let policy = json!({
            "effort": {"value": "low", "need": "preferred"},
            "commands": {"allow": []},
            "requests": {"permissions": "host", "forms": "refuse"},
        });
        let cwd = std::env::current_dir()?;
        let begun = self.call("start", &json!({"protocol": 1, "agent": agent, "cwd": cwd, "policy": policy}))?;
        // Nothing has reached the model yet. A host that is not content with this closes instead.
        for part in begun["applied"].as_array().into_iter().flatten() {
            println!("{}: {}", text(&part["requirement"]), text(&part["source"]));
        }
        self.call("release", &json!({}))?;
        let mut is_done = true;
        for prompt in prompts {
            let (said, ending) = self.turn(prompt, limit)?;
            println!("{said}\n[{ending}]");
            is_done &= ending == "finished";
        }
        self.call("close", &json!({}))?;
        Ok(is_done)
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn main() -> Outcome<ExitCode> {
    let (mut agent, mut effect, mut limit) = ("name", "reject_once", 600.0);
    let mut program = "cadenza-acp".to_owned();
    let mut args = std::env::args().skip(1);
    let name = loop {
        let arg =
            args.next().ok_or("host [--command] [--allow] [--limit SECONDS] [--cadenza PROGRAM] AGENT PROMPT…")?;
        match &*arg {
            // The agent is a command, and not one that Cadenza knows.
            "--command" => agent = "command",
            // What the agent asks for is allowed, each time.
            "--allow" => effect = "allow_once",
            // A turn that takes longer is stopped.
            "--limit" => limit = args.next().ok_or("--limit SECONDS")?.parse()?,
            "--cadenza" => program = args.next().ok_or("--cadenza PROGRAM")?,
            _ => break arg,
        }
    };
    let prompts: Vec<_> = args.collect();

    let mut cadenza = Command::new(program).arg("--headless").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(input), Some(output)) = (cadenza.stdin.take(), cadenza.stdout.take()) else {
        return Err("no pipes".into());
    };
    let calls = Calls(Arc::new(Mutex::new((input, 0))));
    let mut session = Session { calls, output: BufReader::new(output).lines(), effect, told: VecDeque::new() };
    let done = session.run(&json!({agent: name}), &prompts, Duration::from_secs_f64(limit));
    if let Err(failure) = &done {
        println!("{failure}\n[failed]");
    }
    let status = cadenza.wait()?;
    Ok(if done.unwrap_or(false) && status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
