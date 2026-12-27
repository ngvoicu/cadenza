//! The protocol's types in the core's words. What the core has no word for is left out.

use std::collections::BTreeMap;
use std::path::Path;

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema::{
    self as acp, AvailableCommandInput, ContentBlock, ElicitationContentValue, ElicitationPropertySchema,
    ElicitationSchema, EmbeddedResource, EmbeddedResourceResource, IdleStopReason, ImageContent, MultiSelectItems,
    NoticeSeverity, PlanEntryStatus, ResourceLink, SessionConfigOptionValue, SessionUpdate, StateUpdate, StopReason,
    TextResourceContents, ToolCallContent, ToolCallStatus, ToolKind,
};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use cadenza_core::agent::{
    AgentCommand, Attachment, Cost, Doing, Earlier, Effect, Ending, Level, MessageId, Permission, SessionId, SignIn,
    SignInCommand, Speaker, Step, StepStatus, Update, Usage,
};
use cadenza_core::config::{McpServer, ServerAt};
use cadenza_core::form::{self, Field, Form, Holds, Input};
use cadenza_core::policy::{PromptMode, SystemPrompt};
use cadenza_core::profile;
use cadenza_core::settings::Value;
use cadenza_core::tool::{CallId, Origin, Tool, ToolCall, ToolChange, ToolContent, ToolInput, ToolStatus};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub fn session(id: &acp::SessionId) -> SessionId {
    (&*id.to_string()).into()
}

fn message(id: &acp::MessageId) -> MessageId {
    (&*id.to_string()).into()
}

fn call(id: &acp::ToolCallId) -> CallId {
    (&*id.to_string()).into()
}

pub fn sign_in(method: &acp::AuthMethod) -> SignIn {
    let command = match method {
        acp::AuthMethod::Terminal(it) => {
            Some(SignInCommand { args: it.args.clone(), env: it.env.clone().into_iter().collect() })
        }
        _ => None,
    };
    SignIn { id: (&*method.id().to_string()).into(), name: method.name().to_owned(), command }
}

pub fn permission(option: acp::PermissionOption) -> Permission {
    let id = option.option_id.to_string();
    let effect = match option.kind {
        // Devin calls this a one-time answer, among other ways out of its plan mode. All runs from then
        // on, so it is one for good: the person's alone to give.
        _ if id == "plan_bypass" => Effect::AllowAlways,
        acp::PermissionOptionKind::AllowOnce => Effect::AllowOnce,
        acp::PermissionOptionKind::AllowAlways => Effect::AllowAlways,
        acp::PermissionOptionKind::RejectOnce => Effect::RejectOnce,
        acp::PermissionOptionKind::RejectAlways => Effect::RejectAlways,
        _ => Effect::Unknown,
    };
    Permission { id: (&*id).into(), name: option.name, effect }
}

/// Whether a form is one of Devin's to set up its cloud machines. Those ask for secrets, and a field
/// here shows what is typed in it.
pub fn is_cloud_setup(meta: Option<&acp::Meta>) -> bool {
    meta.is_some_and(|meta| meta.keys().any(|key| key.starts_with("cognition.ai/cloudSetup")))
}

pub fn system_prompt(prompt: SystemPrompt) -> acp::SystemPrompt {
    let mode = match prompt.mode {
        PromptMode::Append => acp::SystemPromptMode::Append,
        PromptMode::Override => acp::SystemPromptMode::Override,
    };
    acp::SystemPrompt::new(vec![prompt.text.into()]).mode(mode)
}

pub fn earlier(info: acp::SessionInfo) -> Earlier {
    let updated = info.updated_at.and_then(|at| OffsetDateTime::parse(&at, &Rfc3339).ok());
    Earlier { id: session(&info.session_id), title: info.title, updated: updated.map(Into::into) }
}

pub fn servers(servers: Vec<McpServer>) -> Vec<acp::McpServer> {
    let server = |McpServer { name, at }| match at {
        ServerAt::Program { program, args, env } => {
            let env = env.into_iter().map(|(name, value)| acp::EnvVariable::new(name, value)).collect();
            acp::McpServer::Stdio(acp::McpServerStdio::new(name, program).args(args).env(env))
        }
        ServerAt::Address { url, headers } => {
            let headers = headers.into_iter().map(|(name, value)| acp::HttpHeader::new(name, value)).collect();
            acp::McpServer::Http(acp::McpServerHttp::new(name, url).headers(headers))
        }
    };
    servers.into_iter().map(server).collect()
}

pub fn value(value: Value) -> SessionConfigOptionValue {
    match value {
        Value::Named(name) => SessionConfigOptionValue::value_id(name),
        Value::Switch(is_on) => SessionConfigOptionValue::boolean(is_on),
    }
}

/// The subagent marked on `meta` by OpenCode: its parent session (when told), its session, and its title.
fn opencode_child(meta: Option<&acp::Meta>) -> Option<(Option<SessionId>, SessionId, Option<String>)> {
    let child = meta?.get("opencode/child-session")?;
    let id = child.get("id")?.as_str()?.into();
    let parent = child.get("parentID").and_then(serde_json::Value::as_str).map(Into::into);
    let title = child.get("title").and_then(serde_json::Value::as_str).filter(|title| !title.trim().is_empty());
    Some((parent, id, title.map(str::to_owned)))
}

/// Devin puts the id of the agent that spoke in the same place for the main session and its children.
pub fn devin_child(meta: Option<&acp::Meta>) -> Option<SessionId> {
    let id = meta?.get("cognition.ai/subagent_context")?.get("parentAgentId")?.as_str()?;
    (!id.is_empty() && id != "root").then(|| id.into())
}

/// The subagent making a call. OpenCode marks calls that belong to a separate session only when it
/// has agreed to send child updates.
pub fn caller(meta: Option<&acp::Meta>, child_updates: bool) -> Option<(Option<SessionId>, SessionId, Option<String>)> {
    if child_updates && let Some(child) = opencode_child(meta) {
        return Some(child);
    }
    Some((None, devin_child(meta)?, None))
}

/// The subagent that says `update`, with its parent (when told) and its title.
pub fn marked(update: &SessionUpdate, child_updates: bool) -> Option<(Option<SessionId>, SessionId, Option<String>)> {
    let meta = match update {
        SessionUpdate::AgentMessageChunk(chunk) | SessionUpdate::AgentThoughtChunk(chunk) => {
            return mark(chunk.meta.as_ref());
        }
        SessionUpdate::ToolCall(call) => return caller(call.meta.as_ref(), child_updates),
        SessionUpdate::ToolCallUpdate(call) => return caller(call.meta.as_ref(), child_updates),
        SessionUpdate::UserMessageChunk(it) => it.meta.as_ref(),
        SessionUpdate::UsageUpdate(it) => it.meta.as_ref(),
        SessionUpdate::Plan(it) => it.meta.as_ref(),
        SessionUpdate::Notice(it) => it.meta.as_ref(),
        SessionUpdate::SessionMessage(it) => it.meta.value(),
        SessionUpdate::SessionMessageChunk(it) => it.meta.as_ref(),
        SessionUpdate::SubagentUpdate(it) => it.meta.value(),
        _ => return None,
    };
    Some((None, devin_child(meta)?, None))
}

