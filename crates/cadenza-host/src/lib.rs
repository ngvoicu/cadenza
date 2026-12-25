//! Lets another program, the host, drive a session: it writes JSON-RPC 2.0 calls, one a line, and is
//! told in the same way what happens. What it asks for and what it is told of are all in the words
//! of [`cadenza_core`], whether the session has a terminal too or not.

mod call;
mod tell;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cadenza_core::agent::{Attachment, Ending};
use cadenza_core::engine::{By, Drive, Engine, Happening, HostAnswer, Refusal, Request, Unanswered};
use cadenza_core::policy::{Applied, Part, To};
use cadenza_core::settings::{self, SettingId, Value};
use serde_json::{Value as Json, json};

pub use call::{Agent, Session, Start};
use call::{Answer, Find, Method, Prompt, Release, Set};

/// The version of what is said here. It changes when something that was said means another thing.
pub const PROTOCOL: u32 = 1;

/// Signing in has no number of its own: only one can be waited for.
const SIGN_IN: &str = "sign_in";

/// What the host is told, a line at a time.
type Out = Box<dyn FnMut(String)>;

/// Opens what a prompt names, for it to go along, and whether that is as its whole text.
type Open = Box<dyn Fn(PathBuf, bool) -> Result<Attachment, String>>;

/// The program that drives a session, once it has said which.
pub struct Host {
    out: Out,
    open: Open,
    /// The call that starts the session, until it is answered.
    start: Option<Json>,
    /// The calls that wait for the agent to set something, by the number that has.
    sets: HashMap<u64, Json>,
    /// The prompts that were sent with a key, by that.
    sent: HashMap<String, Sent>,
    /// When each request that waits for the host has waited long enough.
    due: BTreeMap<Option<u64>, Instant>,
    /// How things stood when it was last told.
    state: Json,
    has_begun: bool,
    /// Why the session did not begin.
    failure: Option<String>,
    is_over: bool,
}

/// A prompt that was sent, and how its turn ended if it has.
struct Sent {
    prompt: Prompt,
    turn: u64,
    ending: Option<Ending>,
}

impl Sent {
    fn state(&self) -> Json {
        tell::turn(self.turn, self.ending.clone())
    }
}

/// Why a call came to nothing: a word for the program, and the same in words.
struct Failure {
    reason: &'static str,
    said: String,
    unmet: Vec<Applied>,
}

impl Failure {
    fn new(reason: &'static str, said: impl Into<String>) -> Self {
        Self { reason, said: said.into(), unmet: Vec::new() }
    }

    fn invalid(said: impl Into<String>) -> Self {
        Self::new("invalid", said)
    }
}

/// The call that starts a session, which is answered once that has begun.
pub struct Starting(Json);

/// Reads the first thing the host says, which is to be the call that starts a session. When it is
/// not one, what to answer it with.
pub fn start(line: &str) -> Result<(Starting, Start), String> {
    let (id, method) = call::read(line);
    let failure = match method {
        Ok(Method::Start(start)) if start.protocol == PROTOCOL => return Ok((Starting(id), *start)),
        Ok(Method::Start(start)) => {
            Failure::new("protocol", format!("protocol {} is not known here, but {PROTOCOL}", start.protocol))
        }
        Ok(_) => Failure::new("not_started", "a session is to be started first"),
        Err(failure) => failure,
    };
    Err(answer(id, Err(failure)))
}

impl Starting {
    /// What to answer it with when the session cannot be, for this reason.
    pub fn refused(self, why: &str) -> String {
        answer(self.0, Err(Failure::invalid(why)))
    }
}

fn answer(id: Json, outcome: Result<Json, Failure>) -> String {
    let mut said = json!({"jsonrpc": "2.0", "id": id});
    match outcome {
        Ok(result) => said["result"] = result,
        Err(Failure { reason, said: message, unmet }) => {
            // The numbers are of JSON-RPC, and the last one for what is of this program.
            let code = match reason {
                "parse" => -32700,
                "request" => -32600,
                "method" => -32601,
                "invalid" => -32602,
                _ => -32000,
            };
            let mut data = json!({"reason": reason});
            if !unmet.is_empty() {
                data["unmet"] = unmet.iter().map(tell::applied).collect();
            }
            said["error"] = json!({"code": code, "message": message, "data": data});
        }
    }
    said.to_string()
}

