//! Extensions that Grok sends in methods of its own: MCP server forms (`_x.ai/mcp/elicit`) and
//! session notifications (`_x.ai/session_notification` during a turn, `_x.ai/session/update` on replay).

use std::collections::BTreeMap;

use agent_client_protocol::v1::schema::{ElicitationContentValue, ElicitationSchema, SessionId};
use agent_client_protocol::{
    Error, JsonRpcMessage, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, Result, UntypedMessage,
};
use cadenza_core::agent::{self, Doing, Ending};
use cadenza_core::form;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::convert;

pub const NOTIFICATION: &str = "_x.ai/session_notification";
pub const REPLAY: &str = "_x.ai/session/update";

/// A form that an MCP server asks for, as Grok hands it on.
#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_x.ai/mcp/elicit", response = ElicitResponse)]
#[serde(rename_all = "camelCase")]
pub struct ElicitRequest {
    pub session_id: SessionId,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    pub message: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub requested_schema: Option<ElicitationSchema>,
}

impl ElicitRequest {
    /// Whether this asks for a form, and not a mode that is not offered (such as a URL).
    pub fn is_form(&self) -> bool {
        self.mode.as_deref().unwrap_or("form") == "form"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonRpcResponse)]
#[serde(tag = "outcome", rename_all = "lowercase")]
pub enum ElicitResponse {
    Accept { content: BTreeMap<String, ElicitationContentValue> },
    Decline,
    Cancel,
}

impl ElicitResponse {
    pub fn new(answer: Option<Option<form::Content>>) -> Self {
        match answer {
            Some(Some(content)) => Self::Accept { content: convert::content_of(content) },
            Some(None) => Self::Decline,
            None => Self::Cancel,
        }
    }
}

/// What Grok tells of its subagents and interactions in `_x.ai/session_notification` and `_x.ai/session/update`.
/// Anything else in those notifications is ignored.
#[derive(Debug, Clone, PartialEq)]
pub enum Notification {
    Subagent { parent: agent::SessionId, session: agent::SessionId, title: Option<String>, doing: Doing },
    Resolved { session: agent::SessionId, tool_call_id: String },
    Ignored,
}

impl Notification {
    fn from_params(params: &Json) -> Self {
        let Some(session) = params.get("sessionId").and_then(Json::as_str).filter(|id| !id.is_empty()) else {
            return Self::Ignored;
        };
        let Some(update) = params.get("update") else {
            return Self::Ignored;
        };
        let text = |key: &str| update.get(key).and_then(Json::as_str).filter(|value| !value.trim().is_empty());
        match update.get("sessionUpdate").and_then(Json::as_str) {
            Some("subagent_spawned") => {
                let Some(child) = text("child_session_id").or_else(|| text("subagent_id")) else {
                    return Self::Ignored;
                };
                let parent = text("parent_session_id").unwrap_or(session);
                let title = text("description").or_else(|| text("subagent_type")).map(str::to_owned);
                Self::Subagent { parent: parent.into(), session: child.into(), title, doing: Doing::Working }
            }
            Some("subagent_finished") => {
                let Some(child) = text("child_session_id").or_else(|| text("subagent_id")) else {
                    return Self::Ignored;
                };
                let parent = text("parent_session_id").unwrap_or(session);
                let error = text("error").map(str::to_owned);
                let ending = match update.get("status").and_then(Json::as_str) {
                    Some("completed") => Ending::Finished,
                    Some("cancelled" | "canceled") => Ending::Cancelled,
                    Some("failed" | "error") => Ending::Failed(error.unwrap_or_default()),
                    _ => error.map_or(Ending::Unsaid, Ending::Failed),
                };
                Self::Subagent {
                    parent: parent.into(),
                    session: child.into(),
                    title: None,
                    doing: Doing::Ended(ending),
                }
            }
            Some("interaction_resolved") => {
                let Some(tool_call_id) = text("tool_call_id") else {
                    return Self::Ignored;
                };
                Self::Resolved { session: session.into(), tool_call_id: tool_call_id.to_owned() }
            }
            _ => Self::Ignored,
        }
    }
}

impl JsonRpcMessage for Notification {
    fn matches_method(method: &str) -> bool {
        matches!(method, NOTIFICATION | REPLAY)
    }

    fn method(&self) -> &str {
        NOTIFICATION
    }

    fn to_untyped_message(&self) -> Result<UntypedMessage> {
        UntypedMessage::new(NOTIFICATION, &Json::Null)
    }

    fn parse_message(method: &str, params: &Json) -> Result<Self> {
        if !Self::matches_method(method) {
            return Err(Error::method_not_found());
        }
        Ok(Self::from_params(params))
    }
}

impl JsonRpcNotification for Notification {}

#[cfg(test)]
mod tests {
    use agent_client_protocol::ErrorCode;
    use serde_json::json;

    use super::*;

    const ELICIT: &str = "_x.ai/mcp/elicit";