fn mark(meta: Option<&acp::Meta>) -> Option<(Option<SessionId>, SessionId, Option<String>)> {
    caller(meta, true).or_else(|| {
        let meta = meta?;
        // Grok says it of what a subagent asks, and then of the session itself too.
        let id = meta.get("parentToolCallId").or(meta.get("x.ai/requestingSessionId"))?.as_str()?;
        let title = meta.get("subagentType").and_then(serde_json::Value::as_str);
        Some((None, id.into(), title.map(str::to_owned)))
    })
}

/// Devin sends these two updates separately from the tool that starts the subagent.
fn devin_subagent(meta: Option<&acp::Meta>) -> Option<Update> {
    let meta = meta?;
    let (child, doing) = if let Some(start) = meta.get("cognition.ai/subagent_started") {
        (start, Doing::Working)
    } else {
        let end = meta.get("cognition.ai/subagent_completed")?;
        let ending = match end["success"].as_bool()? {
            true => Ending::Finished,
            false => Ending::Failed(end["summary"].as_str().unwrap_or_default().to_owned()),
        };
        (end, Doing::Ended(ending))
    };
    let title = child["title"].as_str().map(str::to_owned);
    Some(Update::Subagent { session: child["agentId"].as_str()?.into(), title, doing: Some(doing) })
}

/// Muse keeps the call in progress, repeating the result once it has been read.
fn muse_subagent(child: &serde_json::Value, failed: bool) -> Option<Update> {
    let result = &child["result"];
    let error = result["errorKind"].as_str();
    let doing = match child["controlStatus"].as_str() {
        _ if failed => Doing::Ended(Ending::Failed(error.unwrap_or_default().to_owned())),
        Some("accepted") => Doing::Working,
        Some("resultReady") if result["drained"] != true => {
            Doing::Ended(error.map_or(Ending::Finished, |why| Ending::Failed(why.to_owned())))
        }
        // A closed child has stopped. That alone says nothing about the outcome.
        Some("closed") => Doing::Ended(Ending::Unsaid),
        _ => return None,
    };
    // childSessionId is missing when the work is accepted.
    let session = child["subagentId"].as_str()?.into();
    let title = child["agentPath"].as_str().map(str::to_owned);
    Some(Update::Subagent { session, title, doing: Some(doing) })
}

/// Codex reports a startup failure as a tool call. Only its id and status identify the failure.
pub fn codex_server_failed(update: &SessionUpdate) -> Option<Update> {
    let SessionUpdate::ToolCall(call) = update else { return None };
    if call.status != ToolCallStatus::Failed {
        return None;
    }
    let id = call.tool_call_id.to_string();
    let (server, suffix) = id.strip_prefix("mcp_startup.")?.rsplit_once('.')?;
    if server.is_empty() || !crate::is_uuid(suffix) {
        return None;
    }
    let why = call.content.iter().find_map(|block| match block {
        ToolCallContent::Content(it)
            if let ContentBlock::Text(text) = &it.content
                && !text.text.is_empty() =>
        {
            Some(text.text.clone())
        }
        _ => None,
    });
    Some(Update::ServerFailed { server: server.to_owned(), why: why.unwrap_or_else(|| "failed to start".to_owned()) })
}

/// None when there is nothing in it for the core.
pub fn update(update: SessionUpdate) -> Option<Update> {
    let (meta, failed) = match &update {
        SessionUpdate::ToolCall(call) => (call.meta.as_ref(), call.status == ToolCallStatus::Failed),
        SessionUpdate::ToolCallUpdate(call) => (call.meta.as_ref(), call.fields.status == Some(ToolCallStatus::Failed)),
        _ => (None, false),
    };
    if let Some(child) = devin_subagent(meta) {
        return Some(child);
    }
    if let Some(muse) = meta.and_then(|it| it.get("dev.muse")) {
        if muse["subagent"].is_object() {
            return muse_subagent(&muse["subagent"], failed);
        }
        if muse["unknownItemKind"] == "subagentResult" {
            return None;
        }
    }
    let said = |by: Speaker, chunk: acp::ContentChunk| Update::Said {
        by,
        message: chunk.message_id.as_ref().map(message),
        text: match &chunk.content {
            // What went along with what the person said comes after it, and is not a part of it.
            ContentBlock::ResourceLink(link) if by == Speaker::Person => format!(" [{}]", link.name),
            image @ ContentBlock::Image(_) if by == Speaker::Person => format!(" {}", content(image)),
            said => content(said),
        },
    };
    let update = match update {
        SessionUpdate::UserMessageChunk(chunk) => said(Speaker::Person, chunk),
        SessionUpdate::AgentMessageChunk(chunk) => said(Speaker::Agent, chunk),
        SessionUpdate::AgentThoughtChunk(chunk) => said(Speaker::Thought, chunk),
        SessionUpdate::Notice(it) => {
            let level = match it.severity {
                NoticeSeverity::Error => Level::Error,
                NoticeSeverity::Warning => Level::Warning,
                _ => Level::Info,
            };
            let more = it.description.filter(|more| !more.is_empty()).map(|more| format!("\n{more}"));
            Update::Notice(level, it.title + &more.unwrap_or_default())
        }
        SessionUpdate::ToolCall(it) => Update::Tool(ToolCall {
            id: call(&it.tool_call_id),
            tool: tool(it.name, it.meta.as_ref(), it.raw_input.as_ref()),
            subagent: mark(it.meta.as_ref()).map(|(_, subagent, _)| subagent),
            title: it.title,
            status: status(it.status),
            is_read: it.kind == ToolKind::Read,
            content: contents(it.content),
            places: places(it.locations),
            input: it.raw_input.map(input),
        }),
        SessionUpdate::ToolCallUpdate(update) => {
            // Claude says in full whose server it is only as it asks, and then in short again.
            let claude = update.meta.as_ref().and_then(|meta| meta.get("claudeCode"));
            let is_in_short = claude.is_some_and(|claude| claude.get("mcpServer").is_none());
            // Devin repeats the server tool's name without the event type on later updates.
            let short_devin = update.meta.as_ref().is_some_and(|meta| {
                meta.contains_key("cognition.ai/inferenceToolName") && !meta.contains_key("cognition.ai/eventType")
            });
            let (id, mut change) = change(update);
            change.tool.take_if(|tool| {
                (short_devin && tool.name.starts_with("mcp__"))
                    || (is_in_short && matches!(tool.origin, Origin::Server(_)))
            });
            Update::ToolChanged(id, change)
        }
        SessionUpdate::SessionMessage(it) => Update::Message {
            id: message(&it.message_id),
            from: it.sender_session_id.value().map(session),
            to: it.recipient_session_id.value().map(session),
            text: said_of(it.content.map_value(|blocks| blocks.iter().map(content).collect())),
        },
        SessionUpdate::SessionMessageChunk(chunk) => {
            Update::MessageMore(message(&chunk.message_id), content(&chunk.content))
        }
        SessionUpdate::Plan(plan) => Update::Plan(plan.entries.into_iter().map(step).collect()),
        SessionUpdate::SubagentUpdate(it) => Update::Subagent {
            session: session(&it.session_id),
            title: said_of(it.title),
            doing: match &it.state {
                MaybeUndefined::Undefined => None,
                MaybeUndefined::Null => Some(Doing::Unknown),
                MaybeUndefined::Value(state) => Some(doing(state)),
            },
        },
        SessionUpdate::AvailableCommandsUpdate(update) => {
            Update::Commands(update.available_commands.into_iter().map(command).collect())
        }
        SessionUpdate::UsageUpdate(usage) => Update::Usage(Usage {
            used: usage.used,
            size: usage.size,
            cost: usage.cost.map(|cost| Cost { amount: cost.amount, currency: cost.currency }),
        }),
        _ => return None,
    };
    let is_empty = matches!(&update, Update::Said { text, .. } if text.is_empty());
    (!is_empty).then_some(update)
}

