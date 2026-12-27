//! Speaks version 1 of the Agent Client Protocol with an agent: runs its process, and turns what it
//! writes into the events of [`cadenza_core::agent`].

mod antigravity;
mod child;
mod convert;
mod question;
mod retrying;
mod setup;
mod xai;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    AuthCapabilities, AuthenticateRequest, CancelNotification, ClientCapabilities, ClientSessionCapabilities,
    CloseSessionRequest, ContentBlock, CreateElicitationRequest, CreateElicitationResponse, ElicitationAcceptAction,
    ElicitationAction, ElicitationCapabilities, ElicitationFormCapabilities, ElicitationMode, ElicitationScope,
    Implementation, InitializeRequest, ListSessionsRequest, LoadSessionRequest, Meta, NewSessionRequest,
    NoticeCapabilities, PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionConfigOption, SessionId, SessionModeState, SessionNotification, SessionUpdate,
    SetSessionConfigOptionRequest, SetSessionModeRequest, SubagentCapabilities,
};
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::{
    AcpAgent, AcpAgentConfig, Agent, Client, Error, ErrorCode, JsonRpcResponse, RequestCancellation, Result,
    is_connection_terminated, is_incoming_transport_closed,
};
use cadenza_core::agent::{self, AgentHandle, Answer, Ask, Askable, Asked, Build, Can, Command, Ending, Event, Update};
use cadenza_core::config::AgentProfile;
use cadenza_core::form::{self, Form};
use cadenza_core::profile;
use cadenza_core::settings::Setting;
use cadenza_core::tool::{CallId, ToolChange, ToolStatus};
use futures::channel::{mpsc, oneshot};
use futures::{FutureExt as _, StreamExt as _};

use setup::Setups;

/// The name by which an agent knows this client.
const CLIENT: &str = "cadenza-acp";

fn is_uuid(text: &str) -> bool {
    let lengths = text.split('-').map(str::len);
    lengths.eq([8, 4, 4, 4, 12]) && text.chars().all(|letter| letter == '-' || letter.is_ascii_hexdigit())
}

/// The way to an agent. When it is dropped the agent is asked to go.
pub struct Handle(mpsc::UnboundedSender<Command>);

impl AgentHandle for Handle {
    fn send(&self, command: Command) {
        self.0.unbounded_send(command).ok();
    }
}

/// How an open request is known when the agent ends it in a way of its own: by its session and tool call.
type PendingKey = (agent::SessionId, String);