impl Host {
    /// The one that said `start`. `open` opens what a prompt names, as its whole text where that is asked for.
    pub fn new(
        Starting(start): Starting,
        open: impl Fn(PathBuf, bool) -> Result<Attachment, String> + 'static,
        out: impl FnMut(String) + 'static,
    ) -> Self {
        Self {
            out: Box::new(out),
            open: Box::new(open),
            start: Some(start),
            sets: HashMap::new(),
            sent: HashMap::new(),
            due: BTreeMap::new(),
            state: Json::Null,
            has_begun: false,
            failure: None,
            is_over: false,
        }
    }

    /// Whether the session is to end: the host said so, or it did not begin.
    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// Does what the host says in `line`, and tells it what came of that.
    pub fn hear(&mut self, engine: &mut Engine, line: &str) {
        let (id, method) = call::read(line);
        if let Some(outcome) = method.and_then(|method| self.run(engine, &id, method)).transpose() {
            // What it began is told after the answer that names it.
            (self.out)(answer(id, outcome));
        }
        self.tell(engine);
    }

    /// Gives what to answer, unless that is to come later.
    fn run(&mut self, engine: &mut Engine, id: &Json, method: Method) -> Result<Option<Json>, Failure> {
        match method {
            Method::Start(_) => return Err(Failure::new("started", "a session is started already, and there is one")),
            Method::Release(Release { accept }) => {
                if !self.has_begun {
                    return Err(Failure::new("not_ready", "the session has not begun"));
                }
                let part = |name: &String| {
                    Part::named(name).ok_or_else(|| Failure::invalid(format!("accept: there is no \"{name}\"")))
                };
                let accepted = accept.iter().map(part).collect::<Result<Vec<_>, _>>()?;
                engine.release(&accepted).map_err(|unmet| Failure { unmet, ..not_met("not all of it is accepted") })?;
            }
            Method::Prompt(prompt) => return self.prompt(engine, prompt).map(Some),
            Method::Find(Find { key }) => {
                let state = self.sent.get(&key).map_or_else(|| json!({"state": "unknown"}), Sent::state);
                return Ok(Some(state));
            }
            Method::Cancel => engine.cancel(By::Host),
            Method::Answer(Answer { request, option, content, way }) => {
                let number = match &*request {
                    SIGN_IN => None,
                    number => Some(number.parse().map_err(|_| unanswered(Unanswered::Closed))?),
                };
                let answer = match (option, content, way) {
                    (Some(option), None, None) => HostAnswer::Option((&*option).into()),
                    (None, Some(content), None) => HostAnswer::Content(content),
                    (None, None, Some(way)) => HostAnswer::Way((&*way).into()),
                    (None, None, None) => HostAnswer::Nothing,
                    _ => return Err(Failure::invalid("only one of \"option\", \"content\" and \"way\" can be given")),
                };
                engine.answer_for_host(number, answer).map_err(unanswered)?;
            }
            Method::Set(Set { setting, value }) => {
                let (setting, value) = to_set(engine, &setting, &value)?;
                let number = engine.set(By::Host, setting, value).map_err(refused)?;
                self.sets.insert(number, id.clone());
                return Ok(None);
            }
            Method::Close => self.is_over = true,
        }
        Ok(Some(json!({})))
    }

    /// Begins a turn. What was sent before with the same key is not sent again: it is said how far it is.
    fn prompt(&mut self, engine: &mut Engine, prompt: Prompt) -> Result<Json, Failure> {
        if let Some(sent) = prompt.key.as_ref().and_then(|key| self.sent.get(key)) {
            return match sent.prompt == prompt {
                true => Ok(sent.state()),
                false => Err(Failure::new("conflict", "key: another prompt was sent with it")),
            };
        }
        if prompt.text.trim().is_empty() {
            return Err(Failure::invalid("text: there is nothing in it"));
        }
        let open = |paths: &[PathBuf], field, is_whole| {
            let opened = paths.iter().map(|path| (self.open)(path.clone(), is_whole)).collect::<Result<_, _>>();
            opened.map_err(|why| Failure::invalid(format!("{field}: {why}")))
        };
        let mut attached: Vec<_> = open(&prompt.files, "files", false)?;
        attached.extend(open(&prompt.embed, "embed", true)?);
        let turn = engine.say(By::Host, &prompt.text, attached).map_err(refused)?;
        if let Some(key) = prompt.key.clone() {
            self.sent.insert(key, Sent { prompt, turn, ending: None });
        }
        Ok(tell::turn(turn, None))
    }