/// A text that may be left as it was, which is none, or taken back, which leaves it empty.
fn said_of(text: MaybeUndefined<String>) -> Option<String> {
    match text {
        MaybeUndefined::Undefined => None,
        MaybeUndefined::Null => Some(String::new()),
        MaybeUndefined::Value(text) => Some(text),
    }
}

/// A file as a link, which every agent has to take, and a text or an image as what is in it.
pub fn attachment(attachment: Attachment) -> ContentBlock {
    match attachment {
        Attachment::File(path) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            ContentBlock::ResourceLink(ResourceLink::new(name, uri(&path)))
        }
        Attachment::Text { path, text } => {
            let text = TextResourceContents::new(text, uri(&path));
            ContentBlock::Resource(EmbeddedResource::new(EmbeddedResourceResource::TextResourceContents(text)))
        }
        Attachment::Image { media_type, data, .. } => {
            ContentBlock::Image(ImageContent::new(BASE64_STANDARD.encode(data), media_type))
        }
    }
}

fn uri(path: &Path) -> String {
    /// What stands for itself in the path of an address.
    const KEPT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'.').remove(b'_').remove(b'~');
    format!("file://{}", percent_encode(path.as_os_str().as_encoded_bytes(), KEPT))
}

/// What a piece of content says. What is no text is named.
fn content(content: &ContentBlock) -> String {
    match content {
        ContentBlock::Text(content) => content.text.clone(),
        ContentBlock::Image(_) => "[image]".to_owned(),
        ContentBlock::Audio(_) => "[audio]".to_owned(),
        ContentBlock::ResourceLink(link) => format!("[{}]", link.uri),
        ContentBlock::Resource(EmbeddedResource {
            resource: EmbeddedResourceResource::TextResourceContents(resource),
            ..
        }) => resource.text.clone(),
        _ => "[resource]".to_owned(),
    }
}

/// Which tool it is, by the `name` the protocol has a place for, or by what the agent has in a place of its
/// own. The protocol has no word for whose it is, so that this is known only of the agents that say it.
fn tool(name: Option<String>, meta: Option<&acp::Meta>, input: Option<&serde_json::Value>) -> Option<Tool> {
    let place = |key: &str| meta?.get(key);
    let given = |key: &str| input?.get(key)?.as_str();
    let of_server =
        |(server, name): (&str, &str)| Tool { name: name.to_owned(), origin: Origin::Server(server.to_owned()) };
    let own = |name: &str| Tool { name: name.to_owned(), origin: Origin::Own };

    if let Some(devin) = place("cognition.ai/inferenceToolName").and_then(|it| it.as_str()) {
        // Devin itself splits at the first separator, even when a server was named with two underscores.
        let parts = devin.strip_prefix("mcp__").and_then(|names| names.split_once("__"));
        let server = parts.filter(|_| place("cognition.ai/eventType").is_some_and(|kind| kind == "mcp_tool_call"));
        return Some(server.map_or_else(|| own(devin), of_server));
    }
    if place("dev.muse").is_some_and(|meta| meta.is_object()) {
        let name = name?;
        let Some(names) = name.strip_prefix("mcp__") else { return Some(own(&name)) };
        if let Some((server, tool)) = names.split_once("__")
            && profile::muse_name(server)
            && profile::muse_name(tool)
        {
            return Some(of_server((server, tool)));
        }
        return Some(Tool { name, origin: Origin::Unsaid });
    }

    // Antigravity, Codex and Grok call them by one tool of their own, which is given both names.
    if name.as_deref() == Some("call_mcp_tool") {
        return given("ServerName").zip(given("ToolName")).map(of_server);
    }
    if place("is_mcp_tool_call").is_some_and(|is_so| is_so == true) {
        return given("server").zip(given("tool")).map(of_server);
    }
    if let Some(grok) = place("x.ai/tool").and_then(|tool| tool.get("name")?.as_str()) {
        return match grok {
            "use_tool" => given("tool_name").and_then(|name| name.split_once("__")).map(of_server),
            _ => Some(own(grok)),
        };
    }
    if let Some(vibe) = place("tool_name").and_then(|name| name.as_str()) {
        let parts = vibe.strip_prefix("mcp_").and_then(|name| name.split_once('.'));
        return Some(parts.map_or_else(|| own(vibe), of_server));
    }
    if let Some(claude) = place("claudeCode").filter(|claude| claude.get("mcpServer").is_some()) {
        return claudes(claude);
    }
    // Claude and Qwen.
    let marked = place("claudeCode").and_then(|claude| claude.get("toolName")).or_else(|| place("toolName"));
    if let Some(marked) = marked.and_then(|name| name.as_str()) {
        let parts = marked.strip_prefix("mcp__").and_then(|name| name.split_once("__"));
        return Some(parts.map_or_else(|| own(marked), of_server));
    }
    name.map(|name| Tool { name, origin: Origin::Unsaid })
}

/// The tool of a server that Claude asks for. It writes the servers "my docs" and "my.docs" as it does "my_docs" in
/// the name, and says only here which it is, and whether it is one that the session was given.
fn claudes(claude: &serde_json::Value) -> Option<Tool> {
    let server = claude.get("mcpServer")?;
    let (called, name) = (server.get("name")?.as_str()?, claude.get("toolName")?.as_str()?);
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-';
    let prefix = format!("mcp__{}__", called.replace(|letter| !is_plain(letter), "_"));
    let is_given = server.get("source").is_some_and(|source| source == "dynamic");
    let origin = if is_given { Origin::Server } else { Origin::OtherServer };
    Some(Tool { name: name.strip_prefix(&prefix).unwrap_or(name).to_owned(), origin: origin(called.to_owned()) })
}

