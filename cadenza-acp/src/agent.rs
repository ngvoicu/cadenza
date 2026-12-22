//! The agent: its process, and the ACP v1 connection to it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AuthMethod, AuthMethodId, AuthenticateRequest, CancelNotification, ClientCapabilities, CloseSessionRequest,
    ContentBlock, CreateElicitationRequest, CreateElicitationResponse, ElicitationAction, ElicitationCapabilities,
    ElicitationFormCapabilities, ElicitationMode, ElicitationSchema, ElicitationScope, Implementation,
    InitializeRequest, ListSessionsRequest, LoadSessionRequest, McpServer, NewSessionRequest, PermissionOption,
    PermissionOptionId, PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionConfigId, SessionConfigOption, SessionConfigOptionValue, SessionId, SessionInfo,
    SessionModeId, SessionModeState, SessionNotification, SessionUpdate, SetSessionConfigOptionRequest,
    SetSessionModeRequest, StopReason, SubagentCapabilities, ToolCallUpdate,
};
use agent_client_protocol::{
    AcpAgent, AcpAgentConfig, Agent, Client, Error, ErrorCode, RequestCancellation, Result, is_connection_terminated,
    is_incoming_transport_closed,
};
use futures::channel::{mpsc as commands, oneshot};
use futures::{FutureExt as _, StreamExt as _};

/// What the agent says and asks, in the order it did.
#[derive(Debug)]
pub enum Event {
    /// It is connected. These are the ways to sign in to it, and what it can do.
    Connected {
        sign_ins: Vec<AuthMethod>,
        can: Can,
    },
    /// The session is open, and all there was in it has been told.
    Opened {
        session: SessionId,
        /// How it is set up: its model, for one.
        options: Vec<SessionConfigOption>,
        /// Its modes, when they are told of in the older way.
        modes: Option<SessionModeState>,
    },
    /// It opened none, and why.
    NotOpened(String),
    /// The session is set up in another way, as the person asked.
    Configured(SessionId, Vec<SessionConfigOption>),
    /// The same of its mode, which was set in the older way.
    ModeSet(SessionId, SessionModeId),
    /// The sessions there are in this folder.
    Sessions(Vec<SessionInfo>),
    /// It did not do something the person asked for besides a turn, and why.
    Refused(String),
    /// There is no session, or no longer one that may be used: the person has to sign in.
    SignInNeeded(String),
    SignedIn,
    Update(SessionId, SessionUpdate),
    Ask(Ask),
    /// The agent no longer waits for the answer to this.
    Withdrawn(u64),
    TurnEnded(std::result::Result<StopReason, Error>),
    /// It is gone, and why when it did not go by itself.
    Exited(Option<String>),
}

/// What the agent can do besides opening new sessions.
#[derive(Debug, Default, Clone, Copy)]
pub struct Can {
    pub load: bool,
    pub list: bool,
    pub close: bool,
    /// Use MCP servers that have a web address.
    pub reach: bool,
}

/// Something the agent waits for the person to answer.
#[derive(Debug)]
pub struct Ask {
    pub id: u64,
    pub what: Asked,
}

/// Leaving one unanswered, by dropping it, cancels it.
#[derive(Debug)]
pub enum Asked {
    Permission {
        session: SessionId,
        tool: ToolCallUpdate,
        options: Vec<PermissionOption>,
        answer: oneshot::Sender<PermissionOptionId>,
    },
    Question {
        /// None when it is about signing in or the like.
        session: Option<SessionId>,
        message: String,
        schema: ElicitationSchema,
        answer: oneshot::Sender<ElicitationAction>,
    },
}

#[derive(Debug)]
pub enum Command {
    SignIn(AuthMethodId),
    /// Open this session again, or a new one, and give it these servers.
    Open(Option<SessionId>, Vec<McpServer>),
    Close(SessionId),
    /// Tell which sessions there are.
    List,
    Set(SessionId, SessionConfigId, SessionConfigOptionValue),
    SetMode(SessionId, SessionModeId),
    Prompt(SessionId, String),
    Cancel(SessionId),
}

/// The way to the agent. When it is dropped the agent is asked to go.
pub type Commands = commands::UnboundedSender<Command>;

type Events = Arc<dyn Fn(Event) + Send + Sync>;

/// Starts the agent in `cwd`. The thread ends once its process is gone.
pub fn start<E: From<Event> + Send + 'static>(
    config: AcpAgentConfig,
    cwd: PathBuf,
    events: mpsc::Sender<E>,
) -> (Commands, JoinHandle<()>) {
    let (sender, receiver) = commands::unbounded();
    // Once nothing listens the program is on its way out, and there is no one to tell.
    let tell: Events = Arc::new(move |event| drop(events.send(event.into())));
    let thread = std::thread::spawn(move || {
        let ended = futures::executor::block_on(connect(AcpAgent::new(config), cwd, receiver, &tell));
        tell(Event::Exited(ended.err().map(|error| describe(&error))));
    });
    (sender, thread)
}

