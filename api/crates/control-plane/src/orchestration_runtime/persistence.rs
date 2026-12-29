use anyhow::{anyhow, Result};
use plugin_framework::provider_contract::ProviderStreamEvent;
use serde_json::{json, Map, Value};
use std::sync::Arc;
use time::{format_description::well_known::Rfc3339, Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    capability_runtime::{host_tool_capability_id, mcp_tool_capability_id},
    ports::{
        AppendCapabilityInvocationInput, AppendContextProjectionInput,
        AppendModelFailoverAttemptLedgerInput, AppendProviderInvocationContextInput,
        AppendRunEventInput, AppendUsageLedgerInput, CommitFlowRunTerminalInput,
        CommitFlowRunTerminalResult, CreateNodeRunInput,
        LinkUsageLedgerToModelFailoverAttemptInput, OrchestrationRuntimeRepository,
        PersistWaitingCallbackTaskInput, PersistWaitingKind, PersistWaitingStateInput,
        UpdateNodeRunInput,
    },
    runtime_observability::{
        append_host_event, append_host_span, append_provider_stream_events_raw,
        projection::{estimate_tokens_for_text, model_input_hash},
        AppendHostSpanInput,
    },
    state_transition::{ensure_flow_run_transition, ensure_node_run_transition},
};

mod answer_presentation_persistence;
mod checkpoint_locator;
pub(super) mod model_attempts;
mod node_traces;
mod provider_observability;
mod scoped_observation_writer;
pub(in crate::orchestration_runtime) mod scoped_observations;
#[cfg(test)]
mod tests;

use super::{
    debug_stream_events,
    llm_observability_refs::{apply_llm_debug_observability_refs, LlmDebugObservabilityRefs},
    payloads::persisted_node_output_payload,
    runtime_event_persister,
    stream_terminal_recovery::{
        resolve_terminal_commit, terminal_event_from_flow_run, TerminalCommitResolution,
    },
};
#[cfg(test)]
use answer_presentation_persistence::answer_presentation_terminal_events;
use answer_presentation_persistence::{
    canonical_terminal_output_payload, ready_waiting_answer_output_payload,
};
#[cfg(test)]
use checkpoint_locator::checkpoint_snapshot_from_record;
pub(in crate::orchestration_runtime) use checkpoint_locator::{
    checkpoint_node_id, checkpoint_snapshot_from_record_with_context, CheckpointLocatorPayload,
};
use node_traces::persist_flow_debug_node_traces;
pub(super) use node_traces::PreparedNodeRuns;
use provider_observability::{append_provider_stream_events, persist_llm_context_observability};

pub(super) fn communication_final_output(
    plan: &orchestration_runtime::compiled_plan::CompiledPlan,
    outcome: &orchestration_runtime::execution_state::FlowDebugExecutionOutcome,
) -> Result<Value> {
    canonical_terminal_output_payload(Some(plan), outcome)
}

pub(super) struct WaitingNodeResumeUpdate {
    pub(super) node_run_id: Uuid,
    pub(super) from_status: domain::NodeRunStatus,
    pub(super) output_payload: Value,
    pub(super) metrics_payload: Value,
    pub(super) debug_payload: Value,
}

pub(super) struct PersistFlowDebugOutcomeInput<'a> {
    pub(super) responses_round: Option<(Uuid, Value)>,
    pub(super) scope_id: Uuid,
    pub(super) application_name: &'a str,
    pub(super) task_queue: Option<&'a Arc<dyn crate::ports::TaskQueue>>,
    pub(super) application_id: Uuid,
    pub(super) flow_run: &'a domain::FlowRunRecord,
    pub(super) compiled_plan: Option<&'a orchestration_runtime::compiled_plan::CompiledPlan>,
    pub(super) outcome: &'a orchestration_runtime::execution_state::FlowDebugExecutionOutcome,
    pub(super) prepared_node_runs: Option<&'a PreparedNodeRuns>,
    pub(super) answer_presentation:
        Option<&'a Arc<tokio::sync::Mutex<super::answer_presentation::AnswerPresentationCursor>>>,
    pub(super) trigger_event_type: &'a str,
    pub(super) trigger_event_payload: Value,
    pub(super) base_started_at: OffsetDateTime,
    pub(super) waiting_node_resume: Option<WaitingNodeResumeUpdate>,
    pub(super) resume_claim_id: Option<Uuid>,
    pub(super) resume_claim_token: Option<Uuid>,
    pub(super) tool_delivery_events: Vec<crate::ports::RuntimeEventPayload>,
}

