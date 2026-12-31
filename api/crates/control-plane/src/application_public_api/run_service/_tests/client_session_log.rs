use super::*;
use crate::application_public_api::{
    client_protocol_envelope::{capture_client_protocol_envelope, ClientProtocolIngressPolicy},
    compat::{anthropic::translate_messages_request, openai::translate_chat_completion_request},
};
use serde_json::json;

fn chat(headers: &[(&str, &str)]) -> NativeRunRequest {
    let mut request = translate_chat_completion_request(json!({
        "model": "test", "user": "external", "messages": [{"role":"user","content":"hello"}]
    }))
    .unwrap()
    .request;
    request.client_protocol_envelope = capture_client_protocol_envelope(
        ClientProtocolIngressPolicy::OpenAiChat,
        headers.iter().copied(),
    );
    request
}

#[test]
fn chat_explicit_sessions_are_log_only_and_never_supply_a_turn() {
    for name in [
        "x-deepseek-harness-session-id",
        "x-opencode-session",
        "X-Session-Id",
        "session-id",
    ] {
        let request = chat(&[(name, "session-A"), ("x-opencode-request", "request-B")]);
        let before = request.clone();
        let context = capture(&request, TranslationProtocol::OpenAiChat).unwrap();
        assert_eq!(request, before);
        assert_eq!(
            context,
            ApplicationRunLogContext {
                protocol: Some("openai-chat-completions-v1".into()),
                identity_status: "unknown_turn".into(),
                identity_sources: vec![format!("header.{}", name.to_ascii_lowercase())],
                thread_id: Some("session-A".into()),
                session_id: Some("session-A".into()),
                call_kind: Some("generate".into()),
                ..Default::default()
            }
        );
    }
}

#[test]
fn chat_thread_is_distinct_from_session_and_responses_is_untouched() {
    let request = chat(&[("thread-id", "thread-A"), ("session-id", "session-B")]);
    let context = capture(&request, TranslationProtocol::OpenAiChat).unwrap();
    assert_eq!(context.thread_id.as_deref(), Some("thread-A"));
    assert_eq!(context.session_id.as_deref(), Some("session-B"));
    assert!(capture(&request, TranslationProtocol::OpenAiResponses).is_none());
    assert!(capture(&request, TranslationProtocol::Native).is_none());
    let thread = chat(&[("thread-id", "thread-only")]);
    let context = capture(&thread, TranslationProtocol::OpenAiChat).unwrap();
    assert_eq!(context.thread_id.as_deref(), Some("thread-only"));
    assert!(context.session_id.is_none());
}

#[test]
fn absent_invalid_or_conflicting_declarations_do_not_enable_log_projection() {
    for headers in [
        vec![],
        vec![
            ("x-session-affinity", "a"),
            ("x-opencode-request", "b"),
            ("x-request-id", "c"),
        ],
        vec![("x-session-id", "a b")],
        vec![("x-session-id", "a"), ("x-session-id", "b")],
        vec![("x-session-id", "a"), ("x-opencode-session", "b")],
        vec![("thread-id", "bad thread"), ("session-id", "a")],
    ] {
        assert!(capture(&chat(&headers), TranslationProtocol::OpenAiChat).is_none());
    }
}

#[test]
fn messages_reuses_translated_claude_session_and_requires_header_agreement() {
    let mut request = translate_messages_request(json!({
        "model":"test", "max_tokens":32, "metadata":{"session_id":"session-A"},
        "messages":[{"role":"user","content":"hello"}]
    }))
    .unwrap()
    .request;
    let protocol = TranslationProtocol::AnthropicMessages;
    let context = capture(&request, protocol).unwrap();
    assert_eq!(context.protocol.as_deref(), Some("anthropic-messages-v1"));
    assert_eq!(context.identity_status, "unknown_turn");
    assert_eq!(context.thread_id.as_deref(), Some("session-A"));
    assert!(context.turn_id.is_none());
    for (id, expected) in [("session-A", true), ("session-B", false)] {
        request.client_protocol_envelope = capture_client_protocol_envelope(
            ClientProtocolIngressPolicy::AnthropicMessages,
            [("x-claude-code-session-id", id)],
        );
        assert_eq!(capture(&request, protocol).is_some(), expected);
    }
}

