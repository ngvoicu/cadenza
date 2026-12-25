//! Speaks version 1 of the Agent Client Protocol with an agent: runs its process, and turns what it
//! writes into the events of [`cadenza_core::agent`].

mod convert;
mod question;
mod setup;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AuthCapabilities, AuthenticateRequest, CancelNotification, ClientCapabilities, ClientSessionCapabilities,
    CloseSessionRequest, ContentBlock, CreateElicitationRequest, CreateElicitationResponse, ElicitationAcceptAction,
    ElicitationAction, ElicitationCapabilities, ElicitationFormCapabilities, ElicitationMode, ElicitationScope,
    Implementation, InitializeRequest, ListSessionsRequest, LoadSessionRequest, Meta, NewSessionRequest,
    NoticeCapabilities, PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionConfigOption, SessionId, SessionModeState, SessionNotification,
    SetSessionConfigOptionRequest, SetSessionModeRequest, SubagentCapabilities,
};
use agent_client_protocol::{
    AcpAgent, AcpAgentConfig, Agent, Client, Error, ErrorCode, RequestCancellation, Result, is_connection_terminated,
    is_incoming_transport_closed,
};
use cadenza_core::agent::{self, AgentHandle, Answer, Ask, Askable, Asked, Build, Can, Command, Ending, Event, Update};
use cadenza_core::config::AgentProfile;
use cadenza_core::profile;
use cadenza_core::settings::Setting;
use futures::channel::{mpsc, oneshot};
use futures::{FutureExt as _, StreamExt as _};

use setup::Setups;

/// The name by which an agent knows this client.
const CLIENT: &str = "cadenza-acp";

/// The way to an agent. When it is dropped the agent is asked to go.
pub struct Handle(mpsc::UnboundedSender<Command>);

impl AgentHandle for Handle {
    fn send(&self, command: Command) {
        self.0.unbounded_send(command).ok();
    }
}

/// What the parts of a connection share.
struct Shared {
    tell: Box<dyn Fn(Event) + Send + Sync>,
    setups: Setups,
    /// How many times the agent has asked the person something.
    asked: AtomicU64,
    /// The subagents known only by the marks on what they say.
    marked: Mutex<HashSet<agent::SessionId>>,
}

/// Starts `agent` in `cwd`, where it may ask for what is `askable`, and tells what it says, in order.
/// The thread ends once its process is gone.
pub fn start(
    agent: AgentProfile,
    cwd: PathBuf,
    askable: Askable,
    tell: impl Fn(Event) + Send + Sync + 'static,
) -> (Handle, JoinHandle<()>) {
    let (sender, mut commands) = mpsc::unbounded();
    let shared = Arc::new(Shared {
        tell: Box::new(tell),
        setups: Setups::default(),
        asked: AtomicU64::new(0),
        marked: Mutex::default(),
    });
    let thread = std::thread::spawn(move || {
        let mut next = Ok(Some(agent));
        while let Ok(Some(agent)) = next {
            let config = AcpAgentConfig::new(agent.command).args(agent.args).envs(agent.env);
            let ended = connect(AcpAgent::new(config), cwd.clone(), askable, &mut commands, &shared);
            next = futures::executor::block_on(ended);
        }
        shared.tell(Event::Exited(next.err().map(|error| describe(&error))));
    });
    (Handle(sender), thread)
}

