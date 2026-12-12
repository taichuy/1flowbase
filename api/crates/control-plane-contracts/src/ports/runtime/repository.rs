use super::*;

/// Exclusive initial-dispatch ownership. Dropping the guard releases ownership even when
/// execution is interrupted; adapters must never return a session lock to a connection pool.
pub trait FlowRunDispatchLease: Send {}

#[async_trait]
pub trait OrchestrationRuntimeRepository: Send + Sync {
    async fn list_pending_container_observations(
        &self,
        _flow_run_id: Uuid,
        _after_id: Option<Uuid>,
        _limit: i64,
    ) -> anyhow::Result<Vec<PendingContainerObservation>> {
        Ok(Vec::new())
    }
    async fn apply_container_observation(
        &self,
        _observation_id: Uuid,
        _record_id: Uuid,
        _operation: &ContainerObservationOperation,
    ) -> anyhow::Result<ContainerObservationResult> {
        anyhow::bail!("container observation write not implemented")
    }
    async fn finish_container_observation(
        &self,
        _observation_id: Uuid,
        _debug_refs: &serde_json::Value,
    ) -> anyhow::Result<()> {
        anyhow::bail!("container observation completion not implemented")
    }

    async fn commit_container_transition(
        &self,
        _input: &CommitContainerTransitionInput,
    ) -> anyhow::Result<Option<domain::NodeRunRecord>> {
        anyhow::bail!("container transition persistence not implemented")
    }

    async fn container_native_recovery_started(&self, _flow_run_id: Uuid) -> anyhow::Result<bool> {
        anyhow::bail!("container native recovery lookup not implemented")
    }

    async fn fork_container_checkpoint(
        &self,
        _source_flow_run_id: Uuid,
        _target_flow_run_id: Uuid,
        _execution_id: Uuid,
    ) -> anyhow::Result<()> {
        anyhow::bail!("container recovery fork not implemented")
    }

    async fn load_container_checkpoint(
        &self,
        _flow_run_id: Uuid,
    ) -> anyhow::Result<Option<serde_json::Value>> {
        anyhow::bail!("container checkpoint persistence not implemented")
    }

    async fn get_container_node_run_id(
        &self,
        _flow_run_id: Uuid,
        _execution_id: Uuid,
    ) -> anyhow::Result<Option<Uuid>> {
        anyhow::bail!("container execution receipt lookup not implemented")
    }

    async fn get_container_node_run(
        &self,
        _flow_run_id: Uuid,
        _execution_id: Uuid,
    ) -> anyhow::Result<Option<domain::NodeRunRecord>> {
        anyhow::bail!("container execution lookup not implemented")
    }

    /// Archive the original source and observe the current internal checkpoint.
    /// A stale source prefix must not replace a newer append-only observation.
    async fn observe_internal_compaction(
        &self,
        _input: &ObserveInternalCompactionInput,
    ) -> anyhow::Result<InternalCompactionHead> {
        anyhow::bail!("internal compaction observation not implemented")
    }

    /// Archive the candidate before atomically comparing and replacing its head.
    /// A conflict returns None and preserves both the old checkpoint and source suffix.
    async fn commit_internal_compaction(
        &self,
        _input: &CommitInternalCompactionInput,
    ) -> anyhow::Result<Option<Uuid>> {
        anyhow::bail!("internal compaction commit not implemented")
    }

    async fn try_acquire_flow_run_dispatch_lease(
        &self,
        _application_id: Uuid,
        _flow_run_id: Uuid,
    ) -> anyhow::Result<Option<Box<dyn FlowRunDispatchLease>>> {
        anyhow::bail!("flow run dispatch lease not implemented")
    }
    /// Any resume claim transfers recovery responsibility to the existing resume owner.
    async fn flow_run_has_resume_claims(&self, _flow_run_id: Uuid) -> anyhow::Result<bool> {
        anyhow::bail!("flow run resume claim lookup not implemented")
    }