    #[test]
    fn mcp_elicit_uses_the_same_schema_and_answers_with_outcome() {
        let params = json!({
            "sessionId": "s",
            "toolCallId": "mcp-elicit-1",
            "serverName": "host",
            "message": "Provide deployment info",
            "mode": "form",
            "requestedSchema": {
                "type": "object",
                "properties": {
                    "env": {"type": "string", "title": "Environment", "enum": ["dev", "prod"]},
                    "replicas": {"type": "integer", "minimum": 1, "maximum": 10},
                    "confirm": {"type": "boolean", "default": false},
                },
                "required": ["env"],
            },
        });
        let request = ElicitRequest::parse_message(ELICIT, &params).unwrap();
        assert!(request.is_form());
        assert_eq!(request.tool_call_id.as_deref(), Some("mcp-elicit-1"));
        let form = convert::form(request.requested_schema.as_ref().unwrap()).unwrap();
        let filled = form.filled(json!({"env": "prod", "replicas": 3, "confirm": true}).as_object().unwrap()).unwrap();
        assert_eq!(
            ElicitResponse::new(Some(Some(filled))).into_json(ELICIT).unwrap(),
            json!({"outcome": "accept", "content": {"env": "prod", "replicas": 3, "confirm": true}})
        );
        assert_eq!(ElicitResponse::new(Some(None)).into_json(ELICIT).unwrap(), json!({"outcome": "decline"}));
        assert_eq!(ElicitResponse::new(None).into_json(ELICIT).unwrap(), json!({"outcome": "cancel"}));

        let url = json!({"sessionId": "s", "message": "Open", "mode": "url"});
        assert!(!ElicitRequest::parse_message(ELICIT, &url).unwrap().is_form());
        let missing = json!({"message": "No session"});
        assert_eq!(ElicitRequest::parse_message(ELICIT, &missing).unwrap_err().code, ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn subagent_lifecycle_and_resolved_interactions_are_read_from_both_notification_methods() {
        let parse = |method: &str, params: Json| Notification::parse_message(method, &params).unwrap();

        let spawned = json!({
            "sessionId": "root",
            "update": {
                "sessionUpdate": "subagent_spawned",
                "subagent_id": "child",
                "parent_session_id": "root",
                "child_session_id": "child",
                "subagent_type": "general-purpose",
                "description": "Check drawings",
            }
        });
        for method in [NOTIFICATION, REPLAY] {
            assert_eq!(
                parse(method, spawned.clone()),
                Notification::Subagent {
                    parent: "root".into(),
                    session: "child".into(),
                    title: Some("Check drawings".to_owned()),
                    doing: Doing::Working,
                },
                "{method}"
            );
        }

        // Without description, falls back to subagent_type.
        let typed = json!({
            "sessionId": "root",
            "update": {"sessionUpdate": "subagent_spawned", "subagent_id": "c2", "subagent_type": "explore", "description": " "}
        });
        assert_eq!(
            parse(NOTIFICATION, typed),
            Notification::Subagent {
                parent: "root".into(),
                session: "c2".into(),
                title: Some("explore".to_owned()),
                doing: Doing::Working,
            }
        );

        // Finished: completed, cancelled, failed, unknown.
        for (status, error, expected) in [
            ("completed", None, Ending::Finished),
            ("cancelled", Some("Subagent was cancelled"), Ending::Cancelled),
            ("failed", Some("API error"), Ending::Failed("API error".to_owned())),
            ("failed", None, Ending::Failed(String::new())),
            ("timed_out", Some("Too slow"), Ending::Failed("Too slow".to_owned())),
            ("other", None, Ending::Unsaid),
        ] {
            let mut update =
                json!({"sessionUpdate": "subagent_finished", "child_session_id": "child", "status": status});
            if let Some(error) = error {
                update["error"] = json!(error);
            }
            assert_eq!(
                parse(NOTIFICATION, json!({"sessionId": "root", "update": update})),
                Notification::Subagent {
                    parent: "root".into(),
                    session: "child".into(),
                    title: None,
                    doing: Doing::Ended(expected),
                },
                "{status}"
            );
        }

        let resolved = json!({
            "sessionId": "root",
            "update": {"sessionUpdate": "interaction_resolved", "tool_call_id": "call_2"}
        });
        assert_eq!(
            parse(NOTIFICATION, resolved),
            Notification::Resolved { session: "root".into(), tool_call_id: "call_2".to_owned() }
        );

        // Other notifications are ignored.
        for other in [
            json!({"sessionId": "root", "update": {"sessionUpdate": "turn_completed", "stop_reason": "end_turn"}}),
            json!({"sessionId": "root", "update": {"sessionUpdate": "response_completed"}}),
            json!({"sessionId": "root", "update": {"sessionUpdate": "session_summary_generated", "session_summary": "x"}}),
            json!({"sessionId": "root", "update": {"sessionUpdate": "background_tasks", "tasks": []}}),
            json!({"sessionId": "root", "update": {"sessionUpdate": "interaction_resolved"}}),
            json!({"update": {"sessionUpdate": "subagent_spawned", "child_session_id": "c"}}),
        ] {
            assert_eq!(parse(NOTIFICATION, other.clone()), Notification::Ignored, "{other}");
        }
    }
}
