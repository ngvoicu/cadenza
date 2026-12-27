//! What the host is told, in JSON.

use cadenza_core::agent::{Build, Doing, Effect, Ending, Level, Speaker, StepStatus, Update};
use cadenza_core::engine::{By, Drive, Engine, Happening, Outcome, Reason, Request, Requested};
use cadenza_core::form::{self, Field, Form, Holds, Input};
use cadenza_core::policy::{Applied, Need, To};
use cadenza_core::settings::{About, Setting, Value};
use cadenza_core::tool::{Origin, Tool, ToolCall, ToolChange, ToolContent, ToolStatus};
use cadenza_osc7501::{Record, Records, State};
use serde_json::{Value as Json, json};

use crate::SIGN_IN;

/// Leaves out of `all` what there is nothing to say of.
pub fn said(mut all: Json) -> Json {
    if let Some(all) = all.as_object_mut() {
        all.retain(|_, value| !value.is_null());
    }
    all
}

/// What the call that started the session is answered with.
pub fn begun(engine: &Engine) -> Json {
    let drive = engine.drive();
    // Not every agent says what it is.
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let agent = drive.filter(|drive| *drive.build() != Build::default()).map(|drive| {
        let Build { name, version } = drive.build();
        said(json!({"name": known(name), "version": known(version), "way": drive.way()}))
    });
    said(json!({
        "protocol": crate::PROTOCOL,
        "session": engine.session().id().map(ToString::to_string),
        "agent": agent,
        "takes_images": engine.can().see,
        "takes_embeds": engine.can().embed,
        "loses_links": engine.can().loses_links,
        "applied": drive.map(|drive| drive.applied().iter().map(applied).collect::<Vec<_>>()),
        "fingerprint": drive.map(Drive::fingerprint),
        "settings": settings(engine.settings()),
    }))
}

/// How things stand, for a host that has come back or is there in the place of the one before.
pub fn reconnected(engine: &Engine) -> Json {
    let mut standing = begun(engine);
    standing["turn"] = json!(engine.turn());
    standing["requests"] = engine.requests_for_host().into_iter().map(|asked| said(request(asked))).collect();
    said(standing)
}

/// How far a turn is: it is under way until it has an ending.
pub fn turn(turn: u64, ending: Option<Ending>) -> Json {
    let state = if ending.is_some() { "ended" } else { "began" };
    let (ending, why) = ending.map(self::ending).unzip();
    said(json!({"turn": turn, "state": state, "ending": ending, "why": why.flatten()}))
}

pub fn applied(Applied { part, need, source, why }: &Applied) -> Json {
    said(json!({
        "requirement": part.name(),
        "need": match need { Need::Required => "required", Need::Preferred => "preferred" },
        "source": source,
        "detail": (!why.is_empty()).then_some(why),
    }))
}

pub fn settings(all: &[Setting]) -> Json {
    let value = |value: &Value| match value {
        Value::Named(name) => json!(name),
        Value::Switch(is_on) => json!(is_on),
    };
    let setting = |setting: &Setting| {
        let choices = setting.choices.iter().map(|choice| {
            said(json!({
                "value": value(&choice.value),
                "name": choice.name,
                "detail": (!choice.detail.is_empty()).then_some(&choice.detail),
            }))
        });
        said(json!({
            "id": setting.id.to_string(),
            "name": setting.name,
            "about": match setting.about {
                About::Model => Some("model"),
                About::Effort => Some("effort"),
                About::Mode => Some("mode"),
                About::Other => None,
            },
            "value": setting.choices.iter().find(|choice| choice.is_current).map(|choice| value(&choice.value)),
            "choices": choices.collect::<Vec<_>>(),
        }))
    };
    all.iter().map(setting).collect()
}

