//! What the host says.

use std::collections::BTreeMap;
use std::path::PathBuf;

use cadenza_core::config::ServerEntry;
use cadenza_core::policy::{Need, Policy};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json};

use crate::Failure;

pub enum Method {
    Start(Box<Start>),
    Release(Release),
    Prompt(Prompt),
    Find(Find),
    Cancel,
    Answer(Answer),
    Set(Set),
    Close,
}

/// Which session to start, and what is wanted of it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub protocol: u32,
    pub agent: Agent,
    /// The folder to work in, from the root on.
    pub cwd: PathBuf,
    /// The one to go on with, or none for a new one.
    pub session: Option<Session>,
    /// The servers the agent is given, by name.
    #[serde(default)]
    pub servers: BTreeMap<String, ServerEntry>,
    #[serde(default)]
    pub policy: Policy,
}

/// One known by `name`, or the `command` that makes it speak ACP over its standard streams.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub name: Option<String>,
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    /// What `start` gave when the session was made.
    pub fingerprint: Option<String>,
    #[serde(default)]
    pub need: Need,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    /// What the host has seen to that is only given.
    #[serde(default)]
    pub accept: Vec<String>,
}

#[derive(PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub text: String,
    /// Files that go along, each as a link, or as what is in it if it is an image.
    #[serde(default)]
    pub files: Vec<PathBuf>,
    /// Files whose whole text goes along.
    #[serde(default)]
    pub embed: Vec<PathBuf>,
    /// What tells it from any other prompt, so that saying it again does not send it again.
    pub key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Find {
    pub key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub request: String,
    pub option: Option<String>,
    pub content: Option<Map<String, Json>>,
    pub way: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    pub setting: String,
    pub value: Json,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

/// Reads a call: the id to answer to, null when it has none, and what it asks for.
pub fn read(line: &str) -> (Json, Result<Method, Failure>) {
    let said = match serde_json::from_str::<Json>(line) {
        Ok(said) => said,
        Err(why) => return (Json::Null, Err(Failure::new("parse", why.to_string()))),
    };
    let id = said.get("id").filter(|id| id.is_string() || id.is_number()).cloned().unwrap_or_default();
    let params = said.get("params").cloned().unwrap_or_else(|| Json::Object(Map::new()));
    let method = match (said["method"].as_str(), said["jsonrpc"].as_str()) {
        (Some(method), Some("2.0")) if !id.is_null() => to_method(method, params),
        _ => {
            let why = "a call has \"jsonrpc\": \"2.0\", an \"id\" that is a string or a number, and a \"method\"";
            Err(Failure::new("request", why))
        }
    };
    (id, method)
}

fn to_method(method: &str, params: Json) -> Result<Method, Failure> {
    fn of<T: DeserializeOwned>(params: Json) -> Result<T, Failure> {
        serde_json::from_value(params).map_err(|why| Failure::invalid(why.to_string()))
    }
    Ok(match method {
        "start" => Method::Start(of(params)?),
        "release" => Method::Release(of(params)?),
        "prompt" => Method::Prompt(of(params)?),
        "find" => Method::Find(of(params)?),
        "cancel" => of(params).map(|Nothing {}| Method::Cancel)?,
        "answer" => Method::Answer(of(params)?),
        "set" => Method::Set(of(params)?),
        "close" => of(params).map(|Nothing {}| Method::Close)?,
        _ => return Err(Failure::new("method", format!("there is no \"{method}\""))),
    })
}