#[test]
fn messages_accepts_only_explicit_session_headers_without_metadata() {
    let mut request = translate_messages_request(json!({
        "model":"test", "max_tokens":32, "messages":[{"role":"user","content":"hello"}]
    }))
    .unwrap()
    .request;
    let protocol = TranslationProtocol::AnthropicMessages;
    assert!(capture(&request, protocol).is_none());
    for name in [
        "x-claude-code-session-id",
        "x-opencode-session",
        "X-Session-Id",
    ] {
        request.client_protocol_envelope = capture_client_protocol_envelope(
            ClientProtocolIngressPolicy::AnthropicMessages,
            [(name, "session-A")],
        );
        let context = capture(&request, protocol).unwrap();
        assert_eq!(context.thread_id.as_deref(), Some("session-A"));
        assert_eq!(context.session_id, context.thread_id);
        assert!(request.conversation.get("id").is_none());
    }
}

#[test]
fn dsh_compaction_is_log_only_on_messages_and_chat() {
    let mut messages = translate_messages_request(json!({
        "model":"test", "max_tokens":32, "messages":[{"role":"user","content":"hello"}]
    }))
    .unwrap()
    .request;
    let headers = [
        ("X-DeepSeek-Harness-Session-Id", "dsh-A"),
        ("X-DeepSeek-Harness-Compact", "1"),
    ];
    messages.client_protocol_envelope =
        capture_client_protocol_envelope(ClientProtocolIngressPolicy::AnthropicMessages, headers);
    for (request, protocol) in [
        (messages, TranslationProtocol::AnthropicMessages),
        (chat(&headers), TranslationProtocol::OpenAiChat),
    ] {
        let before = request.clone();
        let context = capture(&request, protocol).unwrap();
        assert_eq!(context.request_kind.as_deref(), Some("compaction"));
        assert_eq!(context.call_kind.as_deref(), Some("generate"));
        assert_eq!(context.thread_id.as_deref(), Some("dsh-A"));
        assert_eq!(context.identity_status, "unknown_turn");
        assert_eq!(request, before);
    }
}

#[test]
fn dsh_compact_requires_one_literal_one_and_never_invents_identity() {
    let name = "x-deepseek-harness-compact";
    let protocol = TranslationProtocol::OpenAiChat;
    for values in [
        vec![],
        vec!["0"],
        vec!["true"],
        vec!["01"],
        vec!["1", "0"],
        vec!["1", "1"],
    ] {
        let mut headers = vec![("x-deepseek-harness-session-id", "dsh-A")];
        headers.extend(values.into_iter().map(|v| (name, v)));
        assert!(capture(&chat(&headers), protocol)
            .unwrap()
            .request_kind
            .is_none());
    }
    let request = chat(&[(name, "1")]);
    let context = capture(&request, protocol).unwrap();
    assert_eq!(context.request_kind.as_deref(), Some("compaction"));
    assert_eq!(context.identity_status, "missing_identity");
    assert!(context.session_id.is_none() && context.thread_id.is_none());
    assert!(capture(&request, TranslationProtocol::OpenAiResponses).is_none());
    assert!(capture(&request, TranslationProtocol::Native).is_none());
}

#[test]
fn platform_headers_require_agreement_with_legacy_declarations() {
    let headers = [
        ("X-1Flowbase-Client-Session", "a"),
        ("X-1Flowbase-Client-Thread", "b"),
    ];
    let context = capture(&chat(&headers), TranslationProtocol::OpenAiChat).unwrap();
    assert_eq!(context.session_id.as_deref(), Some("a"));
    assert_eq!(context.thread_id.as_deref(), Some("b"));
    assert!(capture(
        &chat(&[headers[0], ("x-opencode-session", "other")]),
        TranslationProtocol::OpenAiChat
    )
    .is_none());
}

#[test]
fn responses_platform_headers_are_log_only_and_conflicts_fail_closed() {
    use crate::application_public_api::{
        client_protocol_envelope::provider_envelope,
        compat::openai::log_context::reconcile_client_log_headers,
    };
    let envelope = capture_client_protocol_envelope(
        ClientProtocolIngressPolicy::OpenAiResponses,
        [
            ("x-1flowbase-client-session", "a"),
            ("x-1flowbase-client-thread", "b"),
            ("x-1flowbase-private", "blocked"),
        ],
    )
    .unwrap();
    let mut context = ApplicationRunLogContext::default();
    reconcile_client_log_headers(&mut context, &envelope.headers);
    assert_eq!(context.session_id.as_deref(), Some("a"));
    assert_eq!(context.thread_id.as_deref(), Some("b"));
    context.thread_id = Some("conflict".into());
    reconcile_client_log_headers(&mut context, &envelope.headers);
    assert_eq!(context.identity_status, "conflicting_identity");
    assert!(provider_envelope(envelope).is_none());
}
