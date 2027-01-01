use control_plane::{
    application_public_api::{
        native::{
            answer_segments_from_value, answer_segments_value, AnswerProjectionSegment,
            AnswerProjectionSegmentKind, NativeError, NativeRunResult, NativeRunStatus,
            ANSWER_SEGMENTS_KEY,
        },
        run_service::{
            native_result_from_run_stream_state, ApplicationPublishedRunControlRepository,
        },
    },
    orchestration_runtime::{
        debug_artifacts::is_runtime_debug_artifact_preview, debug_stream_events,
        FinalizePublishedRunMissingStreamTerminalCommand, OrchestrationRuntimeService,
    },
    ports::{
        AckRuntimeEventDeliveryInput, ClaimRuntimeEventDeliveriesInput,
        MarkRuntimeEventDeliveryUncertainInput, OrchestrationRuntimeRepository,
        ReleaseRuntimeEventDeliveryInput, RuntimeEventCloseReason, RuntimeEventDeliveryClaim,
        RuntimeEventDurability, RuntimeEventEnvelope, RuntimeEventPayload, RuntimeEventSource,
        RuntimeEventTerminalWriter,
    },
};
use serde_json::{json, Value};
use tracing::warn;

use std::sync::Arc;

mod cold_replay;
test_support_item! { pub(super), [
]
use cold_replay::durable_record_to_runtime_event_envelope;
}
test_support_item! { pub(crate), [
]
use cold_replay::{cold_runtime_event_subscription, durable_round_prefix};
}

use crate::provider_runtime::{ApiProviderRuntime, ApiRuntimeServices};

#[cfg(any(test, feature = "test-support"))]
type DeliveryReadSamples = Arc<std::sync::Mutex<Vec<(bool, usize, usize, usize)>>>;

test_support_item! { pub(crate), [
#[derive(Clone)]
]
struct NativeRunTerminalDependencies {
    published_plan_cache: Option<Arc<dyn control_plane::ports::PublishedPlanCache>>,
    #[cfg(any(test,feature="test-support"))]
    pub(crate) delivery_read_samples: Option<DeliveryReadSamples>,
    #[cfg(any(test,feature="test-support"))]
    pub(crate) delivery_read_attempts: Option<Arc<std::sync::atomic::AtomicUsize>>,
    store: storage_durable_postgres::MainDurableStore,
    runtime_engine: Arc<runtime_core::runtime_engine::RuntimeEngine>,
    provider_runtime: Arc<ApiRuntimeServices>,
    provider_secret_master_key: String,
    model_billing_require_provider_usage: bool,
    provider_transport_store: Arc<dyn control_plane::ports::ProviderTransportStore>,
    runtime_event_stream: Arc<dyn control_plane::ports::RuntimeEventStream>,
}
}

impl NativeRunTerminalDependencies {
    test_support_item! { pub(crate), [
    ]
    fn new(
        store: storage_durable_postgres::MainDurableStore,
        runtime_engine: Arc<runtime_core::runtime_engine::RuntimeEngine>,
        provider_runtime: Arc<ApiRuntimeServices>,
        provider_secret_master_key: String,
        model_billing_require_provider_usage: bool,
        provider_transport_store: Arc<dyn control_plane::ports::ProviderTransportStore>,
        runtime_event_stream: Arc<dyn control_plane::ports::RuntimeEventStream>,
    ) -> Self {
        Self {
            published_plan_cache: None,
            #[cfg(any(test,feature="test-support"))]
            delivery_read_samples: None,
            #[cfg(any(test,feature="test-support"))]
            delivery_read_attempts: None,
            store,
            runtime_engine,
            provider_runtime,
            provider_secret_master_key,
            model_billing_require_provider_usage,
            provider_transport_store,
            runtime_event_stream,
        }
    }
    }

    pub(crate) fn with_published_plan_cache(
        mut self,
        cache: Arc<dyn control_plane::ports::PublishedPlanCache>,
    ) -> Self {
        self.published_plan_cache = Some(cache);
        self
    }