pub fn change(update: acp::ToolCallUpdate) -> (CallId, ToolChange) {
    let fields = update.fields;
    // Qwen asks with only what the tool is given for a title. The name tells which tool that is: the
    // title it had before may be of the tool that calls it.
    let is_input = |title: &String| {
        fields
            .raw_input
            .as_ref()
            .is_some_and(|raw| serde_json::from_str(title).is_ok_and(|told: serde_json::Value| told == *raw))
    };
    let meta = update.meta.as_ref();
    let name = || Some(meta?.get("toolName")?.as_str()?.to_owned());
    let title = fields.title.and_then(|title| if is_input(&title) { name() } else { Some(title) });
    let change = ToolChange {
        tool: tool(fields.name, meta, fields.raw_input.as_ref()),
        subagent: mark(meta).map(|(_, subagent, _)| subagent),
        title,
        status: fields.status.map(status),
        is_read: fields.kind.map(|kind| kind == ToolKind::Read),
        content: fields.content.map(contents),
        places: fields.locations.map(places),
        input: fields.raw_input.map(input),
    };
    (call(&update.tool_call_id), change)
}

fn status(status: ToolCallStatus) -> ToolStatus {
    match status {
        ToolCallStatus::Completed => ToolStatus::Completed,
        ToolCallStatus::Failed => ToolStatus::Failed,
        _ => ToolStatus::UnderWay,
    }
}

fn contents(contents: Vec<ToolCallContent>) -> Vec<ToolContent> {
    let contents = contents.into_iter().filter_map(|it| match it {
        ToolCallContent::Content(it) => Some(ToolContent::Text(content(&it.content))),
        ToolCallContent::Diff(diff) => {
            Some(ToolContent::Diff { path: diff.path, old: diff.old_text.unwrap_or_default(), new: diff.new_text })
        }
        _ => None,
    });
    contents.collect()
}

fn places(locations: Vec<acp::ToolCallLocation>) -> Vec<std::path::PathBuf> {
    locations.into_iter().map(|place| place.path).collect()
}

/// The protocol has no place for the command that is run, and this is where agents put it.
fn input(raw: serde_json::Value) -> ToolInput {
    ToolInput { command: raw.get("command").and_then(|command| command.as_str()).map(str::to_owned), all: raw }
}

fn step(entry: acp::PlanEntry) -> Step {
    let status = match entry.status {
        PlanEntryStatus::InProgress => StepStatus::UnderWay,
        PlanEntryStatus::Completed => StepStatus::Completed,
        _ => StepStatus::Pending,
    };
    Step { text: entry.content, status }
}

fn command(command: acp::AvailableCommand) -> AgentCommand {
    let takes = command.input.map(|input| match input {
        AvailableCommandInput::Unstructured(input) => input.hint,
        _ => String::new(),
    });
    AgentCommand { name: command.name, about: command.description, takes }
}

pub fn ending(reason: StopReason) -> Ending {
    match reason {
        StopReason::EndTurn => Ending::Finished,
        StopReason::Cancelled => Ending::Cancelled,
        StopReason::MaxTokens => Ending::TokenLimit,
        StopReason::MaxTurnRequests => Ending::RequestLimit,
        StopReason::Refusal => Ending::Refused,
        _ => Ending::Unsaid,
    }
}

fn doing(state: &StateUpdate) -> Doing {
    match state {
        StateUpdate::Running(_) => Doing::Working,
        StateUpdate::RequiresAction(_) => Doing::Waiting,
        StateUpdate::Idle(idle) => Doing::Ended(match &idle.stop_reason {
            Some(IdleStopReason::EndTurn) => Ending::Finished,
            Some(IdleStopReason::Cancelled) => Ending::Cancelled,
            Some(IdleStopReason::MaxTokens) => Ending::TokenLimit,
            Some(IdleStopReason::MaxTurnRequests) => Ending::RequestLimit,
            Some(IdleStopReason::Refusal) => Ending::Refused,
            Some(IdleStopReason::Error(stop)) => {
                Ending::Failed(stop.error.as_ref().map(|error| error.message.clone()).unwrap_or_default())
            }
            _ => Ending::Unsaid,
        }),
        _ => Doing::Unknown,
    }
}

/// None when it holds a field there is no input for: it is not to be shown as another.
pub fn form(schema: &ElicitationSchema) -> Option<Form> {
    let required = schema.required.as_deref().unwrap_or_default();
    let fields = schema.properties.iter().map(|(name, property)| {
        let (title, description, input) = field(property)?;
        let field = Field::new(name, title.as_deref().unwrap_or(name), required.contains(name), input);
        Some(field.detailed(description.as_deref().unwrap_or_default()))
    });
    Some(Form::new(fields.collect::<Option<_>>()?))
}

/// The input a property is filled in with, its title and its description.
fn field(property: &ElicitationPropertySchema) -> Option<(&Option<String>, &Option<String>, Input)> {
    let choice = |label: &str, value: &str| form::Choice::new(label, form::Value::Text(value.to_owned()));
    let titled = |options: &[acp::EnumOption]| -> Vec<form::Choice> {
        options
            .iter()
            .map(|option| {
                let detail = option
                    .description
                    .as_deref()
                    .or_else(|| option.meta.as_ref()?.get("cognition.ai/description")?.as_str());
                choice(&option.title, &option.value).detailed(detail.unwrap_or_default())
            })
            .collect()
    };
    let plain = |values: &[String]| -> Vec<form::Choice> { values.iter().map(|value| choice(value, value)).collect() };
    Some(match property {
        ElicitationPropertySchema::String(schema) => {
            let mut choices = titled(schema.one_of.as_deref().unwrap_or_default());
            choices.extend(plain(schema.enum_values.as_deref().unwrap_or_default()));
            let input = if choices.is_empty() {
                let size = |size: Option<u32>, none: usize| size.map_or(none, |size| size as usize);
                let (least, most) = (size(schema.min_length, 0), size(schema.max_length, usize::MAX));
                Input::text(schema.default.clone(), Holds::Text { least, most })
            } else {
                Input::one(choices, schema.default.clone().map(form::Value::Text).as_ref())
            };
            (&schema.title, &schema.description, input)
        }
        ElicitationPropertySchema::Integer(schema) => {
            let (least, most) = (schema.minimum.unwrap_or(i64::MIN), schema.maximum.unwrap_or(i64::MAX));
            let default = schema.default.map(|value| value.to_string());
            (&schema.title, &schema.description, Input::text(default, Holds::Integer { least, most }))
        }
        ElicitationPropertySchema::Number(schema) => {
            let least = schema.minimum.unwrap_or(f64::NEG_INFINITY);
            let most = schema.maximum.unwrap_or(f64::INFINITY);
            let default = schema.default.map(|value| value.to_string());
            (&schema.title, &schema.description, Input::text(default, Holds::Number { least, most }))
        }
        ElicitationPropertySchema::Boolean(schema) => {
            (&schema.title, &schema.description, Input::yes_or_no(schema.default))
        }
        ElicitationPropertySchema::Array(schema) => {
            let choices = match &schema.items {
                MultiSelectItems::String(items) => plain(&items.values),
                MultiSelectItems::Titled(items) => titled(&items.options),
                _ => return None,
            };
            let bound = |bound: Option<u64>, none| bound.map_or(none, |bound| usize::try_from(bound).unwrap_or(none));
            let (least, most) = (bound(schema.min_items, 0), bound(schema.max_items, usize::MAX));
            let default = schema.default.as_deref().unwrap_or_default();
            (&schema.title, &schema.description, Input::many(choices, default, least, most))
        }
        _ => return None,
    })
}