pub(super) struct PersistedFlowDebugOutcome {
    pub(super) flow_run: domain::FlowRunRecord,
    pub(super) stream_events: Vec<crate::ports::RuntimeEventPayload>,
    pub(super) terminal_event: Option<crate::ports::RuntimeEventPayload>,
    pub(super) close_reason: Option<crate::ports::RuntimeEventCloseReason>,
}

struct PreparedRecoveryCheckpoint {
    context_content: Value,
    parent_context_version_id: Option<Uuid>,
    locator_payload: Value,
    variable_snapshot: Value,
}

async fn prepare_recovery_checkpoint<R>(
    repository: &R,
    node_id: &str,
    snapshot: &orchestration_runtime::execution_state::CheckpointSnapshot,
) -> Result<PreparedRecoveryCheckpoint>
where
    R: OrchestrationRuntimeRepository,
{
    if snapshot.container_state.is_some() {
        return Ok(PreparedRecoveryCheckpoint {
            context_content: json!({"format":"runtime_snapshot_v1","variable_pool":{}}),
            parent_context_version_id: None,
            locator_payload: CheckpointLocatorPayload::from_snapshot(node_id, snapshot).into_json(),
            variable_snapshot: json!({}),
        });
    }
    let metadata = checkpoint_locator::CheckpointContentMetadata::from_snapshot(snapshot)?;
    let previous = match metadata.parent_context_version_id {
        Some(parent_context_version_id) => {
            let lineage = repository
                .load_runtime_context_content_lineage(parent_context_version_id)
                .await?;
            Some(checkpoint_locator::materialize_checkpoint_content(
                &lineage,
            )?)
        }
        None => None,
    };
    let compacted = metadata.compact(snapshot, previous.as_ref());
    Ok(PreparedRecoveryCheckpoint {
        context_content: compacted.content,
        parent_context_version_id: compacted.parent_context_version_id,
        locator_payload: CheckpointLocatorPayload::from_snapshot(node_id, snapshot).into_json(),
        variable_snapshot: compacted.variable_snapshot,
    })
}

async fn commit_terminal_outcome<R>(
    repository: &R,
    application_id: Uuid,
    input: CommitFlowRunTerminalInput,
    stream_events: Vec<crate::ports::RuntimeEventPayload>,
) -> Result<PersistedFlowDebugOutcome>
where
    R: OrchestrationRuntimeRepository,
{
    let flow_run_id = input.flow_run_id;
    let resolution = resolve_terminal_commit(
        repository,
        application_id,
        flow_run_id,
        repository.commit_flow_run_terminal(&input).await?,
    )
    .await?;
    let (flow_run, stream_events) = match resolution {
        TerminalCommitResolution::Winner(flow_run) => (flow_run, stream_events),
        TerminalCommitResolution::Loser(flow_run) => (flow_run, Vec::new()),
    };
    let terminal_event = terminal_event_from_flow_run(&flow_run);
    Ok(PersistedFlowDebugOutcome {
        flow_run,
        stream_events,
        terminal_event,
        close_reason: None,
    })
}

/// A client call owns only the latest candidate from its exact node execution.
/// The waiting owner supplies the remaining external set after internal tools run.
fn retain_client_tool_deliveries(
    events: &mut Vec<crate::ports::RuntimeEventPayload>,
    scopes: &[(&str, Uuid, &[Value])],
) {
    let mut retained_calls = std::collections::BTreeSet::new();
    events.reverse();
    events.retain(|event| {
        let item = &event.payload["item"];
        let call_id = item
            .get("call_id")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str);
        let node_run_id = event.payload["node_run_id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok());
        call_id
            .zip(node_run_id)
            .is_some_and(|(call_id, node_run_id)| {
                scopes.iter().any(|(node_id, execution_id, calls)| {
                    event.payload["node_id"].as_str() == Some(*node_id)
                        && *execution_id == node_run_id
                        && calls.iter().any(|call| {
                            call.get("call_id")
                                .or_else(|| call.get("id"))
                                .and_then(Value::as_str)
                                == Some(call_id)
                                && call.get("name").or_else(|| call.pointer("/function/name"))
                                    == item.get("name")
                                && call
                                    .get("namespace")
                                    .or_else(|| call.pointer("/function/namespace"))
                                    == item.get("namespace")
                        })
                }) && retained_calls.insert((node_run_id, call_id.to_owned()))
            })
    });
    events.reverse();
}