/// Runs one process of the agent to its end. Gives how to start it again, if that is why it ended.
async fn connect(
    agent: AcpAgent,
    cwd: PathBuf,
    askable: Askable,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    shared: &Arc<Shared>,
) -> Result<Option<AgentProfile>> {
    let [on_update, on_permission, on_question, on_ask, main] = std::array::from_fn(|_| Arc::clone(shared));
    Client
        .v1()
        .name(CLIENT)
        .on_receive_notification(
            async move |notification: SessionNotification, _| {
                let SessionNotification { session_id, update, .. } = notification;
                let settings = on_update.setups.follow(&session_id, &update);
                let subagent = convert::marked(&update);
                if let Some(update) = settings.or_else(|| convert::update(update)) {
                    let session = convert::session(&session_id);
                    let speaks = subagent.map(|(subagent, title)| on_update.introduce(&session, subagent, title));
                    on_update.tell(Event::Update(speaks.unwrap_or(session), update));
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, cx: ConnectionTo<Agent>| {
                let (call, mut change) = convert::change(request.tool_call);
                let options = request.options.into_iter().map(convert::permission).collect();
                let session = convert::session(&request.session_id);
                change.subagent.take_if(|subagent| *subagent == session);
                let (id, answered) = on_permission.ask(|answer| Asked::Permission {
                    session,
                    call,
                    change: Box::new(change),
                    options,
                    answer,
                });
                let (cancellation, shared) = (responder.cancellation(), Arc::clone(&on_permission));
                cx.spawn(async move {
                    let answer = answer_to(id, answered, &cancellation, &shared).await;
                    responder.respond_with_result(answer.map(|chosen| {
                        RequestPermissionResponse::new(chosen.map_or(RequestPermissionOutcome::Cancelled, |option| {
                            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option.to_string()))
                        }))
                    }))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: CreateElicitationRequest, responder, cx: ConnectionTo<Agent>| {
                let form = match request.mode {
                    ElicitationMode::Form(form) if askable.forms => form,
                    _ => return responder.respond_with_error(Error::invalid_params().data("this mode is not offered")),
                };
                let session = match form.scope {
                    ElicitationScope::Session(scope) => Some(convert::session(&scope.session_id)),
                    _ => None,
                };
                let (message, form) = (request.message, convert::form(&form.requested_schema));
                let (id, answered) = on_question.ask(|answer| Asked::Question { session, message, form, answer });
                let (cancellation, shared) = (responder.cancellation(), Arc::clone(&on_question));
                cx.spawn(async move {
                    let answer = answer_to(id, answered, &cancellation, &shared).await;
                    responder.respond_with_result(answer.map(|answer| {
                        CreateElicitationResponse::new(match answer {
                            Some(Some(content)) => ElicitationAction::Accept(
                                ElicitationAcceptAction::new().content(convert::content_of(content)),
                            ),
                            Some(None) => ElicitationAction::Decline,
                            None => ElicitationAction::Cancel,
                        })
                    }))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: question::Request, responder, cx: ConnectionTo<Agent>| {
                if !askable.forms {
                    return responder.respond_with_error(Error::invalid_params().data("forms are not offered"));
                }
                let session = Some(convert::session(&request.session_id));
                let (message, form, questions) = request.into_form();
                let (id, answered) =
                    on_ask.ask(|answer| Asked::Question { session, message, form: Some(form), answer });
                let (cancellation, shared) = (responder.cancellation(), Arc::clone(&on_ask));
                cx.spawn(async move {
                    let answer = answer_to(id, answered, &cancellation, &shared).await;
                    responder.respond_with_result(answer.map(|answer| question::Response::new(questions, answer)))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(agent, async move |cx: ConnectionTo<Agent>| {
            cx.spawn(greet(cx.clone(), askable, Arc::clone(&main)))?;
            loop {
                // The agent closing its end is not waited for with a command: it may never come.
                let command = futures::select_biased! {
                    command = commands.next() => command,
                    () = cx.incoming_closed().fuse() => None,
                };
                match command {
                    None => return Ok(None),
                    Some(Command::StartAgain(agent)) => return Ok(Some(agent)),
                    Some(command) => run(command, &cx, &cwd, &main)?,
                }
            }
        })
        .await
}

impl Shared {
    fn tell(&self, event: Event) {
        (self.tell)(event);
    }

    /// Tells of a `subagent` of `session` before it is first heard, as the agent does not. Gives it.
    fn introduce(
        &self,
        session: &agent::SessionId,
        subagent: agent::SessionId,
        title: Option<String>,
    ) -> agent::SessionId {
        if self.marked.lock().unwrap_or_else(PoisonError::into_inner).insert(subagent.clone()) {
            let update = Update::Subagent { session: subagent.clone(), title, doing: None };
            self.tell(Event::Update(session.clone(), update));
        }
        subagent
    }

    /// Asks the person `what`, given the way back. Gives its number, and where the answer comes in.
    fn ask<T: Send + 'static>(&self, what: impl FnOnce(Answer<T>) -> Asked) -> (u64, oneshot::Receiver<T>) {
        let id = self.asked.fetch_add(1, Ordering::Relaxed);
        let (sender, answered) = oneshot::channel();
        // An agent that no longer waits for it has withdrawn, and says so.
        let answer = Answer::new(move |answer| drop(sender.send(answer)));
        self.tell(Event::Ask(Ask { id, what: what(answer) }));
        (id, answered)
    }

    /// A setting was to be another, unless the agent went away.
    fn set(&self, number: u64, session: agent::SessionId, outcome: Result<Vec<Setting>>) {
        match outcome {
            Err(error) if is_gone(&error) => {}
            outcome => {
                self.tell(Event::Configured(number, session, outcome.map_err(|error| describe(&error))));
            }
        }
    }

    fn opened(&self, opened: Result<(SessionId, Option<Vec<SessionConfigOption>>, Option<SessionModeState>)>) {
        match opened {
            Ok((session, options, modes)) => {
                let settings = self.setups.opened(&session, options.unwrap_or_default(), modes);
                self.tell(Event::Opened(convert::session(&session), settings));
            }
            Err(error) if error.code == ErrorCode::AUTH_REQUIRED => self.tell(Event::SignInNeeded(describe(&error))),
            Err(error) if is_gone(&error) => {}
            Err(error) => self.tell(Event::NotOpened(describe(&error))),
        }
    }
}

/// The person's answer; none when they gave none, and an error when the agent withdrew.
async fn answer_to<T>(
    id: u64,
    answered: oneshot::Receiver<T>,
    cancellation: &RequestCancellation,
    shared: &Shared,
) -> Result<Option<T>> {
    let answer = cancellation.run_until_cancelled(async { Ok(answered.await.ok()) }).await;
    if answer.is_err() {
        shared.tell(Event::Withdrawn(id));
    }
    answer
}

fn run(command: Command, cx: &ConnectionTo<Agent>, cwd: &Path, shared: &Arc<Shared>) -> Result<()> {
    let shared = Arc::clone(shared);
    match command {
        // It ends the connection, and has no part in one.
        Command::StartAgain(_) => Ok(()),
        // In order with the updates: all that a session had in it is told before it is open.
        Command::Open(None, terms) => {
            let request = NewSessionRequest::new(cwd)
                .mcp_servers(convert::servers(terms.servers))
                .system_prompt(terms.system_prompt.map(convert::system_prompt))
                .meta(Some(terms.meta).filter(|meta| !meta.is_empty()));
            cx.prepare_request(request).on_receiving_result(async move |opened| {
                shared.opened(opened.map(|opened| (opened.session_id, opened.config_options, opened.modes)));
                Ok(())
            })
        }
        Command::Open(Some(session), terms) => {
            let session = SessionId::new(session.to_string());
            let request = LoadSessionRequest::new(session.clone(), cwd)
                .mcp_servers(convert::servers(terms.servers))
                .system_prompt(terms.system_prompt.map(convert::system_prompt))
                .meta(Some(terms.meta).filter(|meta| !meta.is_empty()));
            cx.prepare_request(request).on_receiving_result(async move |opened| {
                shared.opened(opened.map(|opened| (session, opened.config_options, opened.modes)));
                Ok(())
            })
        }
        // Whether it closes makes no difference here: the session is left either way.
        Command::Close(session) => {
            cx.prepare_request(CloseSessionRequest::new(session.to_string())).on_receiving_result(async |_| Ok(()))
        }
        Command::List => cx.spawn(list(cx.clone(), cwd.to_owned(), shared)),
        Command::Set(number, session, setting, value) => {
            let id = SessionId::new(session.to_string());
            if let Some(mode) = shared.setups.older_mode(&id, &setting, &value) {
                let request = SetSessionModeRequest::new(id.clone(), mode.clone());
                return cx.prepare_request(request).on_receiving_result(async move |set| {
                    shared.set(number, session, set.map(|_| shared.setups.mode_set(&id, mode)));
                    Ok(())
                });
            }
            let request = SetSessionConfigOptionRequest::new(id.clone(), setting.to_string(), convert::value(value));
            cx.prepare_request(request).on_receiving_result(async move |set| {
                shared.set(number, session, set.map(|set| shared.setups.configured(&id, set.config_options)));
                Ok(())
            })
        }
        Command::SignIn(method) => cx
            .prepare_request(AuthenticateRequest::new(method.to_string()))
            .on_receiving_result(async move |signed_in| {
                shared.tell(signed_in.map_or_else(|error| Event::SignInNeeded(describe(&error)), |_| Event::SignedIn));
                Ok(())
            }),
        Command::Prompt(session, text, attached) => {
            // In order with the updates: the turn's last ones are told before its end.
            let said = std::iter::once(ContentBlock::from(text));
            let content = said.chain(attached.into_iter().map(convert::attachment)).collect();
            let request = PromptRequest::new(session.to_string(), content);
            cx.prepare_request(request).on_receiving_result(async move |ended| {
                match ended {
                    Ok(ended) => shared.tell(Event::TurnEnded(convert::ending(ended.stop_reason))),
                    Err(error) if is_gone(&error) => {}
                    Err(error) if error.code == ErrorCode::AUTH_REQUIRED => {
                        shared.tell(Event::SignInNeeded(describe(&error)));
                    }
                    Err(error) => shared.tell(Event::TurnEnded(Ending::Failed(describe(&error)))),
                }
                Ok(())
            })
        }
        Command::Cancel(session) => cx.send_notification(CancelNotification::new(session.to_string())),
    }
}

/// Whether it failed because the agent went away, which is told of as that.
fn is_gone(error: &Error) -> bool {
    is_connection_terminated(error) || is_incoming_transport_closed(error)
}

async fn list(cx: ConnectionTo<Agent>, cwd: PathBuf, shared: Arc<Shared>) -> Result<()> {
    /// The last sessions are what is looked for: nobody reads through thousands.
    const MAX_PAGES: usize = 5;
    let mut sessions = Vec::new();
    let mut request = ListSessionsRequest::new().cwd(cwd);
    for _ in 0..MAX_PAGES {
        match cx.send_request(request.clone()).block_task().await {
            Ok(page) => {
                sessions.extend(page.sessions.into_iter().map(convert::earlier));
                request.cursor = page.next_cursor;
            }
            Err(error) => {
                if !is_gone(&error) {
                    shared.tell(Event::Refused(describe(&error)));
                }
                return Ok(());
            }
        }
        if request.cursor.is_none() {
            break;
        }
    }
    shared.tell(Event::Sessions(sessions));
    Ok(())
}

async fn greet(cx: ConnectionTo<Agent>, askable: Askable, shared: Arc<Shared>) -> Result<()> {
    let capabilities = ClientCapabilities::new()
        .elicitation(askable.forms.then(|| ElicitationCapabilities::new().form(ElicitationFormCapabilities::new())))
        .subagents(SubagentCapabilities::new())
        .auth(AuthCapabilities::new().terminal(askable.sign_in_commands))
        .session(ClientSessionCapabilities::new().notices(NoticeCapabilities::new()));
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(capabilities)
        .client_info(Implementation::new(CLIENT, env!("CARGO_PKG_VERSION")));
    let agent = cx.send_request(request).block_task().await?;
    if agent.protocol_version != ProtocolVersion::V1 {
        return Err(Error::internal_error().data("the agent does not speak ACP version 1"));
    }
    let version = |meta: Meta| Some(meta.get("agentVersion")?.as_str()?.to_owned());
    let build = match agent.agent_info {
        Some(agent) => Build { name: agent.name, version: agent.version },
        // Grok says only its version, and in a place of its own.
        None => Build { name: String::new(), version: agent.meta.and_then(version).unwrap_or_default() },
    };
    let extensions = extensions(agent.agent_capabilities.meta.as_ref());
    let sessions = agent.agent_capabilities.session_capabilities;
    let can = Can {
        load: agent.agent_capabilities.load_session,
        list: sessions.list.is_some(),
        close: sessions.close.is_some(),
        reach: agent.agent_capabilities.mcp_capabilities.http,
        see: agent.agent_capabilities.prompt_capabilities.image,
        embed: agent.agent_capabilities.prompt_capabilities.embedded_context,
        // Qwen takes the address for the path as it is written, and leaves out what is ignored or elsewhere.
        loses_links: build.name == "qwen-code",
        be_told: sessions.system_prompt.is_some(),
        be_told_anew: sessions.system_prompt.is_some_and(|it| it.mode.is_some_and(|mode| mode.override_.is_some())),
    };
    let sign_ins = agent.auth_methods.iter().map(convert::sign_in).collect();
    shared.tell(Event::Connected { sign_ins, can, build, extensions });
    Ok(())
}

/// The known `_meta` extensions announced in `agentCapabilities._meta`.
fn extensions(meta: Option<&Meta>) -> Vec<&'static str> {
    let mut found = Vec::new();
    let antigravity_append = meta
        .and_then(|meta| meta.get("antigravity")?.get("systemPrompt")?.get("append"))
        .is_some_and(|value| *value == true);
    if antigravity_append {
        found.push(profile::ANTIGRAVITY_SYSTEM_PROMPT_APPEND);
    }
    found
}

/// An error in words: what it says, and what it adds in its data. Data that is not in words is for
/// programs, and is shown only when nothing else tells what went wrong.
fn describe(error: &Error) -> String {
    let is_said = error.message != Error::internal_error().message;
    let added = match &error.data {
        Some(data) => {
            match ["message", "details", "error"].iter().find_map(|key| data.get(key)).unwrap_or(data).as_str() {
                Some(said) => said.to_owned(),
                None if is_said => String::new(),
                None => data.to_string(),
            }
        }
        None => String::new(),
    };
    if added.is_empty() || error.message.contains(&added) {
        return error.message.clone();
    }
    format!("{}: {added}", error.message)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_error_is_told_in_words() {
        let told = |message: &str, data| {
            let mut error = Error::internal_error();
            message.clone_into(&mut error.message);
            describe(&error.data(data))
        };
        assert_eq!(told("Quota exhausted.", json!({"kind": "resource_exhausted"})), "Quota exhausted.");
        assert_eq!(told("Internal error", json!({"kind": "overloaded"})), r#"Internal error: {"kind":"overloaded"}"#);
        assert_eq!(told("Internal error", json!({"details": "No such model"})), "Internal error: No such model");
        assert_eq!(told("Invalid params", json!("no cwd")), "Invalid params: no cwd");
    }

    #[test]
    fn known_meta_extensions_are_read_from_agent_capabilities() {
        let of = |value: serde_json::Value| {
            let meta = serde_json::from_value::<Option<Meta>>(value).ok().flatten();
            extensions(meta.as_ref())
        };
        assert_eq!(
            of(json!({"antigravity": {"systemPrompt": {"append": true}, "tier": true}})),
            [profile::ANTIGRAVITY_SYSTEM_PROMPT_APPEND]
        );
        for other in [
            json!(null),
            json!({}),
            json!({"antigravity": {"systemPrompt": {"append": false}}}),
            json!({"antigravity": {"systemPrompt": {"append": "yes"}}}),
            json!({"antigravity": {"systemPrompt": {"override": true}}}),
        ] {
            assert_eq!(of(other.clone()), Vec::<&str>::new(), "{other}");
        }
    }
}
