use super::*;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct DebugVariableCacheKey {
    pub node_id: String,
    pub variable_key: String,
}

#[derive(Debug, Clone)]
pub struct DebugVariableCacheEntry {
    pub node_id: String,
    pub variable_key: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct UpsertDebugVariableCacheEntryInput {
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub draft_id: Uuid,
    pub actor_user_id: Uuid,
    pub node_id: String,
    pub variable_key: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct DeleteDebugVariableCacheEntriesInput {
    pub application_id: Uuid,
    pub draft_id: Uuid,
    pub actor_user_id: Uuid,
    pub keys: Option<Vec<DebugVariableCacheKey>>,
}

#[derive(Debug, Clone)]
pub struct CreateRuntimeDebugArtifactInput {
    pub artifact_id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Option<Uuid>,
    pub node_run_id: Option<Uuid>,
    pub run_event_id: Option<Uuid>,
    pub artifact_kind: String,
    pub content_type: String,
    pub original_size_bytes: i64,
    pub preview_size_bytes: i64,
    pub storage_id: Uuid,
    pub storage_ref: String,
    pub retention_state: String,
}

#[derive(Debug, Clone)]
pub struct GetRuntimeDebugArtifactInput {
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub artifact_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct AppendRuntimeSpanInput {
    pub flow_run_id: Uuid,
    pub node_run_id: Option<Uuid>,
    pub parent_span_id: Option<Uuid>,
    pub kind: domain::RuntimeSpanKind,
    pub name: String,
    pub status: domain::RuntimeSpanStatus,
    pub capability_id: Option<String>,
    pub input_ref: Option<String>,
    pub output_ref: Option<String>,
    pub error_payload: Option<serde_json::Value>,
    pub metadata: serde_json::Value,
    pub started_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct AppendRuntimeEventInput {
    pub flow_run_id: Uuid,
    pub node_run_id: Option<Uuid>,
    pub span_id: Option<Uuid>,
    pub parent_span_id: Option<Uuid>,
    pub event_type: String,
    pub layer: domain::RuntimeEventLayer,
    pub source: domain::RuntimeEventSource,
    pub trust_level: domain::RuntimeTrustLevel,
    pub item_id: Option<Uuid>,
    pub ledger_ref: Option<String>,
    pub payload: serde_json::Value,
    pub visibility: domain::RuntimeEventVisibility,
    pub durability: domain::RuntimeEventDurability,
}

#[derive(Debug, Clone)]
pub struct AppendRuntimeItemInput {
    pub flow_run_id: Uuid,
    pub span_id: Option<Uuid>,
    pub kind: domain::RuntimeItemKind,
    pub status: domain::RuntimeItemStatus,
    pub source_event_id: Option<Uuid>,
    pub input_ref: Option<String>,
    pub output_ref: Option<String>,
    pub usage_ledger_id: Option<Uuid>,
    pub trust_level: domain::RuntimeTrustLevel,
}

#[derive(Debug, Clone)]
pub struct AppendContextProjectionInput {
    pub flow_run_id: Uuid,
    pub node_run_id: Option<Uuid>,
    pub llm_turn_span_id: Option<Uuid>,
    pub projection_kind: String,
    pub merge_stage_ref: Option<String>,
    pub source_transcript_ref: Option<String>,
    pub source_item_refs: serde_json::Value,
    pub compaction_event_id: Option<Uuid>,
    pub summary_version: Option<String>,
    pub model_input_ref: String,
    pub model_input_hash: String,
    pub compacted_summary_ref: Option<String>,
    pub previous_projection_id: Option<Uuid>,
    pub token_estimate: Option<i64>,
    pub provider_continuation_metadata: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct PutCanonicalRuntimeContentInput {
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub content: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct AppendContextVersionInput {
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub parent_context_version_id: Option<Uuid>,
    pub sequence: i64,
    pub transition_kind: domain::ContextTransitionKind,
    pub transition_actor: domain::ContextTransitionActor,
    pub declared_compaction_provenance: Option<serde_json::Value>,
    pub actual_content_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct BindInvocationContextInput {
    pub invocation_span_id: Uuid,
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub context_version_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct AppendProviderInvocationContextInput {
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub invocation_span_id: Uuid,
    pub actual_context: serde_json::Value,
    pub context_epoch: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct AppendRecoveryHistoryInput {
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub node_run_id: Option<Uuid>,
    pub sequence: i64,
    pub state_code: domain::RecoveryStateCode,
    pub coordinate: domain::RecoveryCoordinate,
    pub context_version_id: Uuid,
    pub recovery_content_id: Option<Uuid>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyRuntimeShadowExecution {
    Preview,
    Apply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyRuntimeShadowSourceKind {
    CheckpointContext,
    CallbackRequest,
    CallbackResponse,
    RunEventHistory,
}

impl LegacyRuntimeShadowSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CheckpointContext => "checkpoint_context",
            Self::CallbackRequest => "callback_request",
            Self::CallbackResponse => "callback_response",
            Self::RunEventHistory => "run_event_history",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LegacyRuntimeShadowCursor {
    pub source_kind: LegacyRuntimeShadowSourceKind,
    pub created_at: OffsetDateTime,
    pub source_row_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct ConvertLegacyRuntimeShadowBatchInput {
    pub application_id: Option<Uuid>,
    pub flow_run_id: Option<Uuid>,
    pub after: Option<LegacyRuntimeShadowCursor>,
    pub limit: usize,
    pub lock_budget_ms: u32,
    pub execution: LegacyRuntimeShadowExecution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyRuntimeRunClassification {
    Pending,
    Terminal,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LegacyRuntimeShadowStatistics {
    pub source_kind: LegacyRuntimeShadowSourceKind,
    pub source_table: String,
    pub source_column: String,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub run_classification: LegacyRuntimeRunClassification,
    pub scanned_rows: u64,
    pub shadowed_rows: u64,
    pub already_shadowed_rows: u64,
    pub difference_rows: u64,
    pub source_bytes: u64,
    pub canonical_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LegacyRuntimeShadowDifference {
    pub source_kind: LegacyRuntimeShadowSourceKind,
    pub source_table: String,
    pub source_column: String,
    pub source_row_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub reason: String,
    pub source_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertLegacyRuntimeShadowBatchResult {
    pub next: Option<LegacyRuntimeShadowCursor>,
    pub has_more: bool,
    pub statistics: Vec<LegacyRuntimeShadowStatistics>,
    pub differences: Vec<LegacyRuntimeShadowDifference>,
}

#[derive(Debug, Clone)]
pub struct RollbackLegacyRuntimeShadowInput {
    pub application_id: Uuid,
    pub flow_run_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackLegacyRuntimeShadowResult {
    pub deleted_shadow_rows: u64,
    pub deleted_context_versions: u64,
    pub deleted_canonical_contents: u64,
    pub retained_shared_canonical_contents: u64,
}

#[derive(Debug, Clone)]
pub struct RuntimeContextContentVersion {
    pub context_version_id: Uuid,
    pub sequence: i64,
    pub content: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct PersistWaitingCallbackTaskInput {
    pub id: Uuid,
    pub callback_kind: String,
    pub request_payload: serde_json::Value,
    pub external_ref_payload: Option<serde_json::Value>,
}

#[derive(Debug, Clone)]
pub enum PersistWaitingKind {
    Human,
    Callback(PersistWaitingCallbackTaskInput),
}

#[derive(Debug, Clone)]
pub struct PersistWaitingStateInput {
    pub checkpoint_id: Uuid,
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub node_run_id: Uuid,
    pub expected_status: domain::FlowRunStatus,
    pub output_payload: serde_json::Value,
    pub checkpoint_status: String,
    pub checkpoint_reason: String,
    pub locator_payload: serde_json::Value,
    pub variable_snapshot: serde_json::Value,
    pub checkpoint_external_ref_payload: Option<serde_json::Value>,
    pub context_content: serde_json::Value,
    pub parent_context_version_id: Option<Uuid>,
    pub context_transition_kind: domain::ContextTransitionKind,
    pub recovery_idempotency_key: String,
    pub resume_claim_id: Option<Uuid>,
    pub resume_claim_token: Option<Uuid>,
    pub waiting_event: AppendRuntimeEventInput,
    /// Canonical tool events that become client-executable only after this
    /// transaction commits. Their payload remains owned by `runtime_events`.
    pub tool_delivery_events: Vec<AppendRuntimeEventInput>,
    pub kind: PersistWaitingKind,
}

/// Successful commit receipt, captured and decoded in the waiting transaction.
/// This is that handoff snapshot, not a promise that no later cancellation exists.
#[derive(Debug, Clone)]
pub struct PersistedWaitingState {
    pub flow_run: domain::FlowRunRecord,
    pub checkpoint: domain::CheckpointRecord,
    pub callback_task: Option<domain::CallbackTaskRecord>,
    pub waiting_event: domain::RuntimeEventRecord,
    pub tool_delivery_events: Vec<domain::RuntimeEventRecord>,
    pub recovery_history: domain::RecoveryHistoryRecord,
}

/// Immutable execution identity, independent of local stream cursors and delivery ACKs.
/// Missing attach/legacy identity is explicit and never grants whole-run ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeEventDeliveryScope {
    Start,
    Resume { callback_task_id: Uuid },
    Unresolved,
}

/// Append-only original business stop, never an asynchronous diagnostic copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeEventDeliveryBoundary {
    pub recovery_id: Uuid,
    pub recovery_sequence: i64,
    pub event_sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeCallbackWaitingBoundary {
    pub original: RuntimeEventDeliveryBoundary,
    pub next: Option<RuntimeEventDeliveryBoundary>,
}

/// Different authoritative stop facts keep their original identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeEventDeliveryUpperBoundary {
    Recovery(RuntimeEventDeliveryBoundary),
    SuccessfulTerminal { event_id: Uuid, event_sequence: i64 },
}

impl RuntimeEventDeliveryUpperBoundary {
    pub fn event_sequence(self) -> i64 {
        match self {
            Self::Recovery(boundary) => boundary.event_sequence,
            Self::SuccessfulTerminal { event_sequence, .. } => event_sequence,
        }
    }
    pub fn recovery(self) -> Option<RuntimeEventDeliveryBoundary> {
        match self {
            Self::Recovery(boundary) => Some(boundary),
            _ => None,
        }
    }
}

/// Complete membership is immutable only after the original upper business stop
/// and all its tool facts are visible in the same SQL snapshot. Open is not empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeEventDeliveryClosedProof {
    pub flow_run_id: Uuid,
    pub scope: RuntimeEventDeliveryScope,
    pub lower_sequence: i64,
    pub lower_recovery_sequence: i64,
    pub upper: RuntimeEventDeliveryUpperBoundary,
}

/// `events` contains full proof facts only when requested, including acked/uncertain
/// exact replay facts. Claims are returned independently of the proof-facts branch.
#[derive(Debug, Clone)]
pub struct RuntimeEventDeliveryBatch {
    pub closed_proof: Option<RuntimeEventDeliveryClosedProof>,
    pub claims: Vec<RuntimeEventDeliveryClaim>,
    pub events: Vec<domain::RuntimeEventRecord>,
}

#[derive(Debug, Clone)]
pub struct ClaimRuntimeEventDeliveriesInput {
    pub flow_run_id: Uuid,
    pub scope: RuntimeEventDeliveryScope,
    /// False only after this response retained a complete ClosedProof + membership.
    /// SQL still resolves and applies the original scope on every claim.
    pub include_membership: bool,
    pub limit: usize,
    pub lease_seconds: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeEventDeliveryClaim {
    pub event: domain::RuntimeEventRecord,
    pub claim_token: Uuid,
    pub generation: i64,
    pub lease_expires_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct AckRuntimeEventDeliveryInput {
    pub event_id: Uuid,
    pub claim_token: Uuid,
    pub expected_generation: i64,
    pub acknowledged_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct ReleaseRuntimeEventDeliveryInput {
    pub event_id: Uuid,
    pub claim_token: Uuid,
    pub expected_generation: i64,
}

/// The protocol writer started emitting this delivery and then lost the
/// transport before it could prove the write. The row leaves the replay set:
/// the client may already hold an executable tool event, so recovery is
/// explicit rather than an automatic re-delivery.
#[derive(Debug, Clone)]
pub struct MarkRuntimeEventDeliveryUncertainInput {
    pub event_id: Uuid,
    pub claim_token: Uuid,
    pub expected_generation: i64,
    pub marked_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeClaimKind {
    Human,
    Callback,
}

impl ResumeClaimKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Callback => "callback",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeClaimStatus {
    Processing,
    Succeeded,
    Failed,
}

impl ResumeClaimStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Processing => "processing",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

/// Host-only admission revision checked atomically when acquiring callback execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallbackResumeAdmissionFence {
    pub attempt_id: Uuid,
    pub expected_updated_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct AcquireResumeClaimInput {
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub checkpoint_id: Uuid,
    pub callback_task_id: Option<Uuid>,
    pub kind: ResumeClaimKind,
    pub request_payload: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct ResumeClaimRecord {
    pub id: Uuid,
    pub flow_run_id: Uuid,
    pub checkpoint_id: Uuid,
    pub callback_task_id: Option<Uuid>,
    pub kind: ResumeClaimKind,
    pub status: ResumeClaimStatus,
    pub request_payload: serde_json::Value,
    pub claim_token: Uuid,
    pub generation: i64,
    pub lease_expires_at: OffsetDateTime,
    pub error_payload: Option<serde_json::Value>,
    pub completed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeClaimDisposition {
    Acquired,
    InProgress,
    Completed,
}

#[derive(Debug, Clone)]
pub struct AcquireResumeClaimOutput {
    pub claim: ResumeClaimRecord,
    pub disposition: ResumeClaimDisposition,
}

#[derive(Debug, Clone)]
pub struct FinishResumeClaimInput {
    pub claim_id: Uuid,
    pub claim_token: Uuid,
    pub expected_generation: i64,
    pub status: ResumeClaimStatus,
    pub error_payload: Option<serde_json::Value>,
    pub completed_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct RenewResumeClaimInput {
    pub claim_id: Uuid,
    pub claim_token: Uuid,
    pub expected_generation: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallbackResultInput {
    pub tool_call_id: String,
    pub result_payload: serde_json::Value,
    pub result_fingerprint: String,
}

impl ToolCallbackResultInput {
    pub fn from_payload(payload: serde_json::Value) -> anyhow::Result<Self> {
        let tool_call_id = payload
            .get("tool_call_id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| anyhow::anyhow!("tool callback result is missing tool_call_id"))?
            .to_string();
        let canonical = canonical_json(&payload);
        let result_fingerprint = format!(
            "{:x}",
            base16ct::HexDisplay(&Sha256::digest(canonical.as_bytes()))
        );
        Ok(Self {
            tool_call_id,
            result_payload: payload,
            result_fingerprint,
        })
    }
}

fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(object) => {
            let mut entries = object.iter().collect::<Vec<_>>();
            entries.sort_by(|left, right| left.0.cmp(right.0));
            let body = entries
                .into_iter()
                .map(|(key, value)| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).expect("JSON object keys serialize"),
                        canonical_json(value)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{body}}}")
        }
        serde_json::Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(canonical_json)
                .collect::<Vec<_>>()
                .join(",")
        ),
        other => serde_json::to_string(other).expect("JSON values serialize"),
    }
}

#[derive(Debug, Clone)]
pub struct CommitToolCallbackResultsInput {
    /// Canonical client declarations admitted with this entire Chat callback round.
    pub chat_tool_policy: Option<serde_json::Value>,
    pub anthropic_continuation: Option<domain::orchestration::AnthropicContinuation>,
    pub responses_continuation: Option<domain::orchestration::ResponsesContinuation>,
    pub scope_id: Uuid,
    pub application_id: Uuid,
    pub flow_run_id: Uuid,
    pub checkpoint_id: Uuid,
    pub callback_task_id: Uuid,
    pub results: Vec<ToolCallbackResultInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCallbackRoundDisposition {
    WaitingForResults,
    Acquired,
    InProgress,
    Completed,
}

#[derive(Debug, Clone)]
pub struct CommitToolCallbackResultsOutput {
    pub callback_task: domain::CallbackTaskRecord,
    pub claim: Option<ResumeClaimRecord>,
    pub disposition: ToolCallbackRoundDisposition,
}