    /// Internal application-scoped maintenance, with an immutable record-ID cursor.
    async fn next_agent_log_pricing_record(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _after: Option<Uuid>,
    ) -> anyhow::Result<Option<AgentLogPricingRecord>> {
        anyhow::bail!("next_agent_log_pricing_record not implemented")
    }
    /// Update rated receipts and only their cost projection under ingest/delete locks.
    async fn reprice_agent_log_record(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _record_id: Uuid,
        _costs: &[(String, Option<String>)],
    ) -> anyhow::Result<u64> {
        anyhow::bail!("reprice_agent_log_record not implemented")
    }
    async fn preview_agent_logs_delete(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _scope: &AgentLogsDeleteScope,
    ) -> anyhow::Result<AgentLogsDeletePreview> {
        anyhow::bail!("preview_agent_logs_delete not implemented")
    }
    async fn create_agent_logs_delete_job(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _input: &AgentLogsDeleteJobCreate,
    ) -> anyhow::Result<AgentLogsDeleteJob> {
        anyhow::bail!("create_agent_logs_delete_job not implemented")
    }
    async fn get_agent_logs_delete_job(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _job_id: Option<Uuid>,
    ) -> anyhow::Result<Option<AgentLogsDeleteJob>> {
        anyhow::bail!("get_agent_logs_delete_job not implemented")
    }
    async fn stop_agent_logs_delete_job(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _job_id: Uuid,
    ) -> anyhow::Result<Option<AgentLogsDeleteJob>> {
        anyhow::bail!("stop_agent_logs_delete_job not implemented")
    }
    async fn next_agent_logs_delete_job(&self) -> anyhow::Result<Option<AgentLogsDeleteJob>> {
        anyhow::bail!("next_agent_logs_delete_job not implemented")
    }
    /// Atomic fixed-workset batch and state-machine transition, locked against other workers.
    async fn advance_agent_logs_delete_job(&self, _job_id: Uuid) -> anyhow::Result<()> {
        anyhow::bail!("advance_agent_logs_delete_job not implemented")
    }
    async fn fail_agent_logs_delete_job(
        &self,
        _job_id: Uuid,
        _expected_deleted_records: u64,
    ) -> anyhow::Result<()> {
        anyhow::bail!("fail_agent_logs_delete_job not implemented")
    }
    async fn delete_agent_logs(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _scope: &AgentLogsDeleteScope,
    ) -> anyhow::Result<AgentLogsDeleteReceipt> {
        anyhow::bail!("delete_agent_logs not implemented")
    }
    async fn ingest_agent_logs(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _api_key_id: Option<Uuid>,
        _batch: &AgentLogsBatch,
        _costs: &[Option<String>],
    ) -> anyhow::Result<AgentLogsReceipt> {
        anyhow::bail!("ingest_agent_logs not implemented")
    }
    /// Read original imported facts after the caller has authorized the actor.
    /// Every selected record must belong to this scope/application and be imported;
    /// an invalid selection fails as a whole. Duplicate record IDs select once.
    /// Batches are grouped by source identity, ordered by source_id/source_client;
    /// events retain source sequence order, with event_id as the stable tie-breaker.
    /// Only the selected records are loaded, including inherited and raw facts.
    async fn read_imported_agent_logs(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _record_ids: &[Uuid],
    ) -> anyhow::Result<Vec<AgentLogsBatch>> {
        anyhow::bail!("read_imported_agent_logs not implemented")
    }
    /// Resolve an exact record or complete conversation selection and read every
    /// original fact in one repeatable-read snapshot. Missing/foreign/native/mixed
    /// selections fail as a whole; reception state does not gate historical reads.
    async fn read_imported_agent_logs_selection(
        &self,
        _application_id: Uuid,
        _scope_id: Uuid,
        _selector: &AgentLogsExportSelector,
    ) -> anyhow::Result<AgentLogsExportFacts> {
        anyhow::bail!("read_imported_agent_logs_selection not implemented")
    }
    /// Complete persisted native message units, restored from original JSON.
    /// Does not use business-turn summaries or regenerate projections on read.
    async fn read_native_agent_log_messages(
        &self,
        _scope_id: Uuid,
        _application_id: Uuid,
        _run_id: Uuid,
    ) -> anyhow::Result<Vec<serde_json::Value>> {
        anyhow::bail!("read_native_agent_log_messages not implemented")
    }
    /// Intersect the workspace visibility plan with an optional explicit selector.
    /// `None` imposes no additional filter; `Some(&[])` selects no applications.
    async fn query_application_log_records(
        &self,
        scope_id: Uuid,
        actor_user_id: Uuid,
        visibility: &domain::ApplicationVisibilityPlan,
        application_ids: Option<&[Uuid]>,
        query: &ApplicationLogRecordsQuery,
    ) -> anyhow::Result<ApplicationLogRecordsPage> {
        let _ = (scope_id, actor_user_id, visibility, application_ids, query);
        anyhow::bail!("query_application_log_records not implemented")
    }
    async fn query_conversation_client_trajectory(
        &self,
        _application_id: Uuid,
        _log_conversation_id: Uuid,
        _query: &ConversationClientTrajectoryQuery,
    ) -> anyhow::Result<ConversationClientTrajectoryQueryPage> {
        anyhow::bail!("query_conversation_client_trajectory not implemented")
    }
    async fn read_conversation_client_trajectory_section(
        &self,
        _application_id: Uuid,
        _log_conversation_id: Uuid,
        _step_id: Uuid,
        _section: &str,
        _cursor: Option<i64>,
        _limit: i64,
    ) -> anyhow::Result<Option<ClientTrajectorySection>> {
        anyhow::bail!("read_conversation_client_trajectory_section not implemented")
    }
    async fn query_record_client_trajectory(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
        _query: &RecordClientTrajectoryQuery,
    ) -> anyhow::Result<RecordClientTrajectoryQueryPage> {
        anyhow::bail!("query_record_client_trajectory not implemented")
    }
    async fn application_log_record_conversation_page(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
        _before: Option<Uuid>,
        _after: Option<Uuid>,
        _limit: i64,
    ) -> anyhow::Result<ApplicationLogRecordConversationPage> {
        anyhow::bail!("application_log_record_conversation_page not implemented")
    }

    /// Intersect the workspace visibility plan with an optional explicit selector.
    /// `None` imposes no additional filter; `Some(&[])` selects no applications.
    async fn query_application_log_conversations(
        &self,
        scope_id: Uuid,
        actor_user_id: Uuid,
        visibility: &domain::ApplicationVisibilityPlan,
        application_ids: Option<&[Uuid]>,
        query: &ApplicationLogConversationsQuery,
    ) -> anyhow::Result<ApplicationLogConversationsPage> {
        let _ = (scope_id, actor_user_id, visibility, application_ids, query);
        anyhow::bail!("query_application_log_conversations not implemented")
    }
    async fn application_log_record_trace_tree(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
    ) -> anyhow::Result<ApplicationLogRecordTraceTree> {
        anyhow::bail!("application_log_record_trace_tree not implemented")
    }
    async fn application_log_record_trace_children(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
        _trace_node_id: Uuid,
        _cursor: Option<String>,
        _page_size: i64,
    ) -> anyhow::Result<ApplicationLogRecordTraceChildren> {
        anyhow::bail!("application_log_record_trace_children not implemented")
    }
    async fn application_log_record(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
    ) -> anyhow::Result<Option<ApplicationLogRecordOverview>> {
        anyhow::bail!("application_log_record not implemented")
    }
    async fn record_client_trajectory_page(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
        _cursor: Option<String>,
        _limit: i64,
    ) -> anyhow::Result<RecordClientTrajectoryPage> {
        anyhow::bail!("record_client_trajectory_page not implemented")
    }
    async fn record_client_trajectory_section(
        &self,
        _application_id: Uuid,
        _record_id: Uuid,
        _step_id: Uuid,
        _section: &str,
        _cursor: Option<i64>,
        _limit: i64,
    ) -> anyhow::Result<Option<ClientTrajectorySection>> {
        anyhow::bail!("record_client_trajectory_section not implemented")
    }