/// Progress reserves an identity before the supplier finishes. It grants no
/// execution rights: only this transaction's filtered client delivery set may
/// consume it. The input response round identifies the preceding request and
/// is deliberately independent from this output callback identity.
fn reserved_client_callback_id(
    events: &[crate::ports::RuntimeEventPayload],
) -> Result<Option<Uuid>> {
    let mut reserved = None;
    for event in events {
        let Some(value) = event.payload.get("reserved_callback_task_id") else {
            continue;
        };
        let id = value
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok())
            .ok_or_else(|| anyhow!("client tool progress reservation is invalid"))?;
        if reserved.is_some_and(|previous| previous != id) {
            return Err(anyhow!(
                "client tool deliveries span different callback reservations"
            ));
        }
        reserved = Some(id);
    }
    Ok(reserved)
}

pub(super) async fn persist_flow_debug_outcome<R>(
    repository: &R,
    input: PersistFlowDebugOutcomeInput<'_>,
) -> Result<PersistedFlowDebugOutcome>
where
    R: OrchestrationRuntimeRepository,
{
    let PersistFlowDebugOutcomeInput {
        responses_round,
        scope_id,
        application_name,
        task_queue,
        application_id,
        flow_run,
        compiled_plan,
        outcome,
        prepared_node_runs,
        answer_presentation,
        trigger_event_type,
        trigger_event_payload,
        base_started_at,
        waiting_node_resume,
        resume_claim_id,
        resume_claim_token,
        mut tool_delivery_events,
    } = input;
    let presentation_events = match (compiled_plan, prepared_node_runs) {
        (Some(plan), Some(prepared_node_runs)) => {
            super::answer_presentation::complete_execution_segment(
                answer_presentation,
                plan,
                outcome,
                prepared_node_runs,
            )
            .await
        }
        _ => Vec::new(),
    };
    let flow_span = append_host_span(
        repository,
        AppendHostSpanInput {
            flow_run_id: flow_run.id,
            node_run_id: None,
            parent_span_id: None,
            kind: domain::RuntimeSpanKind::Flow,
            name: "debug flow".to_string(),
            started_at: base_started_at,
            metadata: json!({
                "application_id": application_id,
                "run_mode": flow_run.run_mode.as_str(),
                "trigger_event_type": trigger_event_type,
            }),
        },
    )
    .await?;
    repository
        .append_run_event(&AppendRunEventInput {
            flow_run_id: flow_run.id,
            node_run_id: waiting_node_resume.as_ref().map(|value| value.node_run_id),
            event_type: trigger_event_type.to_string(),
            payload: trigger_event_payload,
        })
        .await?;

    // Scoped waits are completed by the same atomic lifecycle hook as their
    // checkpoint. Never overwrite that receipt through the legacy node writer.
    let scoped_outcome = outcome
        .node_traces
        .iter()
        .any(|trace| trace.execution_identity.is_some())
        || outcome
            .checkpoint_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.container_state.is_some());
    if let Some(waiting_node_resume) = waiting_node_resume.filter(|_| !scoped_outcome) {
        ensure_node_run_transition(
            waiting_node_resume.from_status,
            domain::NodeRunStatus::Succeeded,
            "resume_waiting_node",
        )?;
        repository
            .update_node_run(&UpdateNodeRunInput {
                node_run_id: waiting_node_resume.node_run_id,
                status: domain::NodeRunStatus::Succeeded,
                output_payload: waiting_node_resume.output_payload,
                error_payload: None,
                metrics_payload: waiting_node_resume.metrics_payload,
                debug_payload: waiting_node_resume.debug_payload,
                finished_at: Some(OffsetDateTime::now_utc()),
            })
            .await?;
    }

    let request_log_conversation_id = match flow_run.external_conversation_id.clone() {
        Some(conversation_id) => Some(conversation_id),
        None => repository
            .get_flow_run_assistant_conversation_id(flow_run.id)
            .await?
            .map(|conversation_id| conversation_id.to_string()),
    };
    if outcome
        .node_traces
        .iter()
        .any(|trace| trace.execution_identity.is_some())
        || outcome
            .checkpoint_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.container_state.is_some())
    {
        scoped_observations::drain_pending(
            repository,
            scoped_observations::ObservationContext {
                scope_id,
                application_name,
                task_queue,
                flow_run,
                conversation_id: request_log_conversation_id.as_deref(),
                flow_span_id: Some(flow_span.id),
            },
        )
        .await?;
    }
    let persisted_node_traces = persist_flow_debug_node_traces(
        repository,
        scope_id,
        application_name,
        flow_run.application_id,
        request_log_conversation_id.as_deref(),
        task_queue,
        flow_run.id,
        flow_run.created_by,
        flow_run.authorized_account.as_deref(),
        Some(flow_span.id),
        outcome,
        prepared_node_runs,
        flow_run.compatibility_mode.as_deref() == Some("communication"),
        base_started_at,
    )
    .await?;
    let waiting_node_run = persisted_node_traces.waiting_node_run;
    let mut stream_events = persisted_node_traces.stream_events;
    let mut close_reason = None;

    // Only tools still owed to the client can cross the durable handoff. Host
    // tools consumed inline may share the same flow and node execution buffer.
    let delivery_scopes = match &outcome.stop_reason {
        orchestration_runtime::execution_state::ExecutionStopReason::WaitingCallback(wait)
            if wait.callback_kind == "llm_tool_calls" =>
        {
            waiting_node_run
                .as_ref()
                .zip(
                    wait.request_payload
                        .get("tool_calls")
                        .and_then(Value::as_array),
                )
                .map(|(node, calls)| vec![(node.node_id.as_str(), node.id, calls.as_slice())])
                .unwrap_or_default()
        }
        orchestration_runtime::execution_state::ExecutionStopReason::Completed => outcome
            .node_traces
            .iter()
            .filter_map(|trace| {
                let node = prepared_node_runs.and_then(|nodes| nodes.get(&trace.node_id))?;
                let calls = trace
                    .output_payload
                    .get("tool_calls")
                    .and_then(Value::as_array)?;
                Some((trace.node_id.as_str(), node.id, calls.as_slice()))
            })
            .collect(),
        _ => Vec::new(),
    };
    retain_client_tool_deliveries(&mut tool_delivery_events, &delivery_scopes);

    let persisted_flow_run = match &outcome.stop_reason {
        orchestration_runtime::execution_state::ExecutionStopReason::WaitingHuman(wait) => {
            let snapshot = outcome
                .checkpoint_snapshot
                .as_ref()
                .ok_or_else(|| anyhow!("waiting_human outcome is missing checkpoint"))?;
            let waiting_node_run = waiting_node_run
                .ok_or_else(|| anyhow!("waiting_human outcome is missing node run"))?;
            let answer_output_payload =
                ready_waiting_answer_output_payload(compiled_plan, outcome)?
                    .unwrap_or_else(|| json!({}));
            ensure_flow_run_transition(
                flow_run.status,
                domain::FlowRunStatus::WaitingHuman,
                "persist_flow_waiting_human",
            )?;
            let recovery = prepare_recovery_checkpoint(repository, &wait.node_id, snapshot).await?;
            let waiting_event =
                debug_stream_events::waiting_human(flow_run.id, waiting_node_run.id, &wait.node_id);
            let waiting_event_input = runtime_event_persister::build_runtime_event_input(
                flow_run.id,
                Some(waiting_node_run.id),
                waiting_event.event_type.clone(),
                waiting_event.source,
                waiting_event.payload.clone(),
            );
            let updated = repository
                .persist_waiting_state(&PersistWaitingStateInput {
                    checkpoint_id: Uuid::now_v7(),
                    scope_id,
                    application_id,
                    flow_run_id: flow_run.id,
                    node_run_id: waiting_node_run.id,
                    expected_status: flow_run.status,
                    output_payload: answer_output_payload,
                    checkpoint_status: "waiting_human".into(),
                    checkpoint_reason: "等待人工输入".into(),
                    locator_payload: recovery.locator_payload,
                    variable_snapshot: recovery.variable_snapshot,
                    checkpoint_external_ref_payload: Some(json!({ "prompt": wait.prompt })),
                    context_content: recovery.context_content,
                    parent_context_version_id: recovery.parent_context_version_id,
                    context_transition_kind: domain::ContextTransitionKind::Append,
                    recovery_idempotency_key: format!("waiting_human:{}", waiting_node_run.id),
                    resume_claim_id,
                    resume_claim_token,
                    waiting_event: waiting_event_input,
                    tool_delivery_events: Vec::new(),
                    kind: PersistWaitingKind::Human,
                })
                .await?;
            let Some(persisted_waiting) = updated else {
                let persisted_flow_run = repository
                    .get_flow_run(application_id, flow_run.id)
                    .await?
                    .ok_or_else(|| anyhow!("persisted flow run not found"))?;
                return Ok(PersistedFlowDebugOutcome {
                    flow_run: persisted_flow_run,
                    stream_events: Vec::new(),
                    terminal_event: None,
                    close_reason: None,
                });
            };
            stream_events.extend(presentation_events);
            stream_events.push(waiting_event);
            close_reason = Some(crate::ports::RuntimeEventCloseReason::WaitingHuman);
            persisted_waiting.flow_run
        }
        orchestration_runtime::execution_state::ExecutionStopReason::WaitingCallback(wait) => {
            let snapshot = outcome
                .checkpoint_snapshot
                .as_ref()
                .ok_or_else(|| anyhow!("waiting_callback outcome is missing checkpoint"))?;
            let waiting_node_run = waiting_node_run
                .ok_or_else(|| anyhow!("waiting_callback outcome is missing node run"))?;
            let mut answer_output_payload =
                ready_waiting_answer_output_payload(compiled_plan, outcome)?
                    .unwrap_or_else(|| json!({}));
            let (checkpoint_status, checkpoint_reason) =
                if wait.callback_kind == "data_model_side_effect_confirmation" {
                    (
                        "waiting_data_model_side_effect_confirmation",
                        "等待 Data Model 写入确认",
                    )
                } else {
                    ("waiting_callback", "等待 callback 回填")
                };
            ensure_flow_run_transition(
                flow_run.status,
                domain::FlowRunStatus::WaitingCallback,
                "persist_flow_waiting_callback",
            )?;
            let mut request_payload = wait.request_payload.clone();
            if wait.callback_kind == "llm_tool_calls" {
                request_payload["native_usage_baseline"] = repository
                    .get_flow_run_usage_totals(flow_run.id)
                    .await?
                    .unwrap_or(Value::Null);
                request_payload["native_usage_baseline_source"] = json!("usage_ledger");
            }
            let mut snapshot = snapshot.clone();
            if wait.callback_kind == "llm_tool_calls" {
                if responses_round.is_none()
                    && flow_run
                        .input_payload
                        .pointer("/sys/responses_configuration_digest")
                        .is_some()
                    && request_payload
                        .pointer("/provider_metadata/native_response")
                        .is_none()
                {
                    return Err(anyhow!("responses_history_evidence_missing"));
                }
                if let Some((round_id, prefix)) = &responses_round {
                    let output = match answer_presentation {
                        Some(cursor) => cursor.lock().await.responses_output(flow_run.id),
                        None => Vec::new(),
                    };
                    let calls = request_payload
                        .get("tool_calls")
                        .and_then(Value::as_array)
                        .ok_or_else(|| anyhow!("responses callback tool calls missing"))?;
                    let evidence =
                        crate::application_public_api::compat::openai::projection::round_evidence(
                            *round_id, prefix, output, calls,
                        )?;
                    let evidence = serde_json::to_value(evidence)?;
                    request_payload["responses_round"] = evidence.clone();
                    snapshot
                        .variable_pool
                        .get_mut(&wait.node_id)
                        .and_then(|node| node.get_mut("__llm_tool_callback"))
                        .and_then(Value::as_object_mut)
                        .ok_or_else(|| anyhow!("responses callback checkpoint missing"))?
                        .insert("responses_round".into(), evidence.clone());
                    answer_output_payload["responses_round"] = evidence;
                }
            }
            let recovery =
                prepare_recovery_checkpoint(repository, &wait.node_id, &snapshot).await?;
            let external_ref_payload =
                (wait.callback_kind != "llm_tool_calls").then(|| wait.request_payload.clone());
            let callback_task_id =
                reserved_client_callback_id(&tool_delivery_events)?.unwrap_or_else(Uuid::now_v7);
            let callback_task_for_event = domain::CallbackTaskRecord {
                id: callback_task_id,
                flow_run_id: flow_run.id,
                node_run_id: waiting_node_run.id,
                callback_kind: wait.callback_kind.clone(),
                status: domain::CallbackTaskStatus::Pending,
                request_payload: request_payload.clone(),
                response_payload: None,
                external_ref_payload: external_ref_payload.clone(),
                created_at: OffsetDateTime::now_utc(),
                completed_at: None,
            };
            let waiting_event = debug_stream_events::waiting_callback_with_task(
                flow_run.id,
                waiting_node_run.id,
                &wait.node_id,
                &callback_task_for_event,
            );
            let waiting_event_input = runtime_event_persister::build_runtime_event_input(
                flow_run.id,
                Some(waiting_node_run.id),
                waiting_event.event_type.clone(),
                waiting_event.source,
                waiting_event.payload.clone(),
            );
            if wait.callback_kind != "llm_tool_calls" && !tool_delivery_events.is_empty() {
                return Err(anyhow!(
                    "tool delivery events require an llm_tool_calls callback round"
                ));
            }
            for event in &mut tool_delivery_events {
                event.payload["committed_delivery"] = json!(true);
                event.persist_required = false;
            }
            let tool_delivery_inputs = tool_delivery_events
                .iter()
                .map(|event| {
                    runtime_event_persister::build_runtime_event_input(
                        flow_run.id,
                        event
                            .payload
                            .get("node_run_id")
                            .and_then(Value::as_str)
                            .and_then(|value| Uuid::parse_str(value).ok()),
                        event.event_type.clone(),
                        event.source,
                        event.payload.clone(),
                    )
                })
                .collect();
            let updated = repository
                .persist_waiting_state(&PersistWaitingStateInput {
                    checkpoint_id: Uuid::now_v7(),
                    scope_id,
                    application_id,
                    flow_run_id: flow_run.id,
                    node_run_id: waiting_node_run.id,
                    expected_status: flow_run.status,
                    output_payload: answer_output_payload,
                    checkpoint_status: checkpoint_status.into(),
                    checkpoint_reason: checkpoint_reason.into(),
                    locator_payload: recovery.locator_payload,
                    variable_snapshot: recovery.variable_snapshot,
                    checkpoint_external_ref_payload: external_ref_payload.clone(),
                    context_content: recovery.context_content,
                    parent_context_version_id: recovery.parent_context_version_id,
                    context_transition_kind: domain::ContextTransitionKind::Callback,
                    // A node can wait multiple times; the callback identifies this wait occurrence.
                    recovery_idempotency_key: format!("waiting_callback:{callback_task_id}"),
                    resume_claim_id,
                    resume_claim_token,
                    waiting_event: waiting_event_input,
                    tool_delivery_events: tool_delivery_inputs,
                    kind: PersistWaitingKind::Callback(PersistWaitingCallbackTaskInput {
                        id: callback_task_id,
                        callback_kind: wait.callback_kind.clone(),
                        request_payload: request_payload.clone(),
                        external_ref_payload: external_ref_payload.clone(),
                    }),
                })
                .await?;
            let Some(persisted_waiting) = updated else {
                let persisted_flow_run = repository
                    .get_flow_run(application_id, flow_run.id)
                    .await?
                    .ok_or_else(|| anyhow!("persisted flow run not found"))?;
                return Ok(PersistedFlowDebugOutcome {
                    flow_run: persisted_flow_run,
                    stream_events: Vec::new(),
                    terminal_event: None,
                    close_reason: None,
                });
            };
            persisted_waiting
                .callback_task
                .ok_or_else(|| anyhow!("persisted waiting callback is missing callback task"))?;
            stream_events.extend(presentation_events);
            stream_events.extend(tool_delivery_events);
            let assistant_execution = flow_run.run_mode == domain::FlowRunMode::AssistantExecution
                && wait.callback_kind == "llm_tool_calls";
            // Assistant LLM tool callbacks are completed by the server, so this
            // durable audit event is not a user-facing Preview terminal.
            if !assistant_execution {
                stream_events.push(waiting_event);
                close_reason = Some(crate::ports::RuntimeEventCloseReason::WaitingCallback);
            }
            persisted_waiting.flow_run
        }
        orchestration_runtime::execution_state::ExecutionStopReason::Completed => {
            ensure_flow_run_transition(
                flow_run.status,
                domain::FlowRunStatus::Succeeded,
                "persist_flow_completed",
            )?;
            let mut output_payload = canonical_terminal_output_payload(compiled_plan, outcome)?;
            if let Some((round_id, prefix)) = &responses_round {
                let output = match answer_presentation {
                    Some(cursor) => cursor.lock().await.responses_output(flow_run.id),
                    None => Vec::new(),
                };
                output_payload["responses_round"] = serde_json::to_value(
                    crate::application_public_api::compat::openai::projection::round_evidence(
                        *round_id,
                        prefix,
                        output,
                        &[],
                    )?,
                )?;
            }
            for event in &mut tool_delivery_events {
                event.payload["committed_delivery"] = json!(true);
                event.persist_required = false;
            }
            let tool_delivery_inputs = tool_delivery_events
                .iter()
                .map(|event| {
                    runtime_event_persister::build_runtime_event_input(
                        flow_run.id,
                        event
                            .payload
                            .get("node_run_id")
                            .and_then(Value::as_str)
                            .and_then(|id| Uuid::parse_str(id).ok()),
                        event.event_type.clone(),
                        event.source,
                        event.payload.clone(),
                    )
                })
                .collect();
            stream_events.extend(presentation_events);
            stream_events.extend(tool_delivery_events);
            let terminal_event =
                debug_stream_events::flow_finished(flow_run.id, output_payload.clone());
            return commit_terminal_outcome(
                repository,
                application_id,
                CommitFlowRunTerminalInput {
                    flow_run_id: flow_run.id,
                    expected_status: flow_run.status,
                    require_initial_execution: false,
                    tool_delivery_events: tool_delivery_inputs,
                    result: CommitFlowRunTerminalResult::Succeeded {
                        output_payload: output_payload.clone(),
                    },
                    flow_run_event_payload: output_payload,
                    terminal_event_payload: terminal_event.payload.clone(),
                    finished_at: OffsetDateTime::now_utc(),
                },
                stream_events,
            )
            .await;
        }
        orchestration_runtime::execution_state::ExecutionStopReason::Incomplete(_) => {
            ensure_flow_run_transition(
                flow_run.status,
                domain::FlowRunStatus::Incomplete,
                "persist_flow_incomplete",
            )?;
            let output_payload = canonical_terminal_output_payload(compiled_plan, outcome)?;
            stream_events.extend(presentation_events);
            let terminal_event =
                debug_stream_events::flow_incomplete(flow_run.id, output_payload.clone());
            return commit_terminal_outcome(
                repository,
                application_id,
                CommitFlowRunTerminalInput {
                    flow_run_id: flow_run.id,
                    expected_status: flow_run.status,
                    require_initial_execution: false,
                    tool_delivery_events: Vec::new(),
                    result: CommitFlowRunTerminalResult::Incomplete {
                        output_payload: output_payload.clone(),
                    },
                    flow_run_event_payload: output_payload,
                    terminal_event_payload: terminal_event.payload.clone(),
                    finished_at: OffsetDateTime::now_utc(),
                },
                stream_events,
            )
            .await;
        }
        orchestration_runtime::execution_state::ExecutionStopReason::Failed(failure) => {
            ensure_flow_run_transition(
                flow_run.status,
                domain::FlowRunStatus::Failed,
                "persist_flow_failed",
            )?;
            let output_payload = canonical_terminal_output_payload(compiled_plan, outcome)?;
            stream_events.extend(presentation_events);
            let error_payload = failure.error_payload.clone();
            let terminal_event =
                debug_stream_events::flow_failed(flow_run.id, error_payload.clone());
            return commit_terminal_outcome(
                repository,
                application_id,
                CommitFlowRunTerminalInput {
                    flow_run_id: flow_run.id,
                    expected_status: flow_run.status,
                    require_initial_execution: false,
                    tool_delivery_events: Vec::new(),
                    result: CommitFlowRunTerminalResult::Failed {
                        output_payload,
                        error_payload: error_payload.clone(),
                    },
                    flow_run_event_payload: error_payload,
                    terminal_event_payload: terminal_event.payload.clone(),
                    finished_at: OffsetDateTime::now_utc(),
                },
                stream_events,
            )
            .await;
        }
    };

    Ok(PersistedFlowDebugOutcome {
        flow_run: persisted_flow_run,
        stream_events,
        terminal_event: None,
        close_reason,
    })
}

