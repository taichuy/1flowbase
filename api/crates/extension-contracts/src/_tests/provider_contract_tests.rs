use std::collections::{BTreeMap, BTreeSet};

use extension_contracts::provider_contract::{
    message_block_required_capabilities, recovery_receipt_from_details,
    semantic_required_capabilities, CommitLevel, CursorProvenance, ModelDiscoveryMode,
    NativeModelRequestContext, NativePromptBlock, NativePromptCacheControl,
    NativePromptCacheControlType, ProtocolContextEnvelope, ProviderBalanceInfo,
    ProviderBalanceResult, ProviderCanonicalBlockKind, ProviderCompactError,
    ProviderCompactProfile, ProviderCompactResult, ProviderCountTokensCoverage,
    ProviderCountTokensError, ProviderCountTokensFallbackReason, ProviderCountTokensInput,
    ProviderCountTokensResult, ProviderGenerateProjectionError,
    ProviderGenerateTranslationDecision, ProviderInvocationCapability, ProviderInvocationInput,
    ProviderInvocationResult, ProviderInvocationTerminationKind, ProviderInvocationTimingReceipt,
    ProviderInvocationTransportOutcome, ProviderLifecycleAckOutcome, ProviderLogicalSessionState,
    ProviderMessage, ProviderMessageRole, ProviderNativeTransport, ProviderNetworkEgressContext,
    ProviderNetworkEgressMode, ProviderOutputItemPhase, ProviderOutputProtocolFailure,
    ProviderPhysicalTransportState, ProviderProjectionErrorCode, ProviderProjectionFidelity,
    ProviderProjectionLossCode, ProviderProjectionSource, ProviderRecoveryDirective,
    ProviderRecoveryReceipt, ProviderResetCreditOperation, ProviderResetCreditResult,
    ProviderResetCreditRuntimeInput, ProviderRuntimeError, ProviderRuntimeErrorKind,
    ProviderRuntimeLine, ProviderStdioMethod, ProviderStdioRequest, ProviderStdioResponse,
    ProviderStreamEvent, ProviderToolCall, ProviderTransportClosureEvidence,
    ProviderTransportClosureOutcome, ProviderTransportClosureSource, ProviderTransportNoAckReason,
    ProviderTransportSessionAction, ProviderTransportSessionCloseReason,
    ProviderTransportSessionCommand, ProviderTransportSessionDirective,
    ProviderTransportSessionIdentity, ProviderTransportSessionReceipt, ProviderUsage,
    ProviderUsageWindow, ProviderUsageWindowsResult, ProviderWireOperation, RecoveryBudget,
    RecoveryDisposition, RecoveryPolicy, RecoveryReason, RecoveryTransport, SocketIncarnation,
    TransportEpoch, PROVIDER_GENERATE_TRANSLATION_RECEIPT_METADATA_KEY,
    PROVIDER_INVOCATION_TIMING_SCHEMA_VERSION, PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY,
    PROVIDER_RECOVERY_RECEIPT_METADATA_KEY, PROVIDER_TRANSPORT_SESSION_CONTEXT_KEY,
    PROVIDER_TRANSPORT_SESSION_RECEIPT_METADATA_KEY,
};
use serde_json::json;

mod invocation;
mod operations;
mod runtime_output;
mod transport_recovery;

#[test]
fn model_intent_has_one_owner_and_transport_is_explicit() {
    use extension_contracts::{ReasoningIntent, TransportPreference};
    let mut input = ProviderInvocationInput::default();
    input
        .model_parameters
        .insert("reasoning_effort".into(), json!("high"));
    input.model_parameters.insert(
        "responses_transport_policy".into(),
        json!("force_websocket"),
    );
    let external = json!({"mode":"enabled", "effort":"low", "budget_tokens":512});
    ReasoningIntent::project(&mut input.model_parameters, Some(&external)).unwrap();
    TransportPreference::project(&mut input.model_parameters).unwrap();
    assert_eq!(
        input.model_parameters["reasoning"],
        json!({"mode":"enabled", "effort":"high", "budget_tokens":512})
    );
    assert!(!input.model_parameters.contains_key("reasoning_effort"));
    assert!(!input
        .model_parameters
        .contains_key("responses_transport_policy"));
    assert_eq!(
        input.transport_preference().unwrap(),
        TransportPreference::ForceWebsocket
    );
    assert!(serde_json::from_value::<ReasoningIntent>(json!({"budget_tokens":0})).is_err());
    assert!(serde_json::from_value::<ReasoningIntent>(json!({"native":true})).is_err());
}

#[test]
fn model_intent_projection_is_idempotent_and_invalid_input_is_not_consumed() {
    use extension_contracts::{ReasoningIntent, TransportPreference};
    let mut parameters = BTreeMap::from([
        ("reasoning_effort".into(), json!("none")),
        ("use_responses_websocket".into(), json!(false)),
    ]);
    let external = json!({"mode":"enabled", "effort":"high", "budget_tokens":512});
    for _ in 0..2 {
        ReasoningIntent::project(&mut parameters, Some(&external)).unwrap();
        TransportPreference::project(&mut parameters).unwrap();
        assert_eq!(parameters["reasoning"], json!({"mode":"disabled"}));
        assert_eq!(parameters["transport_preference"], "inherit");
    }
    parameters.insert("transport_preference".into(), json!(false));
    parameters.insert("reasoning_effort".into(), json!(123));
    let before = parameters.clone();
    assert!(TransportPreference::project(&mut parameters).is_err());
    assert!(ReasoningIntent::project(&mut parameters, None).is_err());
    assert_eq!(parameters, before);
}

#[test]
fn legacy_effort_and_budget_normalize_before_strict_validation() {
    use extension_contracts::ReasoningIntent;
    for (raw, expected) in [
        (" high ", json!({"effort":"high"})),
        ("  ", json!({})),
        (" none ", json!({"mode":"disabled"})),
    ] {
        let mut p = BTreeMap::from([
            ("reasoning_effort".into(), json!(raw)),
            ("reasoning".into(), json!({"budget_tokens":0})),
        ]);
        ReasoningIntent::project(&mut p, None).unwrap();
        assert_eq!(p.get("reasoning").cloned().unwrap_or(json!({})), expected);
        assert!(!p.contains_key("reasoning_effort"));
    }
    for v in [
        json!({"budget_tokens":-1}),
        json!({"budget_tokens":"0"}),
        json!({"unknown":1}),
        json!({"effort":false}),
    ] {
        let mut p = BTreeMap::from([("reasoning".into(), v)]);
        assert!(ReasoningIntent::project(&mut p, None).is_err());
    }
}