    /// How long it is until a request has waited for the host long enough, if one does.
    pub fn patience(&self) -> Option<Duration> {
        self.due.values().min().map(|due| due.saturating_duration_since(Instant::now()))
    }

    /// The host is gone: nobody is told anything, until one is [back](Self::back).
    pub fn left(&mut self) {
        self.out = Box::new(|_| {});
        self.sets.clear();
    }

    /// A host is there again, that knows only what it is told by `out` from now on.
    pub fn back(&mut self, engine: &Engine, out: impl FnMut(String) + 'static) {
        self.out = Box::new(out);
        self.notify("reconnected", tell::reconnected(engine));
        self.state = Json::Null;
    }

    /// Tells the host all that happened since it was last told, and how things stand. What has waited for
    /// it long enough is refused first.
    pub fn tell(&mut self, engine: &mut Engine) {
        let now = Instant::now();
        for (id, _) in self.due.iter().filter(|(_, due)| **due <= now) {
            engine.time_out(*id);
        }
        for happening in engine.take_happened() {
            match &happening {
                Happening::Asked(Request { id, to: To::Host, .. }) => {
                    let patience = engine.drive().and_then(Drive::patience);
                    self.due.extend(patience.map(|patience| (*id, now + patience)));
                }
                Happening::Closed { id, .. } => drop(self.due.remove(id)),
                Happening::TurnEnded { turn, ending } => {
                    if let Some(sent) = self.sent.values_mut().find(|sent| sent.turn == *turn) {
                        sent.ending = Some(ending.clone());
                    }
                }
                _ => {}
            }
            match happening {
                Happening::Begun => {
                    self.has_begun = true;
                    if let Some(id) = self.start.take() {
                        (self.out)(answer(id, Ok(tell::begun(engine))));
                    }
                }
                Happening::NotBegun(why, unmet) => {
                    let failure = if unmet.is_empty() { Failure::new("failed", &*why) } else { not_met(&why) };
                    if let Some(id) = self.start.take() {
                        (self.out)(answer(id, Err(Failure { unmet, ..failure })));
                    }
                    (self.failure, self.is_over) = (Some(why), true);
                }
                Happening::Set(number, outcome) => {
                    if let Some(id) = self.sets.remove(&number) {
                        let outcome = outcome.map(|()| json!({})).map_err(|why| Failure::new("refused", why));
                        (self.out)(answer(id, outcome));
                    }
                }
                Happening::SettingsChanged => {
                    self.notify("settings", json!({"settings": tell::settings(engine.settings())}));
                }
                happening => {
                    if let Some((method, params)) = tell::happening(happening, !self.has_begun) {
                        self.notify(method, params);
                    }
                }
            }
        }
        let state = tell::records(&engine.records());
        if state != self.state {
            self.state.clone_from(&state);
            self.notify("state", json!({"records": state}));
        }
    }

    /// Why the session did not begin, if it did not.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Tells the host that the session is over and the agent gone, and why when it failed.
    pub fn end(mut self, failure: Option<&str>) {
        self.notify("ended", tell::said(json!({"failure": failure})));
    }

    fn notify(&mut self, method: &str, params: Json) {
        (self.out)(json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string());
    }
}

/// What `setting` is, by its id or by what it is of, and the one of its values that `value` is.
fn to_set(engine: &Engine, setting: &str, value: &Json) -> Result<(SettingId, Value), Failure> {
    let all = engine.settings();
    let is_it = |known: &&settings::Setting| known.id.to_string() == setting;
    let known = all.iter().find(is_it).or_else(|| settings::named(all, setting));
    let known = known.ok_or_else(|| Failure::invalid(format!("setting: there is no \"{setting}\"")))?;
    let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let mut values = known.choices.iter().map(|choice| &choice.value);
    match values.clone().find(|known| known.to_string() == value) {
        Some(value) => Ok((known.id.clone(), value.clone())),
        None => {
            let others = values.by_ref().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            Err(Failure::invalid(format!("value: there is no \"{value}\", but {others}")))
        }
    }
}

fn not_met(why: &str) -> Failure {
    Failure::new("unmet", why)
}

fn refused(Refusal { reason, said }: Refusal) -> Failure {
    Failure::new(tell::reason(reason), said)
}