pub fn content_of(content: form::Content) -> BTreeMap<String, ElicitationContentValue> {
    let value = |value| match value {
        form::Value::Text(text) => ElicitationContentValue::String(text),
        form::Value::Integer(number) => number.into(),
        form::Value::Number(number) => number.into(),
        form::Value::Boolean(is_so) => ElicitationContentValue::Boolean(is_so),
        form::Value::Many(chosen) => ElicitationContentValue::StringArray(chosen),
    };
    content.into_iter().map(|(name, it)| (name, value(it))).collect()
}

#[cfg(test)]
mod tests {
    use cadenza_core::form::Outcome;
    use cadenza_core::key::Key::{self, Confirm, Down, Erase, Left, Right, Typed};
    use serde_json::{Value as Json, json};

    use super::*;

    /// An update as an agent sends it.
    fn sent(update: Json) -> Option<Update> {
        super::update(serde_json::from_value(update).expect("an update"))
    }

    fn text(text: &str) -> Json {
        json!({"type": "text", "text": text})
    }

    #[test]
    fn a_muse_child_can_end_without_a_successful_result() {
        let row = |control, status, result| {
            sent(json!({
                "sessionUpdate":"tool_call_update", "toolCallId":"helper", "status":status,
                "_meta":{"dev.muse":{"subagent":{"subagentId":"subagent-1", "controlStatus":control, "result":result}}}
            }))
        };
        let ended = |ending| {
            Some(Update::Subagent { session: "subagent-1".into(), title: None, doing: Some(Doing::Ended(ending)) })
        };
        let failure = json!({"errorKind":"timeout"});
        assert_eq!(row("resultReady", "in_progress", failure), ended(Ending::Failed("timeout".to_owned())));
        assert_eq!(row("closed", "in_progress", Json::Null), ended(Ending::Unsaid));
        assert_eq!(row("running", "failed", Json::Null), ended(Ending::Failed(String::new())));
        assert_eq!(row("closing", "in_progress", Json::Null), None);
    }

    #[test]
    fn only_a_failed_startup_call_identifies_a_codex_server() {
        let uuid = "6bb5d4f4-1f19-474d-bf2f-6d894f39de19";
        let read = |id: &str, status: &str| {
            let call = json!({"sessionUpdate": "tool_call", "toolCallId": id, "status": status, "title": "mcp__wrong__startup"});
            codex_server_failed(&serde_json::from_value(call).unwrap())
        };
        let id = format!("mcp_startup.my.docs.{uuid}");
        let failure = Update::ServerFailed { server: "my.docs".to_owned(), why: "failed to start".to_owned() };
        assert_eq!(read(&id, "failed"), Some(failure));
        assert_eq!(read(&id, "completed"), None);
        for id in ["mcp_startup.docs.x", &format!("mcp_startup..{uuid}"), "mcp__docs__startup", uuid] {
            assert_eq!(read(id, "failed"), None, "{id}");
        }
    }

    #[test]
    fn a_file_goes_as_a_link_and_a_text_or_an_image_as_what_is_in_it() {
        let path = std::path::PathBuf::from("/a b/notă #1 100%.txt");
        let uri = "file:///a%20b/not%C4%83%20%231%20100%25.txt";
        let text = Attachment::Text { path: path.clone(), text: "Bună".to_owned() };
        let image = Attachment::Image { name: "[image 1]".to_owned(), media_type: "image/png", data: vec![1, 2, 3, 4] };
        for (attached, expected) in [
            (Attachment::File(path), json!({"type": "resource_link", "name": "notă #1 100%.txt", "uri": uri})),
            (text, json!({"type": "resource", "resource": {"uri": uri, "text": "Bună"}})),
            (image, json!({"type": "image", "mimeType": "image/png", "data": "AQIDBA=="})),
        ] {
            assert_eq!(serde_json::to_value(attachment(attached)).unwrap(), expected);
        }
    }

    #[test]
    fn a_turn_ends_as_its_stop_reason_says() {
        for (reason, expected) in [
            ("end_turn", Ending::Finished),
            ("cancelled", Ending::Cancelled),
            ("max_tokens", Ending::TokenLimit),
            ("max_turn_requests", Ending::RequestLimit),
            ("refusal", Ending::Refused),
        ] {
            assert_eq!(ending(serde_json::from_value(json!(reason)).unwrap()), expected, "{reason}");
        }
    }