/// What the parts of a connection share.
struct Shared {
    tell: Box<dyn Fn(Event) + Send + Sync>,
    setups: Setups,
    /// How many times the agent has asked the person something.
    asked: AtomicU64,
    /// The subagents known only by the marks on what they say, or on what they call.
    marked: Mutex<HashSet<agent::SessionId>>,
    /// Devin marks a child's call, then asks about its id in the main session.
    devin_calls: Mutex<HashMap<(agent::SessionId, CallId), agent::SessionId>>,
    /// The open requests that the agent may end in a way of its own, by their numbers: the call that each is
    /// about, and how to say that the agent no longer waits.
    pending: Mutex<HashMap<u64, (PendingKey, oneshot::Sender<()>)>>,
    /// Whether this agent sends OpenCode's child-session updates, so its marked tool calls and
    /// permissions belong to the child session too.
    child_updates: AtomicBool,
    /// Whether it is Antigravity that speaks, which says things in the ids of its tool calls.
    is_antigravity: AtomicBool,
    is_codex: AtomicBool,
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
        devin_calls: Mutex::default(),
        pending: Mutex::default(),
        child_updates: AtomicBool::new(false),
        is_antigravity: AtomicBool::new(false),
        is_codex: AtomicBool::new(false),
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
    let [on_update, on_child, on_xai, on_retry, on_permission, on_question, on_elicit, on_ask, main] =
        std::array::from_fn(|_| Arc::clone(shared));
    Client
        .v1()
        .name(CLIENT)
        .on_receive_notification(
            async move |notification: SessionNotification, _| {
                let SessionNotification { session_id, update, .. } = notification;
                if on_update.is_codex.load(Ordering::Relaxed)
                    && let Some(failed) = convert::codex_server_failed(&update)
                {
                    on_update.tell(Event::Update(convert::session(&session_id), failed));
                    return Ok(());
                }
                let settings = on_update.setups.follow(&session_id, &update);
                let devin = match &update {
                    SessionUpdate::ToolCall(call) => convert::devin_child(call.meta.as_ref()),
                    _ => None,
                };
                let subagent = convert::marked(&update, on_update.child_updates.load(Ordering::Relaxed));
                if let Some(mut update) = settings.or_else(|| convert::update(update)) {
                    let session = convert::session(&session_id);
                    let marked = on_update.follow_devin(&session, &update, devin);
                    let subagent = subagent.or_else(|| Some((None, marked?, None)));
                    if let Update::Subagent { session: child, .. } = &update {
                        on_update.remember(child);
                    }
                    let call = on_update.is_antigravity().then(|| antigravity::update(&session, &mut update)).flatten();
                    let (subagent, over) = match call {
                        Some((subagent, over)) => (Some((None, subagent, None)), over),
                        None => (subagent, None),
                    };
                    let speaks = subagent.map(|(parent, subagent, title)| {
                        strip_subagent(&mut update, &subagent);
                        on_update.introduce(parent.as_ref().unwrap_or(&session), subagent, title)
                    });
                    let session = speaks.unwrap_or(session);
                    on_update.tell(Event::Update(session.clone(), update));
                    // Antigravity does not withdraw what a subagent asked when the work is cancelled: it only
                    // says that the call failed.
                    if let Some(call) = over {
                        on_update.resolve(&(session, call.to_string()));
                    }
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: child::Notification, _| {
                match notification.into_event() {
                    Some(child::ChildEvent::Status { parent, session, title, doing }) => {
                        on_child.announce(parent, session, title, doing);
                    }
                    Some(child::ChildEvent::Update { parent, session, title, update }) => {
                        if let Some(mut update) = convert::update(*update) {
                            strip_subagent(&mut update, &session);
                            on_child.introduce(&parent, session.clone(), title);
                            on_child.tell(Event::Update(session, update));
                        }
                    }
                    None => {}
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: xai::Notification, _| {
                match notification {
                    xai::Notification::Subagent { parent, session, title, doing } => {
                        on_xai.announce(parent, session, title, doing);
                    }
                    xai::Notification::Resolved { session, tool_call_id } => on_xai.resolve(&(session, tool_call_id)),
                    xai::Notification::Ignored => {}
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |retrying: retrying::Retrying, _| {
                let session = convert::session(&retrying.session_id);
                on_retry.tell(Event::Update(session, retrying.notice()));
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, cx: ConnectionTo<Agent>| {
                let root = convert::session(&request.session_id);
                let child = convert::caller(
                    request.tool_call.meta.as_ref(),
                    on_permission.child_updates.load(Ordering::Relaxed),
                )
                .or_else(|| Some((None, convert::devin_child(request.meta.as_ref())?, None)));
                let (call, mut change) = convert::change(request.tool_call);
                let options = request.options.into_iter().map(convert::permission).collect();
                let marked = on_permission.devin_change(&root, &call, &change);
                let child = child.or_else(|| Some((None, marked?, None)));
                let child = child.or_else(|| {
                    let asks = on_permission.is_antigravity().then(|| antigravity::request(&root, &call, &mut change));
                    Some((None, asks.flatten()?, None))
                });
                let session = match child {
                    Some((parent, child, title)) => {
                        on_permission.introduce(parent.as_ref().unwrap_or(&root), child, title)
                    }
                    None => root,
                };
                change.subagent.take_if(|subagent| *subagent == session);
                let about = Some((session.clone(), call.to_string()));
                let (id, answered, resolved) = on_permission.ask(about, |answer| Asked::Permission {
                    session,
                    call,
                    change: Box::new(change),
                    options,
                    answer,
                });
                let (cancellation, shared) = (responder.cancellation(), Arc::clone(&on_permission));
                cx.spawn(async move {
                    let answer = answer_to(id, answered, resolved, &cancellation, &shared).await;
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
                if convert::is_cloud_setup(request.meta.as_ref()) {
                    return responder.respond_with_error(Error::invalid_params().data("this form is not offered"));
                }
                let form = match request.mode {
                    ElicitationMode::Form(form) if askable.forms => form,
                    _ => return responder.respond_with_error(Error::invalid_params().data("this mode is not offered")),
                };
                let session = match form.scope {
                    ElicitationScope::Session(scope) => {
                        let root = convert::session(&scope.session_id);
                        let child = convert::devin_child(request.meta.as_ref());
                        Some(child.map(|id| on_question.introduce(&root, id, None)).unwrap_or(root))
                    }
                    _ => None,
                };
                let (message, form) = (request.message, convert::form(&form.requested_schema));
                ask_form(&on_question, &cx, responder, session, None, message, form, |answer| {
                    CreateElicitationResponse::new(match answer {
                        Some(Some(content)) => ElicitationAction::Accept(
                            ElicitationAcceptAction::new().content(convert::content_of(content)),
                        ),
                        Some(None) => ElicitationAction::Decline,
                        None => ElicitationAction::Cancel,
                    })
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: xai::ElicitRequest, responder, cx: ConnectionTo<Agent>| {
                if !askable.forms {
                    return responder.respond_with_error(Error::invalid_params().data("forms are not offered"));
                }
                if !request.is_form() {
                    return responder.respond_with_error(Error::invalid_params().data("this mode is not offered"));
                }
                let Some(schema) = request.requested_schema else {
                    return responder.respond_with_error(Error::invalid_params().data("missing requestedSchema"));
                };
                let session = Some(convert::session(&request.session_id));
                let form = convert::form(&schema);
                ask_form(
                    &on_elicit,
                    &cx,
                    responder,
                    session,
                    request.tool_call_id,
                    request.message,
                    form,
                    xai::ElicitResponse::new,
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: question::Request, responder, cx: ConnectionTo<Agent>| {
                if !askable.forms {
                    return responder.respond_with_error(Error::invalid_params().data("forms are not offered"));
                }
                let session = Some(convert::session(&request.session_id));
                let tool_call_id = request.tool_call_id.clone();
                let (message, form, questions) = request.into_form();
                ask_form(&on_ask, &cx, responder, session, tool_call_id, message, Some(form), move |answer| {
                    question::Response::new(questions, answer)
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

    fn is_antigravity(&self) -> bool {
        self.is_antigravity.load(Ordering::Relaxed)
    }

    /// Notes that `subagent` was already announced, so `introduce` will not announce it again.
    fn remember(&self, subagent: &agent::SessionId) {
        self.marked.lock().unwrap_or_else(PoisonError::into_inner).insert(subagent.clone());
    }

    /// Tells what the agent says in a way of its own of a `subagent` of `session`.
    fn announce(
        &self,
        session: agent::SessionId,
        subagent: agent::SessionId,
        title: Option<String>,
        doing: agent::Doing,
    ) {
        self.remember(&subagent);
        self.tell(Event::Update(session, Update::Subagent { session: subagent, title, doing: Some(doing) }));
    }

    fn clear_marked(&self) {
        self.marked.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.devin_calls.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Permissions and updates can omit the mark. The last update belongs to the child too.
    fn devin_change(&self, root: &agent::SessionId, id: &CallId, change: &ToolChange) -> Option<agent::SessionId> {
        let key = (root.clone(), id.clone());
        let mut calls = self.devin_calls.lock().unwrap_or_else(PoisonError::into_inner);
        if change.ends_call() { calls.remove(&key) } else { calls.get(&key).cloned() }
    }

    fn follow_devin(
        &self,
        root: &agent::SessionId,
        update: &Update,
        child: Option<agent::SessionId>,
    ) -> Option<agent::SessionId> {
        let calls = || self.devin_calls.lock().unwrap_or_else(PoisonError::into_inner);
        match update {
            Update::Tool(call) => {
                let key = (root.clone(), call.id.clone());
                if let Some(child) = child.filter(|_| call.status == ToolStatus::UnderWay) {
                    calls().insert(key, child);
                } else {
                    calls().remove(&key);
                }
            }
            Update::ToolChanged(id, change) => return self.devin_change(root, id, change),
            Update::Subagent { session, doing: Some(agent::Doing::Ended(_)), .. } => {
                calls().retain(|_, child| child != session);
            }
            _ => {}
        }
        None
    }

    /// Tells of a `subagent` of `session` before it is first heard, as the agent does not. Gives it.
    fn introduce(
        &self,
        session: &agent::SessionId,
        subagent: agent::SessionId,
        title: Option<String>,
    ) -> agent::SessionId {
        // Grok marks what the session itself says in the same way.
        if subagent != *session && self.marked.lock().unwrap_or_else(PoisonError::into_inner).insert(subagent.clone()) {
            let update = Update::Subagent { session: subagent.clone(), title, doing: None };
            self.tell(Event::Update(session.clone(), update));
        }
        subagent
    }

    /// Asks the person `what`, given the way back. Gives its number, where the answer comes in, and where it is
    /// said that the agent ended it in a way of its own, by the `call` that it is about.
    fn ask<T: Send + 'static>(
        &self,
        call: Option<PendingKey>,
        what: impl FnOnce(Answer<T>) -> Asked,
    ) -> (u64, oneshot::Receiver<T>, oneshot::Receiver<()>) {
        let id = self.asked.fetch_add(1, Ordering::Relaxed);
        let (sender, answered) = oneshot::channel();
        let (resolve, resolved) = oneshot::channel();
        if let Some(call) = call {
            self.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(id, (call, resolve));
        }
        // An agent that no longer waits for it has withdrawn, and says so.
        let answer = Answer::new(move |answer| drop(sender.send(answer)));
        self.tell(Event::Ask(Ask { id, what: what(answer) }));
        (id, answered, resolved)
    }

    fn forget(&self, id: u64) {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }

    /// The agent no longer waits for what it asked about `call`.
    fn resolve(&self, call: &PendingKey) {
        let ended: Vec<_> = {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            pending.extract_if(|_, (about, _)| about == call).collect()
        };
        for (id, (_, resolve)) in ended {
            // First to the one that waits for the answer: once the engine knows, there is none.
            resolve.send(()).ok();
            self.tell(Event::Withdrawn(id));
        }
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
                // A replayed call can have the same id as one in the next turn.
                self.devin_calls.lock().unwrap_or_else(PoisonError::into_inner).clear();
                let settings = self.setups.opened(&session, options.unwrap_or_default(), modes);
                self.tell(Event::Opened(convert::session(&session), settings));
            }
            Err(error) if error.code == ErrorCode::AUTH_REQUIRED => self.tell(Event::SignInNeeded(describe(&error))),
            Err(error) if is_gone(&error) => {}
            Err(error) => self.tell(Event::NotOpened(describe(&error))),
        }
    }
}

/// Asks a form question and sends back `reply` for whatever the person or host answers.
#[expect(clippy::too_many_arguments, reason = "keeps one path for ACP elicitation, MCP elicit and agent questions")]
fn ask_form<R: JsonRpcResponse + Send + 'static>(
    shared: &Arc<Shared>,
    cx: &ConnectionTo<Agent>,
    responder: Responder<R>,
    session: Option<agent::SessionId>,
    tool_call_id: Option<String>,
    message: String,
    form: Option<Form>,
    reply: impl FnOnce(Option<Option<form::Content>>) -> R + Send + 'static,
) -> Result<()> {
    let call = session.clone().zip(tool_call_id);
    let (id, answered, resolved) = shared.ask(call, |answer| Asked::Question { session, message, form, answer });
    let (cancellation, shared) = (responder.cancellation(), Arc::clone(shared));
    cx.spawn(async move {
        let answer = answer_to(id, answered, resolved, &cancellation, &shared).await;
        responder.respond_with_result(answer.map(reply))
    })
}

/// The person's answer; none when they gave none, and an error when the agent withdrew.
async fn answer_to<T>(
    id: u64,
    answered: oneshot::Receiver<T>,
    resolved: oneshot::Receiver<()>,
    cancellation: &RequestCancellation,
    shared: &Shared,
) -> Result<Option<T>> {
    let resolved = async {
        // Of one that the agent cannot end so, nothing is ever said.
        if resolved.await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    futures::select_biased! {
        () = resolved.fuse() => Err(Error::request_cancelled()),
        () = cancellation.cancelled().fuse() => {
            shared.forget(id);
            shared.tell(Event::Withdrawn(id));
            Err(Error::request_cancelled())
        }
        answer = answered.fuse() => {
            shared.forget(id);
            Ok(answer.ok())
        }
    }
}

fn run(command: Command, cx: &ConnectionTo<Agent>, cwd: &Path, shared: &Arc<Shared>) -> Result<()> {
    let shared = Arc::clone(shared);
    match command {
        // It ends the connection, and has no part in one.
        Command::StartAgain(_) => Ok(()),
        // In order with the updates: all that a session had in it is told before it is open.
        Command::Open(None, terms) => {
            shared.clear_marked();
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
            shared.clear_marked();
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

/// Removes the redundant `subagent` mark once a tool update is already attributed to that session.
fn strip_subagent(update: &mut Update, session: &agent::SessionId) {
    match update {
        Update::Tool(call) => {
            call.subagent.take_if(|subagent| subagent == session);
        }
        Update::ToolChanged(_, change) => {
            change.subagent.take_if(|subagent| subagent == session);
        }
        _ => {}
    }
}

async fn greet(cx: ConnectionTo<Agent>, askable: Askable, shared: Arc<Shared>) -> Result<()> {
    let meta =
        Meta::from_iter([child::CAPABILITY, "cognition.ai/subagentSupport"].map(|key| (key.to_owned(), true.into())));
    let capabilities = ClientCapabilities::new()
        .elicitation(askable.forms.then(|| ElicitationCapabilities::new().form(ElicitationFormCapabilities::new())))
        .subagents(SubagentCapabilities::new())
        .auth(AuthCapabilities::new().terminal(askable.sign_in_commands))
        .session(ClientSessionCapabilities::new().notices(NoticeCapabilities::new()))
        .meta(meta);
    let request = InitializeRequest::new(ProtocolVersion::V1)
        .client_capabilities(capabilities)
        .client_info(Implementation::new(CLIENT, env!("CARGO_PKG_VERSION")));
    let agent = cx.send_request(request).block_task().await?;
    if agent.protocol_version != ProtocolVersion::V1 {
        return Err(Error::internal_error().data("the agent does not speak ACP version 1"));
    }
    let child_updates = agent
        .agent_capabilities
        .meta
        .as_ref()
        .and_then(|meta| meta.get(child::CAPABILITY))
        .is_some_and(|value| *value == true);
    shared.child_updates.store(child_updates, Ordering::Relaxed);
    let version = |meta: Meta| Some(meta.get("agentVersion")?.as_str()?.to_owned());
    let build = match agent.agent_info {
        Some(agent) => Build { name: agent.name, version: agent.version },
        // Grok says only its version, and in a place of its own.
        None => Build { name: String::new(), version: agent.meta.and_then(version).unwrap_or_default() },
    };
    shared.is_codex.store(build.name == "@agentclientprotocol/codex-acp", Ordering::Relaxed);
    shared.is_antigravity.store(build.name == antigravity::NAME, Ordering::Relaxed);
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

    fn shared() -> (Shared, std::sync::mpsc::Receiver<Event>) {
        let (sender, told) = std::sync::mpsc::channel();
        let shared = Shared {
            tell: Box::new(move |event| sender.send(event).unwrap()),
            setups: Setups::default(),
            asked: AtomicU64::new(0),
            marked: Mutex::default(),
            devin_calls: Mutex::default(),
            pending: Mutex::default(),
            child_updates: AtomicBool::new(false),
            is_antigravity: AtomicBool::new(false),
            is_codex: AtomicBool::new(false),
        };
        (shared, told)
    }

    #[test]
    fn all_that_was_asked_about_a_call_ends_with_it_and_nothing_else() {
        let (shared, told) = shared();
        let ask = |call: Option<&str>| {
            let call = call.map(|call| ("s".into(), call.to_owned()));
            let what = |answer| Asked::Question { session: None, message: String::new(), form: None, answer };
            shared.ask::<Option<form::Content>>(call, what)
        };
        let mut asked = [ask(Some("a")), ask(Some("a")), ask(Some("b")), ask(None)];
        assert_eq!(told.try_iter().count(), 4);
        for _ in 0..2 {
            shared.resolve(&("s".into(), "a".to_owned()));
        }
        let mut withdrawn: Vec<_> = told
            .try_iter()
            .map(|event| match event {
                Event::Withdrawn(id) => id,
                _ => panic!("only that they are withdrawn"),
            })
            .collect();
        withdrawn.sort_unstable();
        assert_eq!(withdrawn, [0, 1]);
        let ended = asked.each_mut().map(|(_, _, resolved)| matches!(resolved.try_recv(), Ok(Some(()))));
        assert_eq!(ended, [true, true, false, false]);
    }

    #[test]
    fn a_session_is_no_subagent_of_itself() {
        let (shared, told) = shared();
        assert_eq!(shared.introduce(&"s".into(), "s".into(), None), "s".into());
        assert_eq!(told.try_iter().count(), 0);
        for _ in 0..2 {
            assert_eq!(shared.introduce(&"s".into(), "a".into(), None), "a".into());
        }
        assert_eq!(told.try_iter().count(), 1);
    }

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