    /// Narrow current-node usage read; no context bodies or published-mode restriction.
    async fn get_flow_run_node_usages(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<crate::application_public_runtime::PublishedRunNodeUsage>>;
    /// Additive provider-call counters from the immutable usage ledger, never node snapshots.
    async fn get_flow_run_usage_totals(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<serde_json::Value>>;
    /// Observational append only: may record client delivery after business terminal.
    async fn append_client_trajectory(
        &self,
        _input: &AppendClientTrajectoryInput,
    ) -> anyhow::Result<()> {
        anyhow::bail!("append_client_trajectory not implemented")
    }
    /// Internal writer: unbound captures are durable but unavailable to public readers.
    async fn append_client_trajectory_archive(
        &self,
        _input: &AppendClientTrajectoryArchiveInput,
    ) -> anyhow::Result<ClientTrajectoryArchiveReceipt> {
        anyhow::bail!("append_client_trajectory_archive not implemented")
    }
    /// `Some(first)` certifies that this call freshly committed all input frames
    /// unchanged in order at consecutive request-local sequences starting at first.
    /// Duplicates and adapters without that proof must return `None`.
    async fn append_client_trajectory_archive_confirmed(
        &self,
        input: &AppendClientTrajectoryArchiveInput,
    ) -> anyhow::Result<(ClientTrajectoryArchiveReceipt, Option<i64>)> {
        Ok((self.append_client_trajectory_archive(input).await?, None))
    }
    /// Final unbound recorder-owner completion. Delete only an unbound archive;
    /// bound trajectories must survive, and cleanup failure must reach the owner.
    async fn discard_unbound_client_trajectory_archive(
        &self,
        _request_id: Uuid,
    ) -> anyhow::Result<()> {
        anyhow::bail!("discard_unbound_client_trajectory_archive not implemented")
    }
    /// Trusted recorder replay, never exposed by an API route.
    async fn read_client_trajectory_archive(
        &self,
        _request_id: Uuid,
        _cursor: i64,
        _limit: i64,
    ) -> anyhow::Result<Vec<ClientTrajectoryArchiveFrame>> {
        anyhow::bail!("read_client_trajectory_archive not implemented")
    }
    async fn client_trajectory_page(
        &self,
        _flow_run_id: Uuid,
        _node_run_id: Option<Uuid>,
        _cursor: Option<i64>,
        _limit: i64,
    ) -> anyhow::Result<ClientTrajectoryPage> {
        anyhow::bail!("client_trajectory_page not implemented")
    }
    async fn client_trajectory_section(
        &self,
        _flow_run_id: Uuid,
        _node_run_id: Option<Uuid>,
        _step_id: Uuid,
        _section: &str,
        _cursor: Option<i64>,
        _limit: i64,
    ) -> anyhow::Result<Option<ClientTrajectorySection>> {
        anyhow::bail!("client_trajectory_section not implemented")
    }

    async fn upsert_compiled_plan(
        &self,
        input: &UpsertCompiledPlanInput,
    ) -> anyhow::Result<domain::CompiledPlanRecord>;
    async fn get_compiled_plan(
        &self,
        compiled_plan_id: Uuid,
    ) -> anyhow::Result<Option<domain::CompiledPlanRecord>>;
    async fn create_flow_run(
        &self,
        input: &CreateFlowRunInput,
    ) -> anyhow::Result<domain::FlowRunRecord>;
    async fn create_flow_run_shell(
        &self,
        input: &CreateFlowRunShellInput,
    ) -> anyhow::Result<domain::FlowRunRecord>;
    async fn attach_compiled_plan_to_flow_run(
        &self,
        input: &AttachCompiledPlanToFlowRunInput,
    ) -> anyhow::Result<domain::FlowRunRecord>;
    async fn fail_queued_flow_run_shell(
        &self,
        input: &FailQueuedFlowRunShellInput,
    ) -> anyhow::Result<Option<domain::FlowRunRecord>>;
    async fn get_flow_run(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<domain::FlowRunRecord>>;
    async fn get_flow_run_assistant_conversation_id(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<Uuid>> {
        let _ = flow_run_id;
        Ok(None)
    }
    async fn create_node_run(
        &self,
        input: &CreateNodeRunInput,
    ) -> anyhow::Result<domain::NodeRunRecord>;
    async fn update_node_run(
        &self,
        input: &UpdateNodeRunInput,
    ) -> anyhow::Result<domain::NodeRunRecord>;
    async fn complete_node_run(
        &self,
        input: &CompleteNodeRunInput,
    ) -> anyhow::Result<domain::NodeRunRecord>;
    async fn update_flow_run(
        &self,
        input: &UpdateFlowRunInput,
    ) -> anyhow::Result<domain::FlowRunRecord>;
    async fn update_flow_run_if_status(
        &self,
        input: &UpdateFlowRunInput,
        expected_status: domain::FlowRunStatus,
    ) -> anyhow::Result<Option<domain::FlowRunRecord>>;
    async fn commit_flow_run_terminal(
        &self,
        input: &CommitFlowRunTerminalInput,
    ) -> anyhow::Result<CommitFlowRunTerminalReceipt>;
    async fn finalize_published_run_missing_stream_terminal(
        &self,
        input: &FinalizePublishedRunMissingStreamTerminalPersistenceInput,
    ) -> anyhow::Result<FinalizePublishedRunMissingStreamTerminalPersistenceOutcome>;
    async fn complete_flow_run(
        &self,
        input: &CompleteFlowRunInput,
    ) -> anyhow::Result<domain::FlowRunRecord>;
    async fn get_checkpoint(
        &self,
        flow_run_id: Uuid,
        checkpoint_id: Uuid,
    ) -> anyhow::Result<Option<domain::CheckpointRecord>>;
    async fn create_checkpoint(
        &self,
        input: &CreateCheckpointInput,
    ) -> anyhow::Result<domain::CheckpointRecord>;
    async fn create_callback_task(
        &self,
        input: &CreateCallbackTaskInput,
    ) -> anyhow::Result<domain::CallbackTaskRecord>;
    async fn get_callback_task(
        &self,
        callback_task_id: Uuid,
    ) -> anyhow::Result<Option<domain::CallbackTaskRecord>> {
        let _ = callback_task_id;
        anyhow::bail!("get_callback_task not implemented")
    }
    async fn get_callback_resume_context(
        &self,
        application_id: Uuid,
        callback_task_id: Uuid,
    ) -> anyhow::Result<Option<CallbackResumeContext>> {
        let _ = (application_id, callback_task_id);
        anyhow::bail!("get_callback_resume_context not implemented")
    }
    async fn complete_callback_task(
        &self,
        input: &CompleteCallbackTaskInput,
    ) -> anyhow::Result<domain::CallbackTaskRecord>;
    async fn append_run_event(
        &self,
        input: &AppendRunEventInput,
    ) -> anyhow::Result<domain::RunEventRecord>;
    async fn append_run_events(
        &self,
        inputs: &[AppendRunEventInput],
    ) -> anyhow::Result<Vec<domain::RunEventRecord>> {
        let mut records = Vec::with_capacity(inputs.len());
        for input in inputs {
            records.push(self.append_run_event(input).await?);
        }
        Ok(records)
    }
    async fn update_flow_run_payloads(
        &self,
        input: &UpdateFlowRunPayloadsInput,
    ) -> anyhow::Result<domain::FlowRunRecord> {
        let _ = input;
        anyhow::bail!("update_flow_run_payloads not implemented")
    }
    async fn update_node_run_payloads(
        &self,
        input: &UpdateNodeRunPayloadsInput,
    ) -> anyhow::Result<domain::NodeRunRecord> {
        let _ = input;
        anyhow::bail!("update_node_run_payloads not implemented")
    }
    async fn update_run_event_payload(
        &self,
        input: &UpdateRunEventPayloadInput,
    ) -> anyhow::Result<domain::RunEventRecord> {
        let _ = input;
        anyhow::bail!("update_run_event_payload not implemented")
    }
    async fn update_checkpoint_payloads(
        &self,
        input: &UpdateCheckpointPayloadsInput,
    ) -> anyhow::Result<domain::CheckpointRecord> {
        let _ = input;
        anyhow::bail!("update_checkpoint_payloads not implemented")
    }
    async fn update_callback_task_payloads(
        &self,
        input: &UpdateCallbackTaskPayloadsInput,
    ) -> anyhow::Result<domain::CallbackTaskRecord> {
        let _ = input;
        anyhow::bail!("update_callback_task_payloads not implemented")
    }
    async fn record_flow_run_callback_resume_attempt(
        &self,
        input: &RecordFlowRunCallbackResumeAttemptInput,
    ) -> anyhow::Result<RecordFlowRunCallbackResumeAttemptOutput> {
        let _ = input;
        anyhow::bail!("record_flow_run_callback_resume_attempt not implemented")
    }
    async fn get_flow_run_callback_resume_attempt_by_callback_task(
        &self,
        callback_task_id: Uuid,
    ) -> anyhow::Result<Option<domain::FlowRunCallbackResumeAttemptRecord>> {
        let _ = callback_task_id;
        anyhow::bail!("get_flow_run_callback_resume_attempt_by_callback_task not implemented")
    }
    async fn finish_flow_run_callback_resume_attempt(
        &self,
        input: &FinishFlowRunCallbackResumeAttemptInput,
    ) -> anyhow::Result<domain::FlowRunCallbackResumeAttemptRecord> {
        let _ = input;
        anyhow::bail!("finish_flow_run_callback_resume_attempt not implemented")
    }
    async fn upsert_debug_variable_cache_entry(
        &self,
        input: &UpsertDebugVariableCacheEntryInput,
    ) -> anyhow::Result<DebugVariableCacheEntry> {
        let _ = input;
        anyhow::bail!("upsert_debug_variable_cache_entry not implemented")
    }
    async fn list_debug_variable_cache_entries(
        &self,
        application_id: Uuid,
        draft_id: Uuid,
        actor_user_id: Uuid,
    ) -> anyhow::Result<Vec<DebugVariableCacheEntry>> {
        let _ = (application_id, draft_id, actor_user_id);
        anyhow::bail!("list_debug_variable_cache_entries not implemented")
    }
    async fn delete_debug_variable_cache_entries(
        &self,
        input: &DeleteDebugVariableCacheEntriesInput,
    ) -> anyhow::Result<()> {
        let _ = input;
        anyhow::bail!("delete_debug_variable_cache_entries not implemented")
    }
    async fn create_runtime_debug_artifact(
        &self,
        input: &CreateRuntimeDebugArtifactInput,
    ) -> anyhow::Result<domain::RuntimeDebugArtifactRecord> {
        let _ = input;
        anyhow::bail!("create_runtime_debug_artifact not implemented")
    }
    async fn get_runtime_debug_artifact(
        &self,
        input: &GetRuntimeDebugArtifactInput,
    ) -> anyhow::Result<Option<domain::RuntimeDebugArtifactRecord>> {
        let _ = input;
        anyhow::bail!("get_runtime_debug_artifact not implemented")
    }
    async fn get_data_model_side_effect_receipt(
        &self,
        workspace_id: Uuid,
        idempotency_key: &str,
    ) -> anyhow::Result<Option<domain::DataModelSideEffectReceiptRecord>> {
        let _ = (workspace_id, idempotency_key);
        anyhow::bail!("get_data_model_side_effect_receipt not implemented")
    }
    async fn claim_data_model_side_effect_receipt(
        &self,
        input: &UpsertDataModelSideEffectReceiptInput,
    ) -> anyhow::Result<DataModelSideEffectReceiptClaim> {
        let _ = input;
        anyhow::bail!("claim_data_model_side_effect_receipt not implemented")
    }
    async fn upsert_data_model_side_effect_receipt(
        &self,
        input: &UpsertDataModelSideEffectReceiptInput,
    ) -> anyhow::Result<domain::DataModelSideEffectReceiptRecord> {
        let _ = input;
        anyhow::bail!("upsert_data_model_side_effect_receipt not implemented")
    }
    async fn append_runtime_span(
        &self,
        input: &AppendRuntimeSpanInput,
    ) -> anyhow::Result<domain::RuntimeSpanRecord>;
    async fn append_runtime_event(
        &self,
        input: &AppendRuntimeEventInput,
    ) -> anyhow::Result<domain::RuntimeEventRecord>;
    async fn append_runtime_events(
        &self,
        inputs: &[AppendRuntimeEventInput],
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>> {
        let mut records = Vec::with_capacity(inputs.len());
        for input in inputs {
            records.push(self.append_runtime_event(input).await?);
        }
        Ok(records)
    }
    async fn append_runtime_item(
        &self,
        input: &AppendRuntimeItemInput,
    ) -> anyhow::Result<domain::RuntimeItemRecord>;
    async fn append_context_projection(
        &self,
        input: &AppendContextProjectionInput,
    ) -> anyhow::Result<domain::ContextProjectionRecord>;
    async fn put_canonical_runtime_content(
        &self,
        input: &PutCanonicalRuntimeContentInput,
    ) -> anyhow::Result<domain::CanonicalRuntimeContentRecord>;
    async fn append_context_version(
        &self,
        input: &AppendContextVersionInput,
    ) -> anyhow::Result<domain::ContextVersionRecord>;
    async fn bind_invocation_context(
        &self,
        input: &BindInvocationContextInput,
    ) -> anyhow::Result<domain::InvocationContextBindingRecord>;
    async fn append_provider_invocation_context(
        &self,
        input: &AppendProviderInvocationContextInput,
    ) -> anyhow::Result<domain::ContextVersionRecord>;
    async fn append_recovery_history(
        &self,
        input: &AppendRecoveryHistoryInput,
    ) -> anyhow::Result<domain::RecoveryHistoryRecord>;
    async fn convert_legacy_runtime_shadow_batch(
        &self,
        input: &ConvertLegacyRuntimeShadowBatchInput,
    ) -> anyhow::Result<ConvertLegacyRuntimeShadowBatchResult> {
        let _ = input;
        anyhow::bail!("convert_legacy_runtime_shadow_batch not implemented")
    }
    async fn rollback_legacy_runtime_shadow(
        &self,
        input: &RollbackLegacyRuntimeShadowInput,
    ) -> anyhow::Result<RollbackLegacyRuntimeShadowResult> {
        let _ = input;
        anyhow::bail!("rollback_legacy_runtime_shadow not implemented")
    }
    async fn load_runtime_context_content_lineage(
        &self,
        context_version_id: Uuid,
    ) -> anyhow::Result<Vec<RuntimeContextContentVersion>>;
    async fn persist_waiting_state(
        &self,
        input: &PersistWaitingStateInput,
    ) -> anyhow::Result<Option<PersistedWaitingState>>;
    async fn claim_runtime_event_deliveries(
        &self,
        input: &ClaimRuntimeEventDeliveriesInput,
    ) -> anyhow::Result<RuntimeEventDeliveryBatch> {
        let _ = input;
        anyhow::bail!("claim_runtime_event_deliveries not implemented")
    }
    async fn ack_runtime_event_delivery(
        &self,
        input: &AckRuntimeEventDeliveryInput,
    ) -> anyhow::Result<domain::RuntimeEventRecord> {
        let _ = input;
        anyhow::bail!("ack_runtime_event_delivery not implemented")
    }
    async fn release_runtime_event_delivery(
        &self,
        input: &ReleaseRuntimeEventDeliveryInput,
    ) -> anyhow::Result<domain::RuntimeEventRecord> {
        let _ = input;
        anyhow::bail!("release_runtime_event_delivery not implemented")
    }
    async fn mark_runtime_event_delivery_uncertain(
        &self,
        input: &MarkRuntimeEventDeliveryUncertainInput,
    ) -> anyhow::Result<domain::RuntimeEventRecord> {
        let _ = input;
        anyhow::bail!("mark_runtime_event_delivery_uncertain not implemented")
    }
    async fn acquire_resume_claim(
        &self,
        input: &AcquireResumeClaimInput,
    ) -> anyhow::Result<AcquireResumeClaimOutput>;
    async fn acquire_resume_claim_with_admission(
        &self,
        input: &AcquireResumeClaimInput,
        admission: &CallbackResumeAdmissionFence,
    ) -> anyhow::Result<AcquireResumeClaimOutput> {
        let _ = (input, admission);
        anyhow::bail!("fenced callback execution acquisition is unsupported")
    }
    async fn renew_resume_claim(&self, input: &RenewResumeClaimInput) -> anyhow::Result<bool>;
    async fn finish_resume_claim(
        &self,
        input: &FinishResumeClaimInput,
    ) -> anyhow::Result<ResumeClaimRecord>;
    async fn commit_tool_callback_results(
        &self,
        input: &CommitToolCallbackResultsInput,
    ) -> anyhow::Result<CommitToolCallbackResultsOutput> {
        let _ = input;
        anyhow::bail!("commit_tool_callback_results not implemented")
    }
    async fn commit_tool_callback_results_with_admission(
        &self,
        input: &CommitToolCallbackResultsInput,
        admission: &CallbackResumeAdmissionFence,
    ) -> anyhow::Result<CommitToolCallbackResultsOutput> {
        let _ = (input, admission);
        anyhow::bail!("fenced callback inbox commit is unsupported")
    }
    async fn append_usage_ledger(
        &self,
        input: &AppendUsageLedgerInput,
    ) -> anyhow::Result<domain::UsageLedgerRecord>;
    async fn append_cost_ledger(
        &self,
        input: &AppendCostLedgerInput,
    ) -> anyhow::Result<domain::CostLedgerRecord>;
    /// Implementations must commit usage and cost together, with no credit effects.
    async fn record_model_observation(
        &self,
        _input: &RecordModelObservationInput,
    ) -> anyhow::Result<RecordedModelObservation> {
        anyhow::bail!("atomic model observation is not configured")
    }
    /// Commit usage, cost, credit, session and required notifications atomically.
    /// Never fall back to independent appends: failed settlement must leave no
    /// partial usage/cost records behind.
    async fn finalize_model_billing(
        &self,
        _input: &FinalizeModelBillingInput,
    ) -> anyhow::Result<FinalizedModelBilling> {
        anyhow::bail!("atomic model billing finalization is not configured")
    }
    async fn append_credit_ledger(
        &self,
        input: &AppendCreditLedgerInput,
    ) -> anyhow::Result<domain::CreditLedgerRecord>;
    async fn append_billing_session(
        &self,
        input: &AppendBillingSessionInput,
    ) -> anyhow::Result<domain::BillingSessionRecord>;
    async fn model_billing_enabled_at(
        &self,
        workspace_id: Uuid,
    ) -> anyhow::Result<Option<OffsetDateTime>> {
        let _ = workspace_id;
        Ok(None)
    }
    async fn model_billing_match_pricing_rules(
        &self,
        provider_code: &str,
        upstream_model_id: &str,
        at: OffsetDateTime,
    ) -> anyhow::Result<Vec<crate::billing::PricingRule>> {
        let _ = (provider_code, upstream_model_id, at);
        Ok(Vec::new())
    }
    async fn model_billing_list_pricing_rules(
        &self,
        provider_code: &str,
        upstream_model_id: &str,
    ) -> anyhow::Result<Vec<crate::billing::PricingRule>> {
        let _ = (provider_code, upstream_model_id);
        Ok(Vec::new())
    }
    /// Snapshot the workspace switch and account charge setting, reserving in the
    /// same transaction when needed. Observation never creates an account.
    async fn model_billing_admit(
        &self,
        input: &ModelBillingAdmissionInput,
    ) -> anyhow::Result<ModelBillingAdmission> {
        if !self
            .model_billing_enabled_at(input.workspace_id)
            .await?
            .is_some_and(|at| input.started_at >= at)
        {
            return Ok(ModelBillingAdmission::Disabled);
        }
        anyhow::bail!("atomic model billing admission is not configured")
    }
    async fn model_billing_reserve_credit(
        &self,
        input: &ReserveCreditInput,
    ) -> anyhow::Result<CreditReservation> {
        let _ = input;
        anyhow::bail!("model billing reservation is not configured")
    }
    async fn model_billing_settle_credit(
        &self,
        input: &SettleCreditInput,
    ) -> anyhow::Result<CreditTransactionRecord> {
        let _ = input;
        anyhow::bail!("model billing settlement is not configured")
    }
    async fn model_billing_release_credit(
        &self,
        billing_session_id: Uuid,
        reason: &str,
    ) -> anyhow::Result<Option<CreditTransactionRecord>> {
        let _ = (billing_session_id, reason);
        anyhow::bail!("model billing release is not configured")
    }
    async fn model_billing_heartbeat_credit_reservation(
        &self,
        billing_session_id: Uuid,
        reservation_expires_at: OffsetDateTime,
    ) -> anyhow::Result<bool> {
        let _ = (billing_session_id, reservation_expires_at);
        anyhow::bail!("model billing reservation heartbeat is not configured")
    }
    async fn append_audit_hash(
        &self,
        flow_run_id: Uuid,
        fact_table: &str,
        fact_id: Uuid,
        payload: serde_json::Value,
    ) -> anyhow::Result<domain::AuditHashRecord>;
    async fn append_model_failover_attempt_ledger(
        &self,
        input: &AppendModelFailoverAttemptLedgerInput,
    ) -> anyhow::Result<domain::ModelFailoverAttemptLedgerRecord>;
    async fn link_usage_ledger_to_model_failover_attempt(
        &self,
        input: &LinkUsageLedgerToModelFailoverAttemptInput,
    ) -> anyhow::Result<domain::ModelFailoverAttemptLedgerRecord>;
    async fn append_capability_invocation(
        &self,
        input: &AppendCapabilityInvocationInput,
    ) -> anyhow::Result<domain::CapabilityInvocationRecord>;
    async fn list_runtime_spans(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::RuntimeSpanRecord>>;
    async fn list_runtime_events(
        &self,
        flow_run_id: Uuid,
        after_sequence: i64,
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>>;
    /// Reads only the replay anchor and a durable high watermark in production.
    /// Older runs without an anchor retain their legacy durable history.
    async fn get_runtime_event_replay_window(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<RuntimeEventReplayWindow>> {
        let records = self.list_runtime_events(flow_run_id, 0).await?;
        let Some(through_sequence) = records.iter().map(|event| event.sequence).max() else {
            return Ok(None);
        };
        let anchor = records
            .iter()
            .filter(|event| event.event_type == "runtime_stream_opened")
            .max_by_key(|event| event.sequence);
        Ok(Some(RuntimeEventReplayWindow {
            after_sequence: anchor.map_or(0, |event| event.sequence),
            through_sequence,
            generation_id: anchor
                .and_then(|event| event.payload["stream_generation_id"].as_str())
                .and_then(|value| Uuid::parse_str(value).ok()),
        }))
    }
    /// Commit evidence for a terminal projected by a separate business writer.
    /// The anchor excludes preceding terminals; generation identity also excludes
    /// delayed diagnostic terminals. Untagged synchronous business facts remain valid.
    async fn has_runtime_event_terminal_after(
        &self,
        flow_run_id: Uuid,
        after_sequence: i64,
        event_type: &str,
        generation_id: Uuid,
    ) -> anyhow::Result<bool> {
        let generation_id = generation_id.to_string();
        Ok(self
            .list_runtime_events(flow_run_id, after_sequence)
            .await?
            .iter()
            .any(|event| {
                event.event_type == event_type
                    && event
                        .payload
                        .get("stream_generation_id")
                        .is_none_or(|id| id.as_str() == Some(generation_id.as_str()))
            }))
    }
    /// Page durable facts in database sequence order. A local stream cursor is
    /// not a database cursor: resumed stream generations may restart at one.
    /// `through_sequence` freezes a known round boundary when supplied.
    async fn list_runtime_event_durable_page(
        &self,
        flow_run_id: Uuid,
        after_sequence: i64,
        through_sequence: Option<i64>,
        limit: usize,
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>> {
        let mut records = self
            .list_runtime_events(flow_run_id, after_sequence)
            .await?;
        records.retain(|event| through_sequence.is_none_or(|end| event.sequence <= end));
        records.sort_by_key(|event| event.sequence);
        records.truncate(limit.max(1));
        Ok(records)
    }
    /// Canonical original waiting recovery key and its next business stop, in one snapshot.
    /// Missing legacy anchors are explicit; diagnostic event payloads are not a fallback.
    async fn get_original_callback_waiting_boundary(
        &self,
        flow_run_id: Uuid,
        callback_task_id: Uuid,
    ) -> anyhow::Result<Option<RuntimeCallbackWaitingBoundary>> {
        let _ = (flow_run_id, callback_task_id);
        anyhow::bail!("get_original_callback_waiting_boundary not implemented")
    }
    async fn get_runtime_event_sequence_for_callback_task(
        &self,
        flow_run_id: Uuid,
        callback_task_id: Uuid,
    ) -> anyhow::Result<Option<i64>>;
    async fn list_runtime_event_backfill_page(
        &self,
        flow_run_id: Uuid,
        after_stream_sequence: i64,
        limit: usize,
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>> {
        let mut records = self
            .list_runtime_events(flow_run_id, after_stream_sequence)
            .await?;
        records.truncate(limit.max(1));
        Ok(records)
    }
    async fn list_runtime_items(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::RuntimeItemRecord>>;
    async fn list_context_projections(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::ContextProjectionRecord>>;
    async fn list_usage_ledger(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::UsageLedgerRecord>>;
    async fn list_model_failover_attempt_ledger(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::ModelFailoverAttemptLedgerRecord>>;
    async fn insert_model_provider_request_logs_batch(
        &self,
        records: &[ProviderRequestLogTask],
    ) -> anyhow::Result<()> {
        let _ = records;
        anyhow::bail!("insert_model_provider_request_logs_batch not implemented")
    }
    async fn list_model_provider_request_logs_page(
        &self,
        input: ListModelProviderRequestLogsPageInput,
    ) -> anyhow::Result<ModelProviderRequestLogsPage> {
        let _ = input;
        anyhow::bail!("list_model_provider_request_logs_page not implemented")
    }
    async fn delete_model_provider_request_logs(
        &self,
        input: DeleteModelProviderRequestLogsInput,
    ) -> anyhow::Result<u64> {
        let _ = input;
        anyhow::bail!("delete_model_provider_request_logs not implemented")
    }
    async fn clear_model_provider_request_logs_batch(
        &self,
        input: ClearModelProviderRequestLogsBatchInput,
    ) -> anyhow::Result<ClearModelProviderRequestLogsBatchResult> {
        let _ = input;
        anyhow::bail!("clear_model_provider_request_logs_batch not implemented")
    }
    async fn list_capability_invocations(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::CapabilityInvocationRecord>>;
    async fn list_application_runs(
        &self,
        application_id: Uuid,
    ) -> anyhow::Result<Vec<domain::ApplicationRunSummary>>;
    async fn list_application_runs_page(
        &self,
        application_id: Uuid,
        input: ListApplicationRunsPageInput,
    ) -> anyhow::Result<ApplicationRunSummaryPage>;
    /// Expand original log selections to their explicitly associated calls.
    /// Single-run detail exports keep using their original exact-run path.
    async fn expand_application_run_log_tasks(
        &self,
        application_id: Uuid,
        flow_run_ids: &[Uuid],
    ) -> anyhow::Result<Vec<Uuid>> {
        let _ = (application_id, flow_run_ids);
        anyhow::bail!("expand_application_run_log_tasks not implemented")
    }
    async fn list_application_run_logs_page(
        &self,
        application_id: Uuid,
        input: ListApplicationRunsPageInput,
    ) -> anyhow::Result<ApplicationRunLogSummaryPage> {
        let _ = (application_id, input);
        anyhow::bail!("list_application_run_logs_page not implemented")
    }
    /// The task row anchored by `task_run_id`; `None` for member runs.
    async fn get_application_run_log_task(
        &self,
        application_id: Uuid,
        task_run_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRunLogTask>> {
        let _ = (application_id, task_run_id);
        Ok(None)
    }
    async fn list_application_run_count_tokens_results(
        &self,
        flow_run_ids: &[Uuid],
    ) -> anyhow::Result<Vec<ApplicationRunCountTokensResult>> {
        let _ = flow_run_ids;
        anyhow::bail!("list_application_run_count_tokens_results not implemented")
    }
    async fn get_application_run_monitoring_report(
        &self,
        application_id: Uuid,
        input: GetApplicationRunMonitoringReportInput,
    ) -> anyhow::Result<ApplicationRunMonitoringReport> {
        let _ = (application_id, input);
        anyhow::bail!("get_application_run_monitoring_report not implemented")
    }
    async fn list_application_conversation_runs_page(
        &self,
        application_id: Uuid,
        input: ListApplicationConversationRunsPageInput,
    ) -> anyhow::Result<ApplicationConversationRunsPage> {
        let _ = (application_id, input);
        anyhow::bail!("list_application_conversation_runs_page not implemented")
    }
    async fn list_application_run_conversation_message_items_page(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        input: ListApplicationRunConversationMessageItemsPageInput,
    ) -> anyhow::Result<ApplicationRunConversationMessageItemsPage> {
        let _ = (application_id, flow_run_id, input);
        anyhow::bail!("list_application_run_conversation_message_items_page not implemented")
    }
    async fn get_application_run_conversation_current_item(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRunConversationMessageItem>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_application_run_conversation_current_item not implemented")
    }
    async fn get_application_run_detail(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRunDetail>>;
    async fn get_flow_run_metadata(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<FlowRunMetadataReadModel>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_flow_run_metadata not implemented")
    }

    async fn get_application_run_overview(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<ApplicationRunOverviewReadModel>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_application_run_overview not implemented")
    }
    async fn get_application_run_resume_timeline(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<ApplicationRunResumeTimelineReadModel>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_application_run_resume_timeline not implemented")
    }
    async fn get_application_run_resume_timeline_summary(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<ApplicationRunResumeTimelineSummaryReadModel>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_application_run_resume_timeline_summary not implemented")
    }
    async fn list_application_run_trace_checkpoints(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        node_run_ids: Vec<Uuid>,
    ) -> anyhow::Result<Vec<domain::CheckpointRecord>> {
        let _ = (application_id, flow_run_id, node_run_ids);
        anyhow::bail!("list_application_run_trace_checkpoints not implemented")
    }
    async fn list_application_run_trace_events(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        node_run_ids: Vec<Uuid>,
    ) -> anyhow::Result<Vec<domain::RunEventRecord>> {
        let _ = (application_id, flow_run_id, node_run_ids);
        anyhow::bail!("list_application_run_trace_events not implemented")
    }
    async fn get_application_run_trace_projection_source(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRunTraceProjectionSource>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_application_run_trace_projection_source not implemented")
    }
    async fn get_application_run_trace_projection_source_watermark(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Option<String>> {
        let _ = (application_id, flow_run_id);
        anyhow::bail!("get_application_run_trace_projection_source_watermark not implemented")
    }
    async fn replace_application_run_trace_projection(
        &self,
        input: &ReplaceApplicationRunTraceProjectionInput,
    ) -> anyhow::Result<()> {
        let _ = input;
        anyhow::bail!("replace_application_run_trace_projection not implemented")
    }
    async fn upsert_application_run_trace_projection_status(
        &self,
        input: &UpsertApplicationRunTraceProjectionStatusInput,
    ) -> anyhow::Result<()> {
        let _ = input;
        anyhow::bail!("upsert_application_run_trace_projection_status not implemented")
    }
    async fn get_application_run_trace_projection_status(
        &self,
        flow_run_id: Uuid,
        projection_version: i32,
    ) -> anyhow::Result<Option<domain::ApplicationRunTraceProjectionStatusRecord>> {
        let _ = (flow_run_id, projection_version);
        anyhow::bail!("get_application_run_trace_projection_status not implemented")
    }
    /// Settle one due conversation read model without changing execution state.
    async fn settle_next_application_log_projection(&self) -> anyhow::Result<bool> {
        anyhow::bail!("settle_next_application_log_projection not implemented")
    }
    async fn claim_application_run_trace_refresh(
        &self,
    ) -> anyhow::Result<Option<ApplicationRunTraceRefreshJob>> {
        anyhow::bail!("claim_application_run_trace_refresh not implemented")
    }
    async fn finish_application_run_trace_refresh(
        &self,
        job: &ApplicationRunTraceRefreshJob,
        succeeded: bool,
    ) -> anyhow::Result<()> {
        let _ = (job, succeeded);
        anyhow::bail!("finish_application_run_trace_refresh not implemented")
    }
    async fn get_application_run_trace_read_status(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        projection_version: i32,
    ) -> anyhow::Result<Option<domain::ApplicationRunTraceProjectionStatusRecord>> {
        let _ = (application_id, flow_run_id, projection_version);
        anyhow::bail!("get_application_run_trace_read_status not implemented")
    }
    async fn list_application_run_trace_roots(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::ApplicationRunTraceNodeRecord>> {
        let _ = flow_run_id;
        anyhow::bail!("list_application_run_trace_roots not implemented")
    }
    async fn get_application_run_trace_statistics(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<ApplicationRunTraceProjectionStatistics> {
        let _ = flow_run_id;
        anyhow::bail!("get_application_run_trace_statistics not implemented")
    }
    async fn list_application_run_trace_children_page(
        &self,
        input: ListApplicationRunTraceChildrenPageInput,
    ) -> anyhow::Result<ListApplicationRunTraceChildrenPage> {
        let _ = input;
        anyhow::bail!("list_application_run_trace_children_page not implemented")
    }
    async fn get_application_run_trace_node(
        &self,
        flow_run_id: Uuid,
        trace_node_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRunTraceNodeRecord>> {
        let _ = (flow_run_id, trace_node_id);
        anyhow::bail!("get_application_run_trace_node not implemented")
    }
    async fn get_application_run_trace_node_by_locator(
        &self,
        flow_run_id: Uuid,
        stable_locator: &str,
    ) -> anyhow::Result<Option<domain::ApplicationRunTraceNodeRecord>> {
        let _ = (flow_run_id, stable_locator);
        anyhow::bail!("get_application_run_trace_node_by_locator not implemented")
    }
    async fn get_application_run_trace_node_content(
        &self,
        flow_run_id: Uuid,
        trace_node_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRunTraceNodeContentRecord>> {
        let _ = (flow_run_id, trace_node_id);
        anyhow::bail!("get_application_run_trace_node_content not implemented")
    }
    async fn list_application_run_trace_node_run_sections(
        &self,
        flow_run_id: Uuid,
        node_run_ids: Vec<Uuid>,
        section: &str,
    ) -> anyhow::Result<Vec<domain::NodeRunRecord>> {
        let _ = (flow_run_id, node_run_ids, section);
        anyhow::bail!("list_application_run_trace_node_run_sections not implemented")
    }
    async fn list_trace_enrichment_events(
        &self,
        flow_run_id: Uuid,
    ) -> anyhow::Result<Vec<domain::RuntimeEventRecord>> {
        let _ = flow_run_id;
        anyhow::bail!("list_trace_enrichment_events not implemented")
    }
    async fn list_application_run_trace_node_run_details(
        &self,
        flow_run_id: Uuid,
        node_run_ids: Vec<Uuid>,
    ) -> anyhow::Result<Vec<domain::NodeRunRecord>> {
        let _ = (flow_run_id, node_run_ids);
        anyhow::bail!("list_application_run_trace_node_run_details not implemented")
    }
    async fn get_run_node_last_run(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        node_id: &str,
    ) -> anyhow::Result<Option<domain::NodeLastRun>>;
    async fn get_latest_node_run(
        &self,
        application_id: Uuid,
        node_id: &str,
    ) -> anyhow::Result<Option<domain::NodeLastRun>>;
}