    pub(crate) async fn replay_window(
        &self,
        run_id: uuid::Uuid,
    ) -> anyhow::Result<Option<control_plane::ports::RuntimeEventReplayWindow>> {
        self.store.get_runtime_event_replay_window(run_id).await
    }

    pub(crate) async fn durable_page(
        &self,
        run_id: uuid::Uuid,
        after: i64,
        through: i64,
        limit: usize,
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>> {
        self.store
            .list_runtime_event_durable_page(run_id, after, Some(through), limit)
            .await
    }

    pub(crate) async fn callback_waiting_boundary(
        &self,
        run_id: uuid::Uuid,
        callback_task_id: uuid::Uuid,
    ) -> anyhow::Result<Option<control_plane::ports::RuntimeCallbackWaitingBoundary>> {
        self.store
            .get_original_callback_waiting_boundary(run_id, callback_task_id)
            .await
    }

    pub(crate) async fn callback_round_page(
        &self,
        run_id: uuid::Uuid,
        after: i64,
        through: Option<i64>,
        limit: usize,
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>> {
        self.store
            .list_runtime_event_durable_page(run_id, after, through, limit)
            .await
    }

    pub(crate) async fn claim_runtime_event_deliveries(
        &self,
        flow_run_id: uuid::Uuid,
        scope: control_plane::ports::RuntimeEventDeliveryScope,
        include_membership: bool,
    ) -> anyhow::Result<control_plane::ports::RuntimeEventDeliveryBatch> {
        #[cfg(any(test, feature = "test-support"))]
        self.observe_delivery_read_attempt();
        let batch = self
            .store
            .claim_runtime_event_deliveries(&ClaimRuntimeEventDeliveriesInput {
                include_membership,
                flow_run_id,
                scope,
                limit: 128,
                lease_seconds: 30,
            })
            .await?;
        #[cfg(any(test, feature = "test-support"))]
        self.observe_delivery_read(&batch);
        Ok(batch)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn observe_delivery_read_attempt(&self) {
        if let Some(counter) = &self.delivery_read_attempts {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn observe_delivery_read(&self, batch: &control_plane::ports::RuntimeEventDeliveryBatch) {
        if let Some(samples) = &self.delivery_read_samples {
            let bytes = batch
                .events
                .iter()
                .map(|event| {
                    serde_json::to_vec(&event.payload)
                        .expect("proof observation payload must serialize")
                        .len()
                })
                .sum();
            samples
                .lock()
                .expect("proof observation lock must remain valid")
                .push((
                    batch.closed_proof.is_some(),
                    batch.events.len(),
                    batch.claims.len(),
                    bytes,
                ));
        }
    }

    pub(crate) async fn ack_runtime_event_delivery(
        &self,
        delivery: &RuntimeEventDeliveryClaim,
    ) -> anyhow::Result<()> {
        self.store
            .ack_runtime_event_delivery(&AckRuntimeEventDeliveryInput {
                event_id: delivery.event.id,
                claim_token: delivery.claim_token,
                expected_generation: delivery.generation,
                acknowledged_at: time::OffsetDateTime::now_utc(),
            })
            .await?;
        Ok(())
    }

    pub(crate) async fn release_runtime_event_delivery(
        &self,
        delivery: &RuntimeEventDeliveryClaim,
    ) -> anyhow::Result<()> {
        self.store
            .release_runtime_event_delivery(&ReleaseRuntimeEventDeliveryInput {
                event_id: delivery.event.id,
                claim_token: delivery.claim_token,
                expected_generation: delivery.generation,
            })
            .await?;
        Ok(())
    }

    pub(crate) async fn mark_runtime_event_delivery_uncertain(
        &self,
        delivery: &RuntimeEventDeliveryClaim,
    ) -> anyhow::Result<()> {
        self.store
            .mark_runtime_event_delivery_uncertain(&MarkRuntimeEventDeliveryUncertainInput {
                event_id: delivery.event.id,
                claim_token: delivery.claim_token,
                expected_generation: delivery.generation,
                marked_at: time::OffsetDateTime::now_utc(),
            })
            .await?;
        Ok(())
    }
}

test_support_item! { pub(crate), [#[derive(Debug, Clone, Copy, PartialEq, Eq)]]
enum TerminalAnswerDeltaKind {
    Reasoning,
    Text,
}
}

test_support_item! { pub(crate), [#[derive(Debug, Clone, PartialEq, Eq)]]
struct TerminalAnswerDelta {
    pub kind: TerminalAnswerDeltaKind,
    pub text: String,
}
}

test_support_item! { pub(crate), [
/// A public terminal may only be projected from a durable run snapshot. A load
/// failure is therefore a barrier failure, not permission to reuse the stale
/// pre-execution snapshot.
]
async fn load_durable_native_run_for_terminal_projection_with_dependencies(
    dependencies: &NativeRunTerminalDependencies,
    initial_run: &NativeRunResult,
) -> anyhow::Result<NativeRunResult> {
    load_latest_native_run_strict_with_dependencies(dependencies, initial_run).await
}
}

test_support_item! { pub(crate), [
]
fn durable_native_run_matches_terminal(run: &NativeRunResult, event_type: &str) -> bool {
    matches!(
        (run.status, event_type),
        (NativeRunStatus::Succeeded, "flow_finished")
            | (NativeRunStatus::Incomplete, "flow_incomplete")
            | (NativeRunStatus::Failed, "flow_failed")
            | (NativeRunStatus::Cancelled, "flow_cancelled")
            | (
                NativeRunStatus::Waiting,
                "waiting_human" | "waiting_callback"
            )
    )
}
}

pub(super) fn unverified_stream_error() -> NativeError {
    NativeError {
        code: "runtime_terminal_unavailable".into(),
        message: "The stream ended without a verified run outcome".into(),
        details: json!({}),
    }
}

// The execution owner must release both forwarding and persistence subscribers.
// A live signal is neither a new durable fact nor evidence of a successful commit.
pub(super) async fn close_failed_stream_generation(
    writer: &dyn RuntimeEventTerminalWriter,
    run_id: uuid::Uuid,
    winner: Option<&NativeRunResult>,
) {
    let mut terminal = winner
        .and_then(terminal_payload_from_native_run)
        .unwrap_or_else(|| {
            debug_stream_events::flow_failed(run_id, json!(unverified_stream_error()))
        });
    terminal.persist_required = false;
    terminal.durability = RuntimeEventDurability::Ephemeral;
    if writer
        .append_terminal_if_missing_and_close(terminal)
        .await
        .is_err()
    {
        // Never look up a writer by run ID here: a callback may already own it.
        warn!(flow_run_id = %run_id, "failed to publish stream terminal; closing generation");
        if writer
            .close_generation(RuntimeEventCloseReason::Failed)
            .await
            .is_err()
        {
            warn!(flow_run_id = %run_id, "failed to close runtime stream generation");
        }
    }
}

test_support_item! { pub(super), [
]
async fn recover_failed_stream_start(
    dependencies: &NativeRunTerminalDependencies,
    initial_run: &NativeRunResult,
    writer: &dyn RuntimeEventTerminalWriter,
) {
    let winner = match recover_missing_stream_terminal_winner_with_dependencies(
        dependencies,
        initial_run,
    )
    .await
    {
        Ok(run) => Some(run),
        Err(_) => {
            warn!(
                flow_run_id = %initial_run.id,
                application_id = %initial_run.application_id,
                "failed to recover the durable winner after streaming execution ended"
            );
            None
        }
    };
    close_failed_stream_generation(writer, initial_run.id, winner.as_ref()).await;
}
}

test_support_item! { pub(crate), [
/// Resolves a confirmed producer EOF to the durable winner before an API adapter projects it.
/// Callers must use this only after execution has ended or a runtime stream closed without a
/// terminal event; transport failures and client disconnects are not EOF evidence.
]
async fn recover_missing_stream_terminal_winner_with_dependencies(
    dependencies: &NativeRunTerminalDependencies,
    initial_run: &NativeRunResult,
) -> anyhow::Result<NativeRunResult> {
    let current =
        load_latest_native_run_strict_with_dependencies(dependencies, initial_run).await?;
    if !matches!(
        current.status,
        NativeRunStatus::Queued | NativeRunStatus::Running
    ) {
        return Ok(current);
    }

    // Resolve only the durable CAS here. Publishing by run ID could close a
    // replacement generation. Start owns its captured writer; EOF readers
    // project the freshly loaded snapshot directly.
    let mut recovery_service = OrchestrationRuntimeService::new(
        dependencies.store.clone(),
        ApiProviderRuntime::new(dependencies.provider_runtime.clone()),
        dependencies.runtime_engine.clone(),
        dependencies.provider_secret_master_key.clone(),
        dependencies.provider_transport_store.clone(),
        dependencies.model_billing_require_provider_usage,
    );
    if let Some(cache) = &dependencies.published_plan_cache {
        recovery_service = recovery_service.with_published_plan_cache(cache.clone());
    }
    let recovery_result = recovery_service
        .finalize_published_run_missing_stream_terminal(
            FinalizePublishedRunMissingStreamTerminalCommand {
                application_id: initial_run.application_id,
                flow_run_id: initial_run.id,
            },
        )
        .await;

    // A concurrent commit can win even if this recovery attempt failed.
    let winner = load_latest_native_run_strict_with_dependencies(dependencies, initial_run).await?;
    if !matches!(
        winner.status,
        NativeRunStatus::Queued | NativeRunStatus::Running
    ) {
        if recovery_result.is_err() {
            warn!(
                flow_run_id = %initial_run.id,
                application_id = %initial_run.application_id,
                "published stream EOF recovery failed but a durable winner exists"
            );
        }
        return Ok(winner);
    }

    match recovery_result {
        Ok(_) => Err(anyhow::anyhow!(
            "published stream EOF recovery returned a nonterminal durable winner"
        )),
        Err(error) => Err(error),
    }
}
}

async fn load_latest_native_run_strict_with_dependencies(
    dependencies: &NativeRunTerminalDependencies,
    initial_run: &NativeRunResult,
) -> anyhow::Result<NativeRunResult> {
    let stream_state = dependencies
        .store
        .get_published_run_stream_state(initial_run.application_id, initial_run.id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("published run stream state not found"))?;
    Ok(native_result_from_run_stream_state(
        initial_run,
        &stream_state,
    ))
}

test_support_item! { pub(crate), [
]
fn terminal_runtime_event_from_native_run(
    run: &NativeRunResult,
) -> Option<RuntimeEventEnvelope> {
    let payload = terminal_payload_from_native_run(run)?;
    Some(RuntimeEventEnvelope::new(run.id, 0, payload))
}
}

fn terminal_payload_from_native_run(run: &NativeRunResult) -> Option<RuntimeEventPayload> {
    Some(match run.status {
        NativeRunStatus::Succeeded => {
            debug_stream_events::flow_finished(run.id, terminal_output_payload(run))
        }
        NativeRunStatus::Incomplete => {
            debug_stream_events::flow_incomplete(run.id, terminal_output_payload(run))
        }
        NativeRunStatus::Failed => {
            debug_stream_events::flow_failed(run.id, terminal_error_payload(run))
        }
        NativeRunStatus::Cancelled => debug_stream_events::flow_cancelled(run.id),
        NativeRunStatus::Waiting => waiting_terminal_payload(run),
        NativeRunStatus::Created | NativeRunStatus::Queued | NativeRunStatus::Running => {
            return None;
        }
    })
}

test_support_item! { pub(crate), [
]
fn durable_canonical_partial_runtime_events_from_native_run(
    run: &NativeRunResult,
) -> Vec<RuntimeEventEnvelope> {
    if !matches!(
        run.status,
        NativeRunStatus::Incomplete
            | NativeRunStatus::Failed
            | NativeRunStatus::Cancelled
            | NativeRunStatus::Waiting
    ) {
        return Vec::new();
    }
    terminal_answer_deltas_from_payload(&terminal_output_payload(run))
        .into_iter()
        .enumerate()
        .map(|(index, delta)| {
            let payload = match delta.kind {
                TerminalAnswerDeltaKind::Reasoning => debug_stream_events::answer_reasoning_delta(
                    "assistant",
                    delta.text,
                    index,
                    None,
                    None,
                    None,
                ),
                TerminalAnswerDeltaKind::Text => debug_stream_events::answer_text_delta(
                    "assistant",
                    delta.text,
                    index,
                    None,
                    None,
                    None,
                ),
            };
            RuntimeEventEnvelope::new(run.id, index as i64 + 1, payload)
        })
        .collect()
}
}

fn terminal_output_payload(run: &NativeRunResult) -> Value {
    let mut payload = json!({
        "answer": run.answer,
        "tool_calls": run.tool_calls,
        "usage": run.usage,
    });
    if let (Some(output), Some(answer_segments)) = (
        payload.as_object_mut(),
        run.answer_segments
            .as_deref()
            .and_then(answer_segments_value),
    ) {
        output.insert(ANSWER_SEGMENTS_KEY.to_string(), answer_segments);
    }
    payload
}

fn terminal_error_payload(run: &NativeRunResult) -> Value {
    run.error
        .as_ref()
        .and_then(|error| serde_json::to_value(error).ok())
        .unwrap_or_else(|| json!({ "message": "published run failed" }))
}

fn waiting_terminal_payload(run: &NativeRunResult) -> RuntimeEventPayload {
    let Some(action) = run.required_action.as_ref() else {
        return RuntimeEventPayload {
            event_type: "waiting_human".to_string(),
            source: RuntimeEventSource::Runtime,
            durability: RuntimeEventDurability::DurableRequired,
            persist_required: true,
            trace_visible: true,
            payload: json!({
                "type": "waiting_human",
                "run_id": run.id,
                "status": "waiting_human",
            }),
        };
    };
    let Some(callback_task_id) = action
        .payload
        .get("callback_task_id")
        .cloned()
        .filter(|value| !value.is_null())
    else {
        return RuntimeEventPayload {
            event_type: "waiting_human".to_string(),
            source: RuntimeEventSource::Runtime,
            durability: RuntimeEventDurability::DurableRequired,
            persist_required: true,
            trace_visible: true,
            payload: json!({
                "type": "waiting_human",
                "run_id": run.id,
                "status": "waiting_human",
                "required_action": action,
            }),
        };
    };
    let callback_kind = action
        .payload
        .get("callback_kind")
        .cloned()
        .unwrap_or(Value::Null);
    RuntimeEventPayload {
        event_type: "waiting_callback".to_string(),
        source: RuntimeEventSource::Runtime,
        durability: RuntimeEventDurability::DurableRequired,
        persist_required: true,
        trace_visible: true,
        payload: json!({
            "type": "waiting_callback",
            "run_id": run.id,
            "status": "waiting_callback",
            "callback_task_id": callback_task_id,
            "callback_kind": callback_kind,
            "node_run_id": action
                .payload
                .get("node_run_id")
                .cloned()
                .unwrap_or(Value::Null),
            "required_action": action,
        }),
    }
}

pub(crate) fn terminal_answer_deltas_from_payload(payload: &Value) -> Vec<TerminalAnswerDelta> {
    let structured_deltas = terminal_answer_segments_from_payload(payload)
        .into_iter()
        .map(terminal_answer_delta_from_segment)
        .collect::<Vec<_>>();
    if !structured_deltas.is_empty() {
        return structured_deltas;
    }

    terminal_answer_text_from_payload(payload)
        .as_deref()
        .map(split_terminal_answer_deltas)
        .unwrap_or_default()
}

fn terminal_answer_segments_from_payload(payload: &Value) -> Vec<AnswerProjectionSegment> {
    payload
        .get("output")
        .and_then(|output| output.get(ANSWER_SEGMENTS_KEY))
        .map(answer_segments_from_value)
        .filter(|segments| !segments.is_empty())
        .or_else(|| {
            payload
                .get(ANSWER_SEGMENTS_KEY)
                .map(answer_segments_from_value)
                .filter(|segments| !segments.is_empty())
        })
        .unwrap_or_default()
}

fn terminal_answer_delta_from_segment(segment: AnswerProjectionSegment) -> TerminalAnswerDelta {
    TerminalAnswerDelta {
        kind: match segment.kind {
            AnswerProjectionSegmentKind::Reasoning => TerminalAnswerDeltaKind::Reasoning,
            AnswerProjectionSegmentKind::Message => TerminalAnswerDeltaKind::Text,
        },
        text: segment.text,
    }
}

pub(crate) fn terminal_answer_text_from_payload(payload: &Value) -> Option<String> {
    payload
        .get("output")
        .and_then(|output| output.get("answer"))
        .and_then(|value| terminal_answer_text_from_value(value, 0))
        .or_else(|| {
            payload
                .get("answer")
                .and_then(|value| terminal_answer_text_from_value(value, 0))
        })
        .or_else(|| {
            payload
                .get("output")
                .and_then(|value| terminal_answer_text_from_value(value, 0))
        })
}

pub(crate) fn split_terminal_answer_deltas(answer: &str) -> Vec<TerminalAnswerDelta> {
    let mut remaining = answer;
    let mut inside_think = false;
    let mut deltas = Vec::new();

    while !remaining.is_empty() {
        let tag = if inside_think { "</think>" } else { "<think>" };
        let Some(tag_index) = remaining.find(tag) else {
            push_terminal_answer_delta(&mut deltas, inside_think, remaining);
            break;
        };

        push_terminal_answer_delta(&mut deltas, inside_think, &remaining[..tag_index]);
        remaining = &remaining[tag_index + tag.len()..];
        inside_think = !inside_think;
    }

    deltas
}

fn push_terminal_answer_delta(deltas: &mut Vec<TerminalAnswerDelta>, reasoning: bool, text: &str) {
    if text.is_empty() {
        return;
    }
    deltas.push(TerminalAnswerDelta {
        kind: if reasoning {
            TerminalAnswerDeltaKind::Reasoning
        } else {
            TerminalAnswerDeltaKind::Text
        },
        text: text.to_string(),
    });
}

fn terminal_answer_text_from_value(value: &Value, depth: usize) -> Option<String> {
    if depth > 8 {
        return None;
    }
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Object(object) => {
            if is_runtime_debug_artifact_preview(value) {
                let decoded = decode_runtime_debug_artifact_preview(value)?;
                return terminal_answer_text_from_value(&decoded, depth + 1);
            }
            object
                .get("answer")
                .and_then(|value| terminal_answer_text_from_value(value, depth + 1))
                .or_else(|| {
                    object
                        .get("text")
                        .and_then(|value| terminal_answer_text_from_value(value, depth + 1))
                })
                .or_else(|| {
                    object
                        .get("output")
                        .and_then(|value| terminal_answer_text_from_value(value, depth + 1))
                })
        }
        _ => None,
    }
}

fn decode_runtime_debug_artifact_preview(payload: &Value) -> Option<Value> {
    if !is_runtime_debug_artifact_preview(payload) {
        return None;
    }
    let preview = payload.get("preview").and_then(Value::as_str)?;
    serde_json::from_str(preview).ok().or_else(|| {
        let is_truncated = payload
            .get("is_truncated")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        (!is_truncated && !preview.is_empty()).then(|| Value::String(preview.to_string()))
    })
}

#[doc(hidden)]
#[cfg(any(test, feature = "test-support"))]
impl NativeRunTerminalDependencies {
    pub fn set_delivery_read_samples_for_test_support(
        &mut self,
        samples: Option<DeliveryReadSamples>,
    ) {
        self.delivery_read_samples = samples;
    }
    pub fn set_delivery_read_attempts_for_test_support(
        &mut self,
        attempts: Option<Arc<std::sync::atomic::AtomicUsize>>,
    ) {
        self.delivery_read_attempts = attempts;
    }
}

#[cfg(test)]
mod tests {
    use control_plane::application_public_api::native::{
        NativeRequiredAction, NativeRunResult, NativeRunStatus,
    };
    use serde_json::json;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::{
        durable_canonical_partial_runtime_events_from_native_run,
        durable_native_run_matches_terminal, split_terminal_answer_deltas,
        terminal_answer_deltas_from_payload, terminal_runtime_event_from_native_run,
        TerminalAnswerDeltaKind,
    };

    fn native_run(status: NativeRunStatus) -> NativeRunResult {
        NativeRunResult {
            id: Uuid::from_u128(0x11111111111111111111111111111111),
            application_id: Uuid::from_u128(0x22222222222222222222222222222222),
            api_key_id: Uuid::from_u128(0x33333333333333333333333333333333),
            publication_version_id: Uuid::from_u128(0x44444444444444444444444444444444),
            status,
            node_input_payload: json!({}),
            metadata: json!({}),
            answer: Some("done".to_string()),
            answer_segments: None,
            required_action: None,
            tool_calls: None,
            usage: None,
            error: None,
            operation_terminal: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn terminal_fallback_maps_succeeded_native_run_to_flow_finished() {
        let event = terminal_runtime_event_from_native_run(&native_run(NativeRunStatus::Succeeded))
            .expect("succeeded run should synthesize a terminal runtime event");

        assert_eq!(event.event_type, "flow_finished");
        assert_eq!(event.payload["output"]["answer"], json!("done"));
    }

    #[test]
    fn d1_ac_007_terminal_fallback_maps_incomplete_native_run_to_flow_incomplete() {
        let event =
            terminal_runtime_event_from_native_run(&native_run(NativeRunStatus::Incomplete))
                .expect("incomplete run should synthesize a terminal runtime event");

        assert_eq!(event.event_type, "flow_incomplete");
        assert_eq!(event.payload["status"], json!("incomplete"));
        assert_ne!(event.event_type, "flow_finished");
    }

    #[test]
    fn terminal_fallback_ignores_non_terminal_native_run() {
        assert!(
            terminal_runtime_event_from_native_run(&native_run(NativeRunStatus::Running)).is_none()
        );
    }

    #[test]
    fn success_terminal_requires_a_matching_durable_success_status() {
        assert!(durable_native_run_matches_terminal(
            &native_run(NativeRunStatus::Succeeded),
            "flow_finished"
        ));
        assert!(!durable_native_run_matches_terminal(
            &native_run(NativeRunStatus::Running),
            "flow_finished"
        ));
        assert!(!durable_native_run_matches_terminal(
            &native_run(NativeRunStatus::Failed),
            "flow_finished"
        ));
    }

    #[test]
    fn terminal_fallback_maps_waiting_native_run_to_callback_event() {
        let mut run = native_run(NativeRunStatus::Waiting);
        run.required_action = Some(NativeRequiredAction {
            action_type: "submit_tool_outputs".to_string(),
            payload: json!({
                "callback_task_id": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
                "callback_kind": "llm_tool_calls",
                "node_run_id": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
                "tool_calls": [{"id": "call_read", "name": "Read"}],
            }),
        });
        run.tool_calls = Some(json!([{"id": "call_read", "name": "Read"}]));

        let event = terminal_runtime_event_from_native_run(&run)
            .expect("waiting run should synthesize required-action terminal event");

        assert_eq!(event.event_type, "waiting_callback");
        assert_eq!(event.payload["callback_kind"], json!("llm_tool_calls"));
        assert_eq!(
            event.payload["required_action"]["payload"]["tool_calls"][0]["name"],
            json!("Read")
        );
    }

    #[test]
    fn terminal_fallback_maps_waiting_without_callback_to_human_terminal() {
        let event = terminal_runtime_event_from_native_run(&native_run(NativeRunStatus::Waiting))
            .expect("waiting human run should synthesize a terminal event");

        assert_eq!(event.event_type, "waiting_human");
        assert_eq!(event.payload["status"], json!("waiting_human"));
    }

    #[test]
    fn non_success_terminals_recover_canonical_partial_before_honest_terminal() {
        for status in [
            NativeRunStatus::Incomplete,
            NativeRunStatus::Failed,
            NativeRunStatus::Cancelled,
            NativeRunStatus::Waiting,
        ] {
            let events =
                durable_canonical_partial_runtime_events_from_native_run(&native_run(status));
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].event_type, "text_delta");
            assert_eq!(events[0].payload["text"], json!("done"));
            assert_eq!(events[0].payload["presentation"]["kind"], json!("answer"));
        }
    }

    #[test]
    fn succeeded_terminal_never_recovers_answer_content_from_durable_snapshot() {
        assert!(
            durable_canonical_partial_runtime_events_from_native_run(&native_run(
                NativeRunStatus::Succeeded
            ))
            .is_empty()
        );
    }

    #[test]
    fn split_terminal_answer_deltas_recovers_native_reasoning_and_text() {
        let deltas = split_terminal_answer_deltas("开头<think>先分析</think>\n最终回答");

        assert_eq!(deltas.len(), 3);
        assert_eq!(deltas[0].kind, TerminalAnswerDeltaKind::Text);
        assert_eq!(deltas[0].text, "开头");
        assert_eq!(deltas[1].kind, TerminalAnswerDeltaKind::Reasoning);
        assert_eq!(deltas[1].text, "先分析");
        assert_eq!(deltas[2].kind, TerminalAnswerDeltaKind::Text);
        assert_eq!(deltas[2].text, "\n最终回答");
    }

    #[test]
    fn terminal_answer_deltas_decode_runtime_artifact_preview_string() {
        let deltas = terminal_answer_deltas_from_payload(&json!({
            "answer": {
                "__runtime_debug_artifact": true,
                "artifact_ref": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
                "is_truncated": false,
                "preview": "\"最终回答\""
            }
        }));

        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].kind, TerminalAnswerDeltaKind::Text);
        assert_eq!(deltas[0].text, "最终回答");
    }

    #[test]
    fn terminal_answer_deltas_decode_runtime_artifact_preview_object_answer() {
        let deltas = terminal_answer_deltas_from_payload(&json!({
            "output": {
                "answer": {
                    "__runtime_debug_artifact": true,
                    "artifact_ref": "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb",
                    "is_truncated": false,
                    "preview": "{\"answer\":\"最终回答\"}"
                }
            }
        }));

        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].kind, TerminalAnswerDeltaKind::Text);
        assert_eq!(deltas[0].text, "最终回答");
    }

    #[test]
    fn terminal_answer_deltas_prefer_structured_answer_segments() {
        let deltas = terminal_answer_deltas_from_payload(&json!({
            "output": {
                "answer": "<think>旧思考</think>旧回答",
                "answer_segments": [
                    { "kind": "reasoning", "text": "结构化思考" },
                    { "kind": "message", "text": "结构化回答" }
                ]
            }
        }));

        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].kind, TerminalAnswerDeltaKind::Reasoning);
        assert_eq!(deltas[0].text, "结构化思考");
        assert_eq!(deltas[1].kind, TerminalAnswerDeltaKind::Text);
        assert_eq!(deltas[1].text, "结构化回答");
    }
}