    #[test]
    fn what_a_subagent_says_is_told_by_the_mark_on_it() {
        let marked = |kind: &str, meta: Json, child_updates: bool| {
            let update = json!({"sessionUpdate": kind, "content": text("a"), "_meta": meta});
            super::marked(&serde_json::from_value(update).expect("an update"), child_updates)
        };
        let of = |parent: Option<&str>, id: &str, title: &str| {
            Some((parent.map(Into::into), id.into(), Some(title.to_owned())))
        };
        let opencode = json!({"opencode/child-session": {"id": "ses_2", "parentID": "ses_1", "title": "Helper"}});
        assert_eq!(marked("agent_message_chunk", opencode.clone(), false), of(Some("ses_1"), "ses_2", "Helper"));
        let qwen = json!({"parentToolCallId": "call_1", "subagentType": "general-purpose"});
        assert_eq!(marked("agent_thought_chunk", qwen.clone(), false), of(None, "call_1", "general-purpose"));
        assert_eq!(marked("user_message_chunk", qwen.clone(), false), None);
        assert_eq!(marked("agent_message_chunk", json!({"usage": {"inputTokens": 1}}), false), None);

        let tool = |meta: Json, child_updates: bool| {
            let update = json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "a", "_meta": meta});
            super::marked(&serde_json::from_value(update).expect("an update"), child_updates)
        };
        assert_eq!(tool(opencode.clone(), false), None);
        assert_eq!(tool(opencode, true), of(Some("ses_1"), "ses_2", "Helper"));
        assert_eq!(tool(qwen, true), None);
    }

    #[test]
    fn what_is_said_is_told_by_whom_and_what_is_no_text_is_named() {
        let said = |by, message: Option<&str>, text: &str| {
            Some(Update::Said { by, message: message.map(Into::into), text: text.to_owned() })
        };
        let chunk = |kind: &str, content: Json| json!({"sessionUpdate": kind, "messageId": "m", "content": content});
        assert_eq!(sent(chunk("user_message_chunk", text("a"))), said(Speaker::Person, Some("m"), "a"));
        let link = json!({"type": "resource_link", "name": "a b.txt", "uri": "file:///a%20b.txt"});
        assert_eq!(sent(chunk("user_message_chunk", link)), said(Speaker::Person, Some("m"), " [a b.txt]"));
        assert_eq!(sent(chunk("agent_message_chunk", text("a\u{1b}"))), said(Speaker::Agent, Some("m"), "a\u{1b}"));
        let thought = json!({"sessionUpdate": "agent_thought_chunk", "content": text("b")});
        assert_eq!(sent(thought), said(Speaker::Thought, None, "b"));
        for (content, named) in [
            (json!({"type": "image", "data": "", "mimeType": "image/png"}), "[image]"),
            (json!({"type": "resource_link", "name": "a", "uri": "file:///a"}), "[file:///a]"),
            (json!({"type": "resource", "resource": {"uri": "file:///a", "text": "inside"}}), "inside"),
        ] {
            assert_eq!(sent(chunk("agent_message_chunk", content)), said(Speaker::Agent, Some("m"), named));
        }
        assert_eq!(sent(chunk("agent_message_chunk", text(""))), None);
    }

    #[test]
    fn a_tool_call_is_told_whole_and_what_changes_of_it_alone() {
        let call = json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "Edit a", "kind": "edit", "name": "edit",
        "status": "in_progress", "locations": [{"path": "/a"}], "rawInput": {"command": "ls", "x": 1},
        "content": [
            {"type": "content", "content": text("out")},
            {"type": "diff", "path": "/a", "newText": "new"},
            {"type": "terminal", "terminalId": "t"},
        ]});
        let all = json!({"command": "ls", "x": 1});
        let expected = ToolCall {
            id: "1".into(),
            tool: Some(Tool { name: "edit".to_owned(), origin: Origin::Unsaid }),
            subagent: None,
            title: "Edit a".to_owned(),
            status: ToolStatus::UnderWay,
            is_read: false,
            content: vec![
                ToolContent::Text("out".to_owned()),
                ToolContent::Diff { path: "/a".into(), old: String::new(), new: "new".to_owned() },
            ],
            places: vec!["/a".into()],
            input: Some(ToolInput { command: Some("ls".to_owned()), all }),
        };
        assert_eq!(sent(call), Some(Update::Tool(expected.clone())));

        let done =
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "1", "status": "completed", "kind": "read"});
        let Some(Update::ToolChanged(id, change)) = sent(done) else { panic!("no change") };
        let mut changed = expected.clone();
        changed.update(change);
        assert_eq!(id, "1".into());
        assert_eq!(changed, ToolCall { status: ToolStatus::Completed, is_read: true, ..expected });
        for (title, told) in [(r#"{"x": 1}"#, None), (r#"{"x": 2}"#, Some(r#"{"x": 2}"#)), ("Draw", Some("Draw"))] {
            let titled =
                json!({"sessionUpdate": "tool_call_update", "toolCallId": "1", "title": title, "rawInput": {"x": 1}});
            let Some(Update::ToolChanged(_, change)) = sent(titled) else { panic!("no change") };
            assert_eq!(change.title.as_deref(), told, "a title is more than what the tool is given");
        }
        let asked = json!({"sessionUpdate": "tool_call_update", "toolCallId": "1", "title": "{}", "rawInput": {},
            "_meta": {"toolName": "mcp__a__b"}});
        let Some(Update::ToolChanged(_, change)) = sent(asked) else { panic!("no change") };
        assert_eq!(change.title.as_deref(), Some("mcp__a__b"), "or it would be asked for under another's title");
        let failed = json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "a", "status": "failed"});
        assert!(matches!(sent(failed), Some(Update::Tool(ToolCall { status: ToolStatus::Failed, .. }))));
    }

    #[test]
    fn whose_a_tool_is_is_told_only_by_what_the_agent_says_for_programs() {
        let tool = |mut said: Json| {
            said["sessionUpdate"] = json!("tool_call");
            said["toolCallId"] = json!("1");
            said.as_object_mut().unwrap().entry("title").or_insert(json!("a"));
            let Some(Update::Tool(call)) = sent(said) else { panic!("no call") };
            call.tool.map(|tool| (tool.name, tool.origin))
        };
        let of = |origin: Origin, name: &str| Some((name.to_owned(), origin));
        let docs = || Origin::Server("docs".to_owned());
        let fetch = of(docs(), "fetch");

        // As each agent was seen to say it.
        let claude = |name: &str| json!({"name": name, "_meta": {"claudeCode": {"toolName": name}}});
        assert_eq!(tool(claude("mcp__docs__fetch")), fetch);
        assert_eq!(tool(claude("mcp__docs__re__fetch")), of(docs(), "re__fetch"));
        assert_eq!(tool(claude("Bash")), of(Origin::Own, "Bash"));
        let asked = |name: &str, server: &str, source: &str| {
            let server = json!({"name": server, "source": source});
            json!({"name": name, "_meta": {"claudeCode": {"toolName": name, "mcpServer": server}}})
        };
        assert_eq!(tool(asked("mcp__docs__fetch", "docs", "dynamic")), fetch);
        let other = |name: &str| Origin::OtherServer(name.to_owned());
        assert_eq!(tool(asked("mcp__docs__fetch", "docs", "user")), of(other("docs"), "fetch"));
        assert_eq!(tool(asked("mcp__my_docs__fetch", "my docs", "user")), of(other("my docs"), "fetch"));
        assert_eq!(tool(asked("mcp__docs___fetch", "docs_", "project")), of(other("docs_"), "fetch"));
        assert_eq!(tool(json!({"_meta": {"toolName": "mcp__docs__fetch"}})), fetch);
        assert_eq!(tool(json!({"_meta": {"toolName": "run_shell_command"}})), of(Origin::Own, "run_shell_command"));
        assert_eq!(tool(json!({"_meta": {"tool_name": "mcp_docs.fetch"}})), fetch);
        assert_eq!(tool(json!({"_meta": {"tool_name": "bash"}})), of(Origin::Own, "bash"));
        let agy = json!({"name": "call_mcp_tool", "rawInput": {"ServerName": "docs", "ToolName": "fetch"}});
        assert_eq!(tool(agy), fetch);
        let codex = json!({"_meta": {"is_mcp_tool_call": true}, "rawInput": {"server": "docs", "tool": "fetch"}});
        assert_eq!(tool(codex), fetch);
        let grok = |name: &str, input: Json| json!({"_meta": {"x.ai/tool": {"name": name}}, "rawInput": input});
        assert_eq!(tool(grok("use_tool", json!({"tool_name": "docs__fetch"}))), fetch);
        assert_eq!(tool(grok("run_terminal_command", json!({}))), of(Origin::Own, "run_terminal_command"));
        let devin = |name: &str| {
            json!({"_meta": {
                "cognition.ai/inferenceToolName":name, "cognition.ai/eventType":"mcp_tool_call"
            }})
        };
        assert_eq!(tool(devin("mcp__my-docs__my-tool")), of(Origin::Server("my-docs".into()), "my-tool"));
        assert_eq!(tool(devin("mcp__a__b__c")), of(Origin::Server("a".into()), "b__c"));
        let mut own = devin("mcp__docs__fetch");
        own["_meta"]["cognition.ai/eventType"] = json!("tool_call");
        assert_eq!(tool(own), of(Origin::Own, "mcp__docs__fetch"));
        let done = json!({"sessionUpdate":"tool_call_update","toolCallId":"1","status":"completed",
            "_meta":{"cognition.ai/inferenceToolName":"mcp__docs__fetch"}});
        let Some(Update::ToolChanged(_, change)) = sent(done) else { panic!("no change") };
        assert_eq!(change.tool, None, "it stays a server's tool");
        let muse = |name| json!({"name":name, "_meta":{"dev.muse":{"providerToolCallId":"call_1"}}});
        assert_eq!(tool(muse("mcp__Docs2__Read1")), of(Origin::Server("Docs2".into()), "Read1"));
        for ambiguous in ["mcp__dócs__fetch", "mcp__a__b__c", "mcp__docs__my_tool", "mcp____read", "mcp__docs__"] {
            assert_eq!(tool(muse(ambiguous)), of(Origin::Unsaid, ambiguous));
        }

        // A name alone does not say whose it is, and what is given or shown to people says nothing.
        assert_eq!(tool(json!({"name": "mcp__docs__fetch"})), of(Origin::Unsaid, "mcp__docs__fetch"));
        assert_eq!(tool(json!({"name": "docs_fetch"})), of(Origin::Unsaid, "docs_fetch"));
        assert_eq!(tool(json!({"rawInput": {"server": "docs", "tool": "fetch", "tool_name": "docs__fetch"}})), None);
        assert_eq!(tool(json!({"title": "mcp__docs__fetch"})), None);
        assert_eq!(tool(json!({"name": "call_mcp_tool"})), None);
        assert_eq!(tool(grok("use_tool", json!({}))), None);
    }

    #[test]
    fn a_call_is_of_the_tool_it_was_last_said_to_be_of() {
        let begun = json!({"sessionUpdate": "tool_call", "toolCallId": "1", "title": "a", "name": "mcp__docs__fetch",
            "_meta": {"claudeCode": {"toolName": "mcp__docs__fetch"}}});
        let Some(Update::Tool(mut call)) = sent(begun) else { panic!("no call") };
        let mut then = |mut more: Json| {
            more["sessionUpdate"] = json!("tool_call_update");
            more["toolCallId"] = json!("1");
            let Some(Update::ToolChanged(_, change)) = sent(more) else { panic!("no change") };
            call.update(change);
            call.of_server().map(|(server, name)| format!("{server}/{name}"))
        };
        assert_eq!(then(json!({"title": "other: draw"})).as_deref(), Some("docs/fetch"));
        assert_eq!(then(json!({"name": "fetch"})).as_deref(), Some("docs/fetch"), "said again in short");
        assert_eq!(then(json!({"_meta": {"toolName": "mcp__other__draw"}})).as_deref(), Some("other/draw"));
        assert_eq!(then(json!({"name": "fetch"})), None, "another, and not said whose");
        let claude = |more: Json| {
            let mut said = json!({"toolName": "mcp__docs__fetch"});
            said.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({"name": "mcp__docs__fetch", "_meta": {"claudeCode": said}})
        };
        assert_eq!(
            then(claude(json!({"mcpServer": {"name": "do cs", "source": "dynamic"}}))).as_deref(),
            Some("do cs/mcp__docs__fetch")
        );
        assert_eq!(
            then(claude(json!({"mcpServer": {"name": "docs", "source": "dynamic"}}))).as_deref(),
            Some("docs/fetch")
        );
        assert_eq!(then(claude(json!({"mcpServer": {"name": "docs", "source": "user"}}))), None);
        assert_eq!(then(claude(json!({}))), None, "in short, once it has asked");
    }

    #[test]
    fn what_a_subagent_does_is_as_it_was_or_unknown_or_what_is_said() {
        let doing = |state: Json| {
            let mut update = json!({"sessionUpdate": "subagent_update", "sessionId": "a"});
            if state != json!("left out") {
                update["state"] = state;
            }
            match sent(update) {
                Some(Update::Subagent { doing, title: None, .. }) => doing,
                other => panic!("{other:?}"),
            }
        };
        let idle = |reason: &str| json!({"state": "idle", "stopReason": reason});
        assert_eq!(doing(json!("left out")), None);
        assert_eq!(doing(Json::Null), Some(Doing::Unknown));
        assert_eq!(doing(json!({"state": "unknown"})), Some(Doing::Unknown));
        assert_eq!(doing(json!({"state": "running"})), Some(Doing::Working));
        assert_eq!(doing(json!({"state": "requires_action"})), Some(Doing::Waiting));
        for (state, ending) in [
            (idle("end_turn"), Ending::Finished),
            (idle("cancelled"), Ending::Cancelled),
            (idle("max_tokens"), Ending::TokenLimit),
            (idle("max_turn_requests"), Ending::RequestLimit),
            (idle("refusal"), Ending::Refused),
            (json!({"state": "idle"}), Ending::Unsaid),
            (
                json!({"state": "idle", "stopReason": "error", "error": {"code": -32000, "message": "No key"}}),
                Ending::Failed("No key".to_owned()),
            ),
        ] {
            assert_eq!(doing(state.clone()), Some(Doing::Ended(ending)), "{state}");
        }
    }

    #[test]
    fn a_title_is_as_it_was_or_taken_back_or_what_is_said() {
        for (title, expected) in [(None, None), (Some(Json::Null), Some("")), (Some(json!("Tester")), Some("Tester"))] {
            let mut update = json!({"sessionUpdate": "subagent_update", "sessionId": "a"});
            title.into_iter().for_each(|title| update["title"] = title);
            let Some(Update::Subagent { title, .. }) = sent(update) else { panic!("no subagent") };
            assert_eq!(title.as_deref(), expected);
        }
    }

    #[test]
    fn a_notice_is_what_it_says_and_adds() {
        let notice = |severity: &str, description: Json| {
            sent(json!({"sessionUpdate": "notice", "severity": severity, "title": "Slow", "description": description}))
        };
        assert_eq!(notice("warning", json!("Again")), Some(Update::Notice(Level::Warning, "Slow\nAgain".to_owned())));
        assert_eq!(notice("error", Json::Null), Some(Update::Notice(Level::Error, "Slow".to_owned())));
        assert_eq!(notice("_own", json!("")), Some(Update::Notice(Level::Info, "Slow".to_owned())));
    }

    #[test]
    fn a_way_to_sign_in_is_the_agents_unless_it_is_a_command() {
        let of = |method: Json| sign_in(&serde_json::from_value(method).unwrap()).command;
        assert_eq!(of(json!({"id": "a", "name": "A"})), None);
        let command = json!({"type": "terminal", "id": "a", "name": "A", "args": ["--login"], "env": {"K": "v"}});
        let env = [("K".to_owned(), "v".to_owned())].into();
        assert_eq!(of(command), Some(SignInCommand { args: vec!["--login".to_owned()], env }));
    }

    #[test]
    fn a_message_between_sessions_says_what_is_known_of_it() {
        let whole = json!({"sessionUpdate": "session_message", "messageId": "n", "senderSessionId": "a",
            "recipientSessionId": "b", "content": [text("And "), text("again")]});
        let expected = Update::Message {
            id: "n".into(),
            from: Some("a".into()),
            to: Some("b".into()),
            text: Some("And again".to_owned()),
        };
        assert_eq!(sent(whole), Some(expected));
        let bare = json!({"sessionUpdate": "session_message", "messageId": "n"});
        assert_eq!(sent(bare), Some(Update::Message { id: "n".into(), from: None, to: None, text: None }));
        let more = json!({"sessionUpdate": "session_message_chunk", "messageId": "n", "content": text("c")});
        assert_eq!(sent(more), Some(Update::MessageMore("n".into(), "c".to_owned())));
    }

    #[test]
    fn a_plan_the_commands_and_the_use_are_told() {
        let entry = |content: &str, status: &str| json!({"content": content, "priority": "high", "status": status});
        let plan = json!({"sessionUpdate": "plan",
            "entries": [entry("Read", "completed"), entry("Write", "in_progress"), entry("Test", "pending")]});
        let step = |(text, status): (&str, _)| Step { text: text.to_owned(), status };
        let steps = [("Read", StepStatus::Completed), ("Write", StepStatus::UnderWay), ("Test", StepStatus::Pending)];
        assert_eq!(sent(plan), Some(Update::Plan(steps.map(step).into())));

        let commands = json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "compact", "description": "Shorten"}, {"name": "plan", "description": "Plan", "input": {"hint": "what"}}]});
        let command = |name: &str, about: &str, takes: Option<&str>| AgentCommand {
            name: name.to_owned(),
            about: about.to_owned(),
            takes: takes.map(str::to_owned),
        };
        let expected = vec![command("compact", "Shorten", None), command("plan", "Plan", Some("what"))];
        assert_eq!(sent(commands), Some(Update::Commands(expected)));

        let usage = json!({"sessionUpdate": "usage_update", "used": 26_400, "size": 272_000,
            "cost": {"amount": 0.0761, "currency": "USD"}});
        let cost = Some(Cost { amount: 0.0761, currency: "USD".to_owned() });
        assert_eq!(sent(usage), Some(Update::Usage(Usage { used: 26_400, size: 272_000, cost })));
        assert_eq!(sent(json!({"sessionUpdate": "session_info_update", "title": "a"})), None);
    }

    #[test]
    fn a_session_of_before_has_the_time_it_says() {
        let of = |at: &str| {
            let info = json!({"sessionId": "a", "cwd": "/", "updatedAt": at});
            earlier(serde_json::from_value(info).unwrap()).updated
        };
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_772_611_200);
        assert_eq!(of("2026-03-04T10:00:00+02:00"), Some(at));
        assert_eq!(of("yesterday"), None);
    }

    #[test]
    fn servers_are_given_as_the_protocol_wants_them() {
        let pairs = |name: &str, value: &str| BTreeMap::from([(name.to_owned(), value.to_owned())]);
        let args = vec!["-c".to_owned()];
        let program = ServerAt::Program { program: "/bin/sh".into(), args, env: pairs("KEY", "y") };
        let address = ServerAt::Address { url: "https://a.ro/mcp".to_owned(), headers: pairs("Authorization", "x") };
        let given = [("browser", program), ("docs", address)].map(|(name, at)| McpServer { name: name.to_owned(), at });
        assert_eq!(
            serde_json::to_value(servers(given.into())).unwrap(),
            json!([
                {"name": "browser", "command": "/bin/sh", "args": ["-c"], "env": [{"name": "KEY", "value": "y"}]},
                {"type": "http", "name": "docs", "url": "https://a.ro/mcp", "headers": [{"name": "Authorization", "value": "x"}]},
            ])
        );
    }

    fn asked(properties: Json, required: Json) -> Option<Form> {
        let schema = json!({"type": "object", "properties": properties, "required": required});
        form(&serde_json::from_value(schema).expect("a schema"))
    }

    fn press(form: &mut Form, keys: &[Key]) -> Outcome {
        keys.iter().map(|key| form.key(*key)).last().expect("a key")
    }

    #[test]
    fn a_choice_has_the_detail_that_devin_puts_in_its_metadata() {
        let properties = json!({"q0": {"type": "string", "title": "Choice", "oneOf": [
            {"const": "Alpha", "title": "Alpha", "_meta": {"cognition.ai/description": "Choose Alpha."}},
            {"const": "Beta", "title": "Beta", "description": "Choose Beta.",
                "_meta": {"cognition.ai/description": "fallback"}}
        ]}});
        let form = asked(properties, json!(["q0"])).unwrap();
        let Input::One { choices, .. } = &form.fields()[0].input else { panic!("no choices") };
        assert_eq!(choices[0].detail, "Choose Alpha.");
        assert_eq!(choices[1].detail, "Choose Beta.");
    }

    #[test]
    fn every_kind_of_field_is_filled_in_and_sent() {
        let mut form = asked(
            json!({
                "a_text": {"type": "string", "title": "Name"},
                "b_one": {"type": "string", "enum": ["low", "high"]},
                "c_whole": {"type": "integer", "minimum": 1, "maximum": 9},
                "d_number": {"type": "number"},
                "e_bool": {"type": "boolean", "default": true},
                "f_many": {"type": "array", "items": {"type": "string", "enum": ["x", "y", "z"]}},
                "g_empty": {"type": "string"},
            }),
            json!(["a_text", "b_one"]),
        )
        .unwrap();
        press(&mut form, &[Typed('I'), Typed('o'), Typed('x'), Erase, Down]);
        press(&mut form, &[Right, Right, Down, Typed('7'), Down, Typed('.'), Typed('5'), Down]);
        press(&mut form, &[Left, Left, Left, Down, Typed(' '), Right, Right, Typed(' '), Down, Down]);
        assert_eq!(form.rows()[0].text, "Name*: Io▏");
        let Outcome::Sent(content) = press(&mut form, &[Confirm]) else { panic!("{:?}", form.problem()) };
        assert_eq!(
            serde_json::to_value(content_of(content)).unwrap(),
            json!({"a_text": "Io", "b_one": "high", "c_whole": 7, "d_number": 0.5, "e_bool": false, "f_many": ["x", "z"]})
        );
    }

    #[test]
    fn a_field_of_an_unknown_kind_is_not_shown_as_another() {
        assert!(asked(json!({"n": {"type": "_colour"}}), json!([])).is_none());
    }
}