/// How the session stands, and each one beneath it, as a terminal is told of it.
pub fn records(records: &Records) -> Json {
    let record = |(id, Record { report, .. }): (&Option<cadenza_osc7501::Id>, &Record)| {
        let (kind, progress) = match report.state {
            State::Blocked { kind, progress } => (kind, progress),
            State::Working { progress } => (None, progress),
            State::Idle | State::Done | State::Error => (None, None),
        };
        said(json!({
            "id": id.as_ref().map(cadenza_osc7501::Id::as_str),
            "state": report.state.name(),
            "kind": kind.map(cadenza_osc7501::Kind::name),
            "progress": progress.map(cadenza_osc7501::Percent::get),
            "title": report.title.as_ref().map(cadenza_osc7501::Title::as_str),
            "message": report.msg.as_ref().map(cadenza_osc7501::Msg::as_str),
        }))
    };
    records.iter().map(record).collect()
}

/// The notification that tells of it, unless there is none for it. `is_history` when the session
/// had it in it before.
pub fn happening(happening: Happening, is_history: bool) -> Option<(&'static str, Json)> {
    let (method, params) = match happening {
        Happening::TurnBegan { turn, by, text } => {
            let mut began = self::turn(turn, None);
            (began["by"], began["text"]) = (json!(name(by)), json!(text));
            ("turn", began)
        }
        Happening::TurnEnded { turn, ending } => ("turn", self::turn(turn, Some(ending))),
        Happening::Told { session, turn, update } => {
            let (method, mut params) = self::update(update)?;
            params["session"] = json!(session.to_string());
            params["turn"] = json!(turn);
            // These are of now, whenever they are told.
            let is_history = is_history && !matches!(method, "commands" | "usage" | "server");
            params["history"] = json!(is_history.then_some(true));
            (method, params)
        }
        Happening::Asked(request) => ("request", self::request(request)),
        Happening::Closed { id, by, outcome } => {
            ("request_closed", json!({"request": number(id), "by": name(by), "outcome": self::outcome(outcome)}))
        }
        Happening::Drifted { part, wanted, found, is_held } => {
            ("drift", json!({"requirement": part.name(), "wanted": wanted, "found": found, "held": is_held}))
        }
        // These are told of as answers, or with what there is now.
        Happening::Begun | Happening::NotBegun(..) | Happening::Set(..) | Happening::SettingsChanged => return None,
    };
    Some((method, said(params)))
}

fn update(update: Update) -> Option<(&'static str, Json)> {
    Some(match update {
        Update::Said { by, message, text } => {
            let by = match by {
                Speaker::Person => "person",
                Speaker::Agent => "agent",
                Speaker::Thought => "thought",
            };
            ("message", json!({"by": by, "id": message.map(|id| id.to_string()), "text": text}))
        }
        Update::Notice(level, text) => {
            let level = match level {
                Level::Info => "info",
                Level::Warning => "warning",
                Level::Error => "error",
            };
            ("notice", json!({"level": level, "text": text}))
        }
        Update::ServerFailed { server, why } => ("server", json!({"server": server, "state": "failed", "why": why})),
        Update::Tool(call) => ("tool", tool(&call)),
        Update::ToolChanged(id, change) => {
            let ToolChange { tool, subagent, title, status, is_read, content, places, input } = change;
            let content = content.map(|content| content.iter().map(tool_content).collect::<Vec<_>>());
            let (origin, server) = tool.as_ref().map(origin).unzip();
            let change = json!({
                "id": id.to_string(), "name": tool.as_ref().map(|tool| &tool.name), "origin": origin,
                "server": server, "subagent": subagent.map(|subagent| subagent.to_string()), "title": title,
                "status": status.map(tool_status), "only_reads": is_read, "content": content, "places": places,
                "input": input.map(|input| input.all),
            });
            ("tool", change)
        }
        Update::Message { id, from, to, text } => {
            let [from, to] = [from, to].map(|session| session.map(|session| session.to_string()));
            ("between", json!({"id": id.to_string(), "from": from, "to": to, "text": text}))
        }
        Update::MessageMore(id, text) => ("between", json!({"id": id.to_string(), "more": text})),
        Update::Plan(steps) => {
            let step = |step: &cadenza_core::agent::Step| {
                let status = match step.status {
                    StepStatus::Pending => "pending",
                    StepStatus::UnderWay => "running",
                    StepStatus::Completed => "completed",
                };
                json!({"text": step.text, "status": status})
            };
            ("plan", json!({"steps": steps.iter().map(step).collect::<Vec<_>>()}))
        }
        Update::Subagent { session, title, doing } => {
            let (doing, why) = match doing {
                Some(Doing::Working) => (Some("working"), None),
                Some(Doing::Waiting) => (Some("waiting"), None),
                Some(Doing::Ended(ending)) => {
                    let (ending, why) = self::ending(ending);
                    (Some(ending), why)
                }
                Some(Doing::Unknown) | None => (None, None),
            };
            ("subagent", json!({"subagent": session.to_string(), "title": title, "doing": doing, "why": why}))
        }
        Update::Commands(commands) => {
            let command = |command: &cadenza_core::agent::AgentCommand| {
                said(json!({"name": command.name, "about": command.about, "takes": command.takes}))
            };
            ("commands", json!({"commands": commands.iter().map(command).collect::<Vec<_>>()}))
        }
        Update::Usage(usage) => {
            let cost = usage.cost.map(|cost| json!({"amount": cost.amount, "currency": cost.currency}));
            ("usage", json!({"used": usage.used, "size": usage.size, "cost": cost}))
        }
        // All of them are told of at once, whoever changed them.
        Update::Settings(_) => return None,
    })
}

