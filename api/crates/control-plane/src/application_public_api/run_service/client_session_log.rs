use super::{NativeRunRequest, TranslationProtocol};
use control_plane_contracts::ports::{resolve_client_log_identity, ApplicationRunLogContext};

/// Read explicit client declarations before bind_conversation can mint an ID.
/// Never write these values into the request, history or provider session.
pub(super) fn capture(
    request: &NativeRunRequest,
    protocol: TranslationProtocol,
) -> Option<ApplicationRunLogContext> {
    let session_headers: &[&str] = match protocol {
        TranslationProtocol::AnthropicMessages => &[
            "x-claude-code-session-id",
            "x-deepseek-harness-session-id",
            "x-opencode-session",
            "x-session-id",
        ],
        TranslationProtocol::OpenAiChat => &[
            "x-deepseek-harness-session-id",
            "x-opencode-session",
            "x-session-id",
            "session-id",
        ],
        TranslationProtocol::Native | TranslationProtocol::OpenAiResponses => return None,
    };
    let mut sources = Vec::new();
    let mut sessions = Vec::new();
    if protocol == TranslationProtocol::AnthropicMessages {
        // The Messages mapper already resolves Claude Code's metadata.user_id
        // and metadata.session_id, including the gateway's header fallback.
        if let Some(id) = request.conversation.get("id").and_then(|v| v.as_str()) {
            sources.push("conversation.id".into());
            sessions.push(Some(id));
        }
    }
    let mut threads = Vec::new();
    let mut compaction = false;
    if let Some(envelope) = &request.client_protocol_envelope {
        // DSH declares purpose independently of its optional session ID.
        // It is not an instruction to change the Native execution operation.
        compaction = envelope
            .headers
            .get("x-deepseek-harness-compact")
            .is_some_and(|values| matches!(values.as_slice(), [value] if value == "1"));
        for &name in session_headers {
            if let Some(values) = envelope.headers.get(name) {
                sources.push(format!("header.{name}"));
                sessions.extend(values.iter().map(|v| Some(v.as_str())));
            }
        }
        if protocol == TranslationProtocol::OpenAiChat {
            if let Some(values) = envelope.headers.get("thread-id") {
                sources.push("header.thread-id".into());
                threads.extend(values.iter().map(|v| Some(v.as_str())));
            }
        }
    }
    // A compact marker can stand alone, but cannot repair a missing or
    // ambiguous identity. Only unknown_turn is eligible for attachment.
    let (session_id, thread_id, status) = match (
        resolve_client_log_identity(&sessions),
        resolve_client_log_identity(&threads),
    ) {
        (Ok(None), Ok(None)) => (None, None, "missing_identity"),
        (Ok(session), Ok(thread)) => {
            let thread = thread.or_else(|| session.clone());
            (session, thread, "unknown_turn")
        }
        (Err(reason), _) | (_, Err(reason)) => (None, None, reason),
    };
    if thread_id.is_none() && !compaction {
        return None;
    }
    Some(ApplicationRunLogContext {
        protocol: Some(protocol.compatibility_mode().into()),
        identity_status: status.into(),
        request_kind: compaction.then(|| "compaction".into()),
        identity_sources: sources,
        call_kind: Some(request.execution.execution_operation().call_kind().into()),
        thread_id,
        session_id,
        ..Default::default()
    })
}

#[cfg(test)]
#[path = "_tests/client_session_log.rs"]
mod tests;
