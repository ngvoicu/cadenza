//! Child session updates sent through `opencode/session/child_update`, as OpenCode does when the client
//! announces `clientCapabilities._meta["opencode/child-session-updates"] = true`.

use agent_client_protocol::JsonRpcNotification;
use agent_client_protocol::v1::schema::{self as acp, SessionUpdate};
use cadenza_core::agent::{Doing, Ending, SessionId};
use serde::{Deserialize, Serialize};

use crate::convert;

/// The `clientCapabilities._meta` and `agentCapabilities._meta` flag that turns these updates on.
pub const CAPABILITY: &str = "opencode/child-session-updates";

/// What OpenCode says of a subagent: its state, or an update of its session.
#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "opencode/session/child_update")]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub root_session_id: acp::SessionId,
    pub child_session_id: acp::SessionId,
    #[serde(default)]
    pub parent_session_id: Option<acp::SessionId>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub error: Option<serde_json::Value>,
    #[serde(default)]
    pub update: Option<SessionUpdate>,
}

/// What a child-session notification carries for the core.
pub enum ChildEvent {
    Status { parent: SessionId, session: SessionId, title: Option<String>, doing: Doing },
    Update { parent: SessionId, session: SessionId, title: Option<String>, update: Box<SessionUpdate> },
}

impl Notification {
    /// None when the notification carries nothing to show, such as `created` before `running`.
    pub fn into_event(self) -> Option<ChildEvent> {
        let parent = convert::session(self.parent_session_id.as_ref().unwrap_or(&self.root_session_id));
        let session = convert::session(&self.child_session_id);
        let title = self.title.filter(|title| !title.trim().is_empty());
        match self.kind.as_str() {
            "status" => {
                let doing = match self.status.as_deref()? {
                    // `running` follows at once; leaving `created` out avoids announcing start twice or
                    // showing an active subagent that never ran.
                    "created" => return None,
                    "running" => Doing::Working,
                    "completed" => Doing::Ended(Ending::Finished),
                    "interrupted" => Doing::Ended(Ending::Cancelled),
                    "failed" => Doing::Ended(Ending::Failed(error_text(self.error))),
                    _ => Doing::Unknown,
                };
                Some(ChildEvent::Status { parent, session, title, doing })
            }
            "update" => {
                self.update.map(|update| ChildEvent::Update { parent, session, title, update: Box::new(update) })
            }
            _ => None,
        }
    }
}

fn error_text(error: Option<serde_json::Value>) -> String {
    let Some(error) = error else { return String::new() };
    let text = error.get("message").or(Some(&error)).and_then(serde_json::Value::as_str);
    text.unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::JsonRpcMessage as _;
    use serde_json::{Value as Json, json};

    use super::*;

    fn parsed(params: Json) -> Option<ChildEvent> {
        Notification::parse_message("opencode/session/child_update", &params).unwrap().into_event()
    }

    #[test]
    fn child_statuses_map_to_subagent_doing_and_created_is_silent() {
        let status = |status: &str, extra: Json| {
            let mut params = json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_child",
                "parentSessionId": "ses_parent",
                "depth": 2,
                "title": "Helper",
                "type": "status",
                "status": status,
            });
            if let Some(map) = extra.as_object() {
                params.as_object_mut().unwrap().extend(map.clone());
            }
            parsed(params)
        };
        assert!(status("created", json!({})).is_none());
        for (wire, extra, expected) in [
            ("running", json!({}), Doing::Working),
            ("completed", json!({}), Doing::Ended(Ending::Finished)),
            ("interrupted", json!({}), Doing::Ended(Ending::Cancelled)),
            (
                "failed",
                json!({"error": {"type": "provider.invalid-request", "message": "Bad request", "status": 400}}),
                Doing::Ended(Ending::Failed("Bad request".to_owned())),
            ),
            ("failed", json!({"error": "Boom"}), Doing::Ended(Ending::Failed("Boom".to_owned()))),
            ("failed", json!({}), Doing::Ended(Ending::Failed(String::new()))),
            ("other", json!({}), Doing::Unknown),
        ] {
            let Some(ChildEvent::Status { parent, session, title, doing }) = status(wire, extra) else {
                panic!("expected status for {wire}");
            };
            assert_eq!(parent, "ses_parent".into());
            assert_eq!(session, "ses_child".into());
            assert_eq!(title.as_deref(), Some("Helper"));
            assert_eq!(doing, expected, "{wire}");
        }
    }

    #[test]
    fn child_updates_carry_the_inner_session_update_and_fall_back_to_root() {
        let params = json!({
            "rootSessionId": "ses_root",
            "childSessionId": "ses_child",
            "title": "Helper",
            "type": "update",
            "update": {
                "sessionUpdate": "tool_call",
                "toolCallId": "ses_child:call_1",
                "name": "shell",
                "title": "Helper: shell",
                "kind": "execute",
                "status": "pending",
            },
        });
        let Some(ChildEvent::Update { parent, session, title, update }) = parsed(params) else {
            panic!("expected update");
        };
        assert_eq!((parent, session, title.as_deref()), ("ses_root".into(), "ses_child".into(), Some("Helper")));
        assert!(matches!(*update, SessionUpdate::ToolCall(_)));
        assert!(
            parsed(json!({
                "rootSessionId": "ses_root",
                "childSessionId": "ses_child",
                "type": "unknown",
            }))
            .is_none()
        );
    }
}