/// Whose a tool is, and the server's name if it is of one.
fn origin(tool: &Tool) -> (&'static str, Option<&str>) {
    match &tool.origin {
        Origin::Own => ("agent", None),
        Origin::Server(server) => ("server", Some(server)),
        Origin::OtherServer(server) => ("other_server", Some(server)),
        Origin::Unsaid => ("unknown", None),
    }
}

fn tool(call: &ToolCall) -> Json {
    let (origin, server) = call.tool.as_ref().map_or(("unknown", None), origin);
    json!({
        "id": call.id.to_string(), "name": call.tool.as_ref().map(|tool| &tool.name), "origin": origin, "server": server,
        "subagent": call.subagent.as_ref().map(ToString::to_string), "title": call.title, "status": tool_status(call.status), "only_reads": call.is_read,
        "content": call.content.iter().map(tool_content).collect::<Vec<_>>(), "places": call.places,
        "input": call.input.as_ref().map(|input| &input.all),
    })
}

fn tool_status(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::UnderWay => "running",
        ToolStatus::Completed => "completed",
        ToolStatus::Failed => "failed",
    }
}

fn tool_content(content: &ToolContent) -> Json {
    match content {
        ToolContent::Text(text) => json!({"text": text}),
        ToolContent::Diff { path, old, new } => json!({"path": path, "old": old, "new": new}),
    }
}

fn request(Request { id, to, session, title, what }: Request) -> Json {
    let to = match to {
        To::Terminal => "terminal",
        To::Host => "host",
        To::Refuse => "refuse",
        To::Approve => "approve",
    };
    let mut asked = json!({
        "request": number(id), "to": to, "session": session.map(|session| session.to_string()), "title": title,
    });
    match what {
        Requested::Permission { call, options } => {
            asked["kind"] = json!("permission");
            asked["tool"] = call.as_ref().map(|call| said(tool(call))).unwrap_or_default();
            let option = |option: &cadenza_core::agent::Permission| {
                let effect = match option.effect {
                    Effect::AllowOnce => Some("allow_once"),
                    Effect::AllowAlways => Some("allow_always"),
                    Effect::RejectOnce => Some("reject_once"),
                    Effect::RejectAlways => Some("reject_always"),
                    Effect::Unknown => None,
                };
                said(json!({"id": option.id.to_string(), "name": option.name, "effect": effect}))
            };
            asked["options"] = options.iter().map(option).collect();
        }
        Requested::Form { message, form } => {
            asked["kind"] = json!("form");
            asked["message"] = json!(message);
            asked["fields"] = fields(&form);
        }
        Requested::SignIn { why, ways } => {
            asked["kind"] = json!("sign_in");
            asked["message"] = json!(why);
            let way = |way: &cadenza_core::agent::SignIn| json!({"id": way.id.to_string(), "name": way.name, "needs_terminal": way.command.is_some()});
            asked["ways"] = ways.iter().map(way).collect();
        }
    }
    asked
}