fn unanswered(why: Unanswered) -> Failure {
    match why {
        Unanswered::Closed => Failure::new("closed", "there is no such request, or not any more"),
        Unanswered::NotYours => Failure::new("not_yours", "it is for the person at the terminal to answer"),
        Unanswered::Invalid(why) => Failure::invalid(why),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use cadenza_core::agent::{self, AgentHandle, Ask, Asked, Build, Can, Command, Effect, Event, Permission};
    use cadenza_core::engine::Wants;
    use cadenza_core::profile::Native;
    use cadenza_core::settings::{About, Choice, Setting};
    use cadenza_core::tool::ToolChange;

    use super::*;

    /// An agent that does nothing by itself.
    struct Still;

    impl AgentHandle for Still {
        fn send(&self, _: Command) {}
    }

    /// Where a host is told what it is, and what it was told since this was last asked.
    fn told() -> (impl FnMut(String) + 'static, impl Fn() -> Vec<Json>) {
        let lines = Rc::new(RefCell::new(Vec::new()));
        let writes = Rc::clone(&lines);
        let read = |line: String| serde_json::from_str(&line).unwrap();
        (move |line| writes.borrow_mut().push(line), move || lines.take().into_iter().map(read).collect())
    }

    #[test]
    fn who_comes_back_is_told_how_things_stand_and_nothing_that_was_for_the_one_before() {
        let requests = json!({"requests": {"permissions": "host", "timeout": 60}, "on_disconnect": {"wait": 60}});
        let wants = Wants {
            agent: "fake".to_owned(),
            policy: serde_json::from_value(requests).unwrap(),
            native: Native::default(),
            by_protocol: None,
            checked: Vec::new(),
            servers: Vec::new(),
            otherwise: To::Host,
            made_with: None,
        };
        let mut engine = Engine::new("fake".to_owned(), Vec::new(), None, Still).driven(Drive::new(wants));
        let (out, first) = told();
        let start = json!({"jsonrpc": "2.0", "id": 1, "method": "start", "params":
            {"protocol": 1, "agent": {"name": "fake"}, "cwd": "/"}});
        let Ok((starting, _)) = super::start(&start.to_string()) else { panic!("it is a start") };
        let mut host = Host::new(starting, |_, _| Err("there is none".to_owned()), out);
        let model = |is_new: bool| {
            let choice = |name: &str, is_current| Choice {
                value: Value::Named(name.to_owned()),
                name: name.to_owned(),
                detail: String::new(),
                is_current,
            };
            let choices = vec![choice("old", !is_new), choice("new", is_new)];
            vec![Setting { id: "llm".into(), name: "Model".to_owned(), about: About::Model, choices }]
        };
        engine.hear(Event::Connected {
            sign_ins: Vec::new(),
            can: Can::default(),
            build: Build::default(),
            extensions: Vec::new(),
        });
        engine.hear(Event::Opened("s".into(), model(false)));
        let call = |id: u32, method: &str, params: Json| {
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
        };
        host.hear(&mut engine, &call(2, "release", json!({})));
        host.hear(&mut engine, &call(3, "set", json!({"setting": "model", "value": "new"})));
        host.hear(&mut engine, &call(4, "prompt", json!({"text": "Go", "key": "a"})));
        let options = vec![Permission { id: "yes".into(), name: "Allow".to_owned(), effect: Effect::AllowOnce }];
        let answer = agent::Answer::new(|_| {});
        let (session, change) = ("s".into(), Box::new(ToolChange::default()));
        let what = Asked::Permission { session, call: "t".into(), change, options, answer };
        engine.hear(Event::Ask(Ask { id: 7, what }));
        host.tell(&mut engine);
        assert!(host.patience().is_some_and(|patience| patience > Duration::from_secs(50)));
        assert!(first().iter().any(|told| told["method"] == "request"));

        host.left();
        engine.host_left();
        host.tell(&mut engine);
        let (out, second) = told();
        host.back(&engine, out);
        // What the one before had asked to be set, under a number that means nothing now.
        engine.hear(Event::Configured(1, "s".into(), Ok(model(true))));
        host.tell(&mut engine);
        let told = second();
        assert_eq!(told.iter().map(|it| &it["method"]).collect::<Vec<_>>(), ["reconnected", "settings", "state"]);
        let back = &told[0]["params"];
        assert_eq!((&back["session"], &back["requests"][0]["request"]), (&json!("s"), &json!("7")));
        assert_eq!(back["turn"].as_u64(), engine.turn());

        host.hear(&mut engine, &call(1, "answer", json!({"request": "7", "option": "yes"})));
        assert_eq!(host.patience(), None, "nothing is waited for any more");
        assert!(first().is_empty(), "the one before hears nothing");
    }
}
