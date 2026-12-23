//! Lets another program, the host, drive a session: it writes JSON-RPC 2.0 calls, one a line, and is
//! told in the same way what happens. What it asks for and what it is told of are all in the words
//! of [`cadenza_core`], whether the session has a terminal too or not.

mod call;
mod tell;

use std::collections::HashMap;
use std::path::PathBuf;

use cadenza_core::agent::Attachment;
use cadenza_core::engine::{By, Engine, Happening, HostAnswer, Refusal, Unanswered};
use cadenza_core::policy::{Applied, Part};
use cadenza_core::settings::{self, SettingId, Value};
use serde_json::{Value as Json, json};

pub use call::{Agent, Session, Start};
use call::{Answer, Method, Prompt, Release, Set};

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
    /// How things stood when it was last told.
    state: Json,
    has_begun: bool,
    /// Why the session did not begin.
    failure: Option<String>,
    is_over: bool,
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
            Method::Prompt(Prompt { text, files, embed }) => {
                if text.trim().is_empty() {
                    return Err(Failure::invalid("text: there is nothing in it"));
                }
                let open = |paths: Vec<PathBuf>, field, is_whole| {
                    let opened = paths.into_iter().map(|path| (self.open)(path, is_whole)).collect::<Result<_, _>>();
                    opened.map_err(|why| Failure::invalid(format!("{field}: {why}")))
                };
                let mut attached: Vec<_> = open(files, "files", false)?;
                attached.extend(open(embed, "embed", true)?);
                let turn = engine.say(By::Host, &text, attached).map_err(refused)?;
                return Ok(Some(json!({"turn": turn})));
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

    /// Tells the host all that happened since it was last told, and how things stand.
    pub fn tell(&mut self, engine: &mut Engine) {
        for happening in engine.take_happened() {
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