fn fields(form: &Form) -> Json {
    let value = |value: &form::Value| match value {
        form::Value::Text(text) => json!(text),
        form::Value::Integer(number) => json!(number),
        form::Value::Number(number) => json!(number),
        form::Value::Boolean(is_so) => json!(is_so),
        form::Value::Many(all) => json!(all),
    };
    let detail = |detail: &str| json!((!detail.is_empty()).then_some(detail));
    let choices = |choices: &[form::Choice]| {
        let choice = |choice: &form::Choice| {
            said(json!({"value": value(&choice.value), "name": choice.label, "detail": detail(&choice.detail)}))
        };
        choices.iter().map(choice).collect::<Vec<_>>()
    };
    let field = |field: &Field| {
        let mut told = match &field.input {
            Input::Text { value, holds } => {
                // What it can be at all is no limit to tell of. JSON has no number for infinity.
                let (takes, least, most) = match *holds {
                    Holds::Text { least, most } => {
                        ("text", json!((least > 0).then_some(least)), json!((most < usize::MAX).then_some(most)))
                    }
                    Holds::Integer { least, most } => (
                        "integer",
                        json!((least > i64::MIN).then_some(least)),
                        json!((most < i64::MAX).then_some(most)),
                    ),
                    Holds::Number { least, most } => ("number", json!(least), json!(most)),
                };
                let default = (!value.is_empty()).then_some(value);
                json!({"takes": takes, "least": least, "most": most, "default": default})
            }
            Input::One { choices: all, chosen } => {
                let default = chosen.map(|at| value(&all[at].value));
                json!({"takes": "one", "choices": choices(all), "default": default})
            }
            Input::Many { choices: all, chosen, least, most, .. } => {
                let default: Vec<_> = chosen.iter().map(|at| value(&all[*at].value)).collect();
                let most = (*most < usize::MAX).then_some(most);
                json!({"takes": "many", "choices": choices(all), "least": least, "most": most, "default": default})
            }
        };
        told["name"] = json!(field.name);
        told["label"] = json!(field.label);
        told["detail"] = detail(&field.detail);
        told["required"] = json!(field.is_required);
        said(told)
    };
    form.fields().iter().map(field).collect()
}

fn number(id: Option<u64>) -> String {
    id.map_or_else(|| SIGN_IN.to_owned(), |id| id.to_string())
}

fn name(by: By) -> &'static str {
    match by {
        By::Person => "person",
        By::Host => "host",
        By::Agent => "agent",
        By::Policy => "policy",
        By::Timeout => "timeout",
    }
}

fn outcome(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Allowed => "allowed",
        Outcome::Refused => "refused",
        Outcome::Answered => "answered",
        Outcome::Declined => "declined",
        Outcome::SignedIn => "signed_in",
        Outcome::Failed => "failed",
        Outcome::Cancelled => "cancelled",
    }
}

fn ending(ending: Ending) -> (&'static str, Option<String>) {
    match ending {
        Ending::Finished => ("finished", None),
        Ending::Cancelled => ("cancelled", None),
        Ending::TokenLimit => ("token_limit", None),
        Ending::RequestLimit => ("request_limit", None),
        Ending::Refused => ("refused", None),
        Ending::Failed(why) => ("failed", Some(why)),
        Ending::Unsaid => ("unknown", None),
    }
}

pub fn reason(reason: Reason) -> &'static str {
    match reason {
        Reason::Gone => "gone",
        Reason::SignIn => "sign_in",
        Reason::NotReady => "not_ready",
        Reason::Working => "busy",
        Reason::NoSession => "no_session",
        Reason::NoResume => "no_resume",
        Reason::NoImages => "no_images",
        Reason::NoEmbeds => "no_embeds",
        Reason::Held => "held",
        Reason::Driven => "driven",
        Reason::Locked => "locked",
        Reason::Command => "command",
    }
}