pub(super) async fn persist_preview_events<R>(
    repository: &R,
    flow_run: &domain::FlowRunRecord,
    node_run: &domain::NodeRunRecord,
    preview: &orchestration_runtime::preview_executor::NodePreviewOutcome,
) -> Result<Vec<domain::RunEventRecord>>
where
    R: OrchestrationRuntimeRepository,
{
    let mut events = Vec::new();
    let started = repository
        .append_run_event(&AppendRunEventInput {
            flow_run_id: flow_run.id,
            node_run_id: Some(node_run.id),
            event_type: "node_preview_started".to_string(),
            payload: json!({
                "target_node_id": preview.target_node_id,
                "input_payload": flow_run.input_payload,
            }),
        })
        .await?;
    events.push(started);
    append_host_event(
        repository,
        flow_run.id,
        Some(node_run.id),
        None,
        "node_preview_started",
        domain::RuntimeEventLayer::Diagnostic,
        json!({
            "target_node_id": preview.target_node_id,
            "input_payload": flow_run.input_payload,
        }),
    )
    .await?;
    events.extend(
        append_provider_stream_events(
            repository,
            flow_run.id,
            Some(node_run.id),
            None,
            &preview.provider_events,
        )
        .await?,
    );
    let completed = repository
        .append_run_event(&AppendRunEventInput {
            flow_run_id: flow_run.id,
            node_run_id: Some(node_run.id),
            event_type: if preview.is_failed() {
                "node_preview_failed".to_string()
            } else {
                "node_preview_completed".to_string()
            },
            payload: preview.as_payload(),
        })
        .await?;
    events.push(completed);
    append_host_event(
        repository,
        flow_run.id,
        Some(node_run.id),
        None,
        if preview.is_failed() {
            "node_preview_failed"
        } else {
            "node_preview_completed"
        },
        domain::RuntimeEventLayer::Diagnostic,
        preview.as_payload(),
    )
    .await?;

    Ok(events)
}

pub(super) fn next_node_started_at(detail: &domain::ApplicationRunDetail) -> OffsetDateTime {
    detail
        .node_runs
        .iter()
        .map(|record| record.started_at)
        .max()
        .map(|value| value + Duration::seconds(1))
        .unwrap_or_else(OffsetDateTime::now_utc)
}

#[cfg(feature = "responses-history-migration")]
pub(super) fn materialize_responses_history_checkpoint(
    lineage: &[crate::ports::RuntimeContextContentVersion],
) -> Result<Map<String, Value>> {
    checkpoint_locator::materialize_checkpoint_content(lineage)
}

#[cfg(test)]
#[path = "../_tests/orchestration_runtime/waiting_commit/mod.rs"]
mod waiting_commit_tests;
