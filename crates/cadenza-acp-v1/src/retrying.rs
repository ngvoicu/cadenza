//! `_session/retrying`, by which Vibe says that it asks its model again after a call to it failed. It
//! does so by itself: nothing is to be sent to it, and the turn goes on.

use agent_client_protocol::JsonRpcNotification;
use agent_client_protocol::v1::schema::SessionId;
use cadenza_core::agent::{Level, Update};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_session/retrying")]
#[serde(rename_all = "camelCase")]
pub struct Retrying {
    pub session_id: SessionId,
    /// Why, in fixed words of Vibe's such as `HTTP 429`: never in those of the provider of the model.
    detail: String,
}

impl Retrying {
    pub fn notice(self) -> Update {
        Update::Notice(Level::Warning, format!("Trying the model again: {}", self.detail))
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::JsonRpcMessage as _;
    use serde_json::json;

    use super::*;

    #[test]
    fn what_vibe_says_as_it_tries_again_is_a_notice() {
        let params = json!({"sessionId": "s", "category": "rate_limited", "detail": "HTTP 429"});
        let retrying = Retrying::parse_message("_session/retrying", &params).unwrap();
        assert_eq!(retrying.notice(), Update::Notice(Level::Warning, "Trying the model again: HTTP 429".to_owned()));
    }
}