async fn connect(
    agent: AcpAgent,
    cwd: PathBuf,
    mut commands: commands::UnboundedReceiver<Command>,
    tell: &Events,
) -> Result<()> {
    let ids = Arc::new(AtomicU64::new(0));
    let [on_update, on_permission, on_question, main] = std::array::from_fn(|_| Arc::clone(tell));
    let question_ids = Arc::clone(&ids);
    Client
        .v1()
        .name("cadenza-acp")
        .on_receive_notification(
            async move |notification: SessionNotification, _| {
                on_update(Event::Update(notification.session_id, notification.update));
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, cx: ConnectionTo<Agent>| {
                let id = ids.fetch_add(1, Ordering::Relaxed);
                let (answer, answered) = oneshot::channel();
                let (session, tool) = (request.session_id, request.tool_call);
                let what = Asked::Permission { session, tool, options: request.options, answer };
                on_permission(Event::Ask(Ask { id, what }));
                let (cancellation, tell) = (responder.cancellation(), Arc::clone(&on_permission));
                cx.spawn(async move {
                    let answer = answer_to(id, answered, &cancellation, &tell).await;
                    responder.respond_with_result(answer.map(|chosen| {
                        RequestPermissionResponse::new(chosen.map_or(RequestPermissionOutcome::Cancelled, |option| {
                            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option))
                        }))
                    }))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: CreateElicitationRequest, responder, cx: ConnectionTo<Agent>| {
                let ElicitationMode::Form(form) = request.mode else {
                    return responder.respond_with_error(Error::invalid_params().data("only forms are supported"));
                };
                let id = question_ids.fetch_add(1, Ordering::Relaxed);
                let (answer, answered) = oneshot::channel();
                let session = match form.scope {
                    ElicitationScope::Session(scope) => Some(scope.session_id),
                    _ => None,
                };
                let what = Asked::Question { session, message: request.message, schema: form.requested_schema, answer };
                on_question(Event::Ask(Ask { id, what }));
                let (cancellation, tell) = (responder.cancellation(), Arc::clone(&on_question));
                cx.spawn(async move {
                    let answer = answer_to(id, answered, &cancellation, &tell).await;
                    responder.respond_with_result(
                        answer
                            .map(|action| CreateElicitationResponse::new(action.unwrap_or(ElicitationAction::Cancel))),
                    )
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(agent, async move |cx: ConnectionTo<Agent>| {
            cx.spawn(greet(cx.clone(), Arc::clone(&main)))?;
            loop {
                // The agent closing its end is not waited for with a command: it may never come.
                let command = futures::select_biased! {
                    command = commands.next() => command,
                    () = cx.incoming_closed().fuse() => None,
                };
                let Some(command) = command else { return Ok(()) };
                run(command, &cx, &cwd, &main)?;
            }
        })
        .await
}

/// The person's answer; none when they gave none, and an error when the agent withdrew.
async fn answer_to<T>(
    id: u64,
    answered: oneshot::Receiver<T>,
    cancellation: &RequestCancellation,
    tell: &Events,
) -> Result<Option<T>> {
    let answer = cancellation.run_until_cancelled(async { Ok(answered.await.ok()) }).await;
    if answer.is_err() {
        tell(Event::Withdrawn(id));
    }
    answer
}

fn run(command: Command, cx: &ConnectionTo<Agent>, cwd: &std::path::Path, tell: &Events) -> Result<()> {
    match command {
        // In order with the updates: all that a session had in it is told before it is open.
        Command::Open(None, servers) => {
            let tell = Arc::clone(tell);
            cx.prepare_request(NewSessionRequest::new(cwd).mcp_servers(servers)).on_receiving_result(
                async move |opened| {
                    opened_or_not(opened.map(|opened| (opened.session_id, opened.config_options, opened.modes)), &tell);
                    Ok(())
                },
            )
        }
        Command::Open(Some(session), servers) => {
            let tell = Arc::clone(tell);
            let request = LoadSessionRequest::new(session.clone(), cwd).mcp_servers(servers);
            cx.prepare_request(request).on_receiving_result(async move |opened| {
                opened_or_not(opened.map(|opened| (session, opened.config_options, opened.modes)), &tell);
                Ok(())
            })
        }
        // Whether it closes makes no difference here: the session is left either way.
        Command::Close(session) => {
            cx.prepare_request(CloseSessionRequest::new(session)).on_receiving_result(async |_| Ok(()))
        }
        Command::List => cx.spawn(list(cx.clone(), cwd.to_owned(), Arc::clone(tell))),
        Command::Set(session, setting, value) => {
            let tell = Arc::clone(tell);
            let request = SetSessionConfigOptionRequest::new(session.clone(), setting, value);
            cx.prepare_request(request).on_receiving_result(async move |set| {
                match set {
                    Ok(set) => tell(Event::Configured(session, set.config_options)),
                    Err(error) => refused(&error, &tell),
                }
                Ok(())
            })
        }
        Command::SetMode(session, mode) => {
            let tell = Arc::clone(tell);
            let request = SetSessionModeRequest::new(session.clone(), mode.clone());
            cx.prepare_request(request).on_receiving_result(async move |set| {
                match set {
                    Ok(_) => tell(Event::ModeSet(session, mode)),
                    Err(error) => refused(&error, &tell),
                }
                Ok(())
            })
        }
        Command::SignIn(method) => {
            let (request, tell) = (cx.prepare_request(AuthenticateRequest::new(method)), Arc::clone(tell));
            request.on_receiving_result(async move |signed_in| {
                tell(signed_in.map_or_else(|error| Event::SignInNeeded(describe(&error)), |_| Event::SignedIn));
                Ok(())
            })
        }
        Command::Prompt(session, text) => {
            let tell = Arc::clone(tell);
            // In order with the updates: the turn's last ones are told before its end.
            cx.prepare_request(PromptRequest::new(session, vec![ContentBlock::from(text)])).on_receiving_result(
                async move |ended| {
                    if !ended.as_ref().is_err_and(is_gone) {
                        tell(Event::TurnEnded(ended.map(|ended| ended.stop_reason)));
                    }
                    Ok(())
                },
            )
        }
        Command::Cancel(session) => cx.send_notification(CancelNotification::new(session)),
    }
}

/// Whether it failed because the agent went away, which is told of as that.
fn is_gone(error: &Error) -> bool {
    is_connection_terminated(error) || is_incoming_transport_closed(error)
}

type Opened = (SessionId, Option<Vec<SessionConfigOption>>, Option<SessionModeState>);

fn opened_or_not(opened: Result<Opened>, tell: &Events) {
    match opened {
        Ok((session, options, modes)) => tell(Event::Opened { session, options: options.unwrap_or_default(), modes }),
        Err(error) if error.code == ErrorCode::AUTH_REQUIRED => tell(Event::SignInNeeded(describe(&error))),
        Err(error) if is_gone(&error) => {}
        Err(error) => tell(Event::NotOpened(describe(&error))),
    }
}

fn refused(error: &Error, tell: &Events) {
    if !is_gone(error) {
        tell(Event::Refused(describe(error)));
    }
}

async fn list(cx: ConnectionTo<Agent>, cwd: PathBuf, tell: Events) -> Result<()> {
    /// The last sessions are what is looked for: nobody reads through thousands.
    const MAX_PAGES: usize = 5;
    let mut sessions = Vec::new();
    let mut request = ListSessionsRequest::new().cwd(cwd);
    for _ in 0..MAX_PAGES {
        match cx.send_request(request.clone()).block_task().await {
            Ok(page) => {
                sessions.extend(page.sessions);
                request.cursor = page.next_cursor;
            }
            Err(error) => {
                refused(&error, &tell);
                return Ok(());
            }
        }
        if request.cursor.is_none() {
            break;
        }
    }
    tell(Event::Sessions(sessions));
    Ok(())
}

async fn greet(cx: ConnectionTo<Agent>, tell: Events) -> Result<()> {
    let capabilities = ClientCapabilities::new()
        .elicitation(ElicitationCapabilities::new().form(ElicitationFormCapabilities::new()))
        .subagents(SubagentCapabilities::new());
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(capabilities)
        .client_info(Implementation::new("cadenza-acp", env!("CARGO_PKG_VERSION")));
    let agent = cx.send_request(request).block_task().await?;
    if agent.protocol_version != ProtocolVersion::V1 {
        return Err(Error::internal_error().data("the agent does not speak ACP version 1"));
    }
    let sessions = agent.agent_capabilities.session_capabilities;
    let can = Can {
        load: agent.agent_capabilities.load_session,
        list: sessions.list.is_some(),
        close: sessions.close.is_some(),
        reach: agent.agent_capabilities.mcp_capabilities.http,
    };
    tell(Event::Connected { sign_ins: agent.auth_methods, can });
    Ok(())
}

/// An error in words: what it says, and what it adds in its data. Data that is not in words is for
/// programs, and is shown only when nothing else tells what went wrong.
pub fn describe(error: &Error) -> String {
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
}
