//! What Antigravity says only in the ids of its tool calls.
//!
//! What a subagent calls, and what it asks permission for, comes as the main session's, with the
//! subagent's own session id and a colon in front of the call's id. A question of Antigravity's own
//! comes as a request for permission with an id that begins with `interaction_`, after that front if
//! there is one. Its choices are answers, so it is taken for no call of a tool: nothing approves it
//! by itself.

use cadenza_core::agent::{SessionId, Update};
use cadenza_core::tool::{CallId, ToolChange, ToolStatus};

/// The name Antigravity gives itself.
pub const NAME: &str = "Antigravity ACP Server";

/// Reads an update of `session`. Gives the subagent that it is of, and that one's call if it is over.
pub fn update(session: &SessionId, update: &mut Update) -> Option<(SessionId, Option<CallId>)> {
    let (call, tool, status) = match update {
        Update::Tool(call) => (&call.id, &mut call.tool, Some(call.status)),
        Update::ToolChanged(call, change) => (&*call, &mut change.tool, change.status),
        _ => return None,
    };
    let (subagent, is_question) = read(session, call);
    if is_question {
        *tool = None;
    }
    let is_over = matches!(status, Some(ToolStatus::Completed | ToolStatus::Failed));
    Some((subagent?, is_over.then(|| call.clone())))
}

/// Reads a request of `session` for permission to run `call`. Gives the subagent that asks.
pub fn request(session: &SessionId, call: &CallId, change: &mut ToolChange) -> Option<SessionId> {
    let (subagent, is_question) = read(session, call);
    if is_question {
        change.tool = None;
    }
    subagent
}

/// The subagent that made `call`, and whether it is a question of Antigravity's own.
fn read(session: &SessionId, call: &CallId) -> (Option<SessionId>, bool) {
    let call = call.to_string();
    let (subagent, own) = match call.split_once(':') {
        Some((front, own)) if is_uuid(front) && !own.is_empty() => (Some(SessionId::from(front)), own),
        _ => (None, &*call),
    };
    (subagent.filter(|subagent| subagent != session), own.starts_with("interaction_"))
}

fn is_uuid(text: &str) -> bool {
    let lengths = text.split('-').map(str::len);
    lengths.eq([8, 4, 4, 4, 12]) && text.chars().all(|letter| letter == '-' || letter.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    const CHILD: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

    #[test]
    fn only_a_session_id_and_a_colon_in_front_of_a_call_make_it_a_subagents() {
        let read = |call: &str| super::read(&"main".into(), &call.into());
        assert_eq!(read(&format!("{CHILD}:call_1")), (Some(CHILD.into()), false));
        assert_eq!(read(&format!("{CHILD}:{CHILD}")), (Some(CHILD.into()), false));
        for of_none in [
            "call_1",
            "server:call_1",
            "0f1e2d3c4b5a69788796a5b4c3d2e1f0:call_1",
            "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1fg:call_1",
            CHILD,
            &format!("{CHILD}:"),
        ] {
            assert_eq!(read(of_none), (None, false), "{of_none}");
        }
        // The session's own id in front makes no other session of it.
        let of_child = format!("{CHILD}:call_1");
        assert_eq!(super::read(&CHILD.into(), &(&*of_child).into()), (None, false));
    }

    #[test]
    fn a_question_is_told_by_how_its_id_begins() {
        let read = |call: &str| super::read(&"main".into(), &call.into());
        assert_eq!(read("interaction_1"), (None, true));
        assert_eq!(read(&format!("{CHILD}:interaction_1")), (Some(CHILD.into()), true));
        assert_eq!(read("an_interaction_1"), (None, false));
    }
}
