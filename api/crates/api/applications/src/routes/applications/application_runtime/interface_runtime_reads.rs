mod log_queries;
mod managed_projection;
mod trajectory;

use std::sync::Arc;

use control_plane::{
    application::{ApplicationOperation as Operation, ApplicationService},
    errors::ControlPlaneError,
    ports::{
        CacheStore, GetApplicationRunMonitoringReportInput,
        ListApplicationConversationRunsPageInput,
        ListApplicationRunConversationMessageItemsPageInput,
        ListApplicationRunTraceChildrenPageInput, ListApplicationRunsPageInput,
        OrchestrationRuntimeRepository,
    },
};
use interface_runtime::{InterfaceContract, UserPrincipal};
use storage_durable_postgres::MainDurableStore;
use time::OffsetDateTime;
use uuid::Uuid;

use super::*;
use crate::{
    error_response::ApiError,
    routes::console_interface::{
        self, ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
        ConsoleInterfaceTargetError,
    },
    runtime_activity::ApplicationRuntimeActivityTracker,
};

pub(crate) enum ApplicationRuntimeReadsInput {
    CurrentContext {
        context: crate::mcp_client_context::McpClientContext,
    },
    QueryFields,
    QueryConversations {
        query: log_query::LogConversationsQuery,
    },
    RecordTraceTree {
        application_id: Uuid,
        record_id: Uuid,
    },
    RecordTraceChildren {
        application_id: Uuid,
        record_id: Uuid,
        trace_node_id: Uuid,
        query: record_trace::RecordTraceChildrenQuery,
    },
    QueryRecords {
        query: log_query::LogRecordsQuery,
    },
    RecordInstructions {
        application_id: Uuid,
        record_id: Uuid,
    },
    QueryConversationTrajectory {
        application_id: Uuid,
        log_conversation_id: Uuid,
        query: log_query::conversation_trajectory::ConversationTrajectoryQuery,
    },
    ConversationTrajectorySection {
        application_id: Uuid,
        log_conversation_id: Uuid,
        step_id: Uuid,
        query: log_query::conversation_trajectory::ConversationTrajectorySectionQuery,
    },
    QueryRecordTrajectory {
        application_id: Uuid,
        record_id: Uuid,
        query: log_query::TrajectoryQuery,
    },
    RecordConversationPage {
        application_id: Uuid,
        record_id: Uuid,
        query: provider_trajectory::RecordConversationQuery,
    },
    GetRecord {
        application_id: Uuid,
        record_id: Uuid,
    },
    RecordClientTrajectoryPage {
        application_id: Uuid,
        record_id: Uuid,
        query: provider_trajectory::RecordClientTrajectoryQuery,
    },
    RecordClientTrajectorySection {
        application_id: Uuid,
        record_id: Uuid,
        step_id: Uuid,
        query: provider_trajectory::ClientTrajectoryQuery,
    },
    WorkflowTrajectoryPage {
        application_id: Uuid,
        run_id: Uuid,
        query: control_plane::ports::WorkflowTrajectoryQuery,
    },
    WorkflowTrajectoryBody {
        application_id: Uuid,
        run_id: Uuid,
        event_id: String,
    },
    ClientTrajectoryPage {
        application_id: Uuid,
        run_id: Uuid,
        query: provider_trajectory::ClientTrajectoryQuery,
    },
    ClientTrajectorySection {
        application_id: Uuid,
        run_id: Uuid,
        step_id: Uuid,
        query: provider_trajectory::ClientTrajectoryQuery,
    },
    RunTrajectoryPage {
        application_id: Uuid,
        run_id: Uuid,
        query: provider_trajectory::ProviderTrajectoryQuery,
    },
    RunPayload {
        application_id: Uuid,
        run_id: Uuid,
        section: control_plane::ports::ApplicationRunPayloadSection,
    },
    TrajectoryPage {
        application_id: Uuid,
        run_id: Uuid,
        node_run_id: Uuid,
        query: provider_trajectory::ProviderTrajectoryQuery,
    },
    TrajectoryBody {
        application_id: Uuid,
        run_id: Uuid,
        node_run_id: Uuid,
        event_id: Uuid,
        query: provider_trajectory::ProviderTrajectoryQuery,
    },
    ListRuns {
        application_id: Uuid,
        query: ApplicationRunsQuery,
    },
    ListConversationMessages {
        application_id: Uuid,
        conversation_id: String,
        query: ApplicationConversationMessagesQuery,
    },
    ListRunConversationMessages {
        application_id: Uuid,
        run_id: Uuid,
        query: ApplicationConversationMessagesQuery,
    },
    GetRunOverview {
        application_id: Uuid,
        run_id: Uuid,
    },
    GetTraceTree {
        application_id: Uuid,
        run_id: Uuid,
    },
    GetTraceChildren {
        application_id: Uuid,
        run_id: Uuid,
        query: ApplicationRunTraceNodeChildrenQuery,
    },
    GetResumeTimeline {
        application_id: Uuid,
        run_id: Uuid,
    },
    GetResumeTimelineSummary {
        application_id: Uuid,
        run_id: Uuid,
    },
    GetRunNodeLastRun {
        application_id: Uuid,
        run_id: Uuid,
        node_id: String,
    },
    GetMonitoringReport {
        application_id: Uuid,
        query: application_monitoring::ApplicationRunMonitoringQuery,
    },
    GetRuntimeActivity {
        application_id: Uuid,
    },
    GetRuntimeDebugStream {
        application_id: Uuid,
        run_id: Uuid,
        query: RuntimeDebugStreamQuery,
    },
    GetNodeLastRun {
        application_id: Uuid,
        node_id: String,
    },
}

pub(crate) enum ApplicationRuntimeReadsOutput {
    CurrentContext(log_query::current_context::CurrentRunContextResponse),
    QueryFields(log_query::QueryFields),
    Conversations(control_plane::ports::ApplicationLogConversationsPage),
    RecordTraceTree(control_plane::ports::ApplicationLogRecordTraceTree),
    RecordTraceChildren(control_plane::ports::ApplicationLogRecordTraceChildren),
    Records(control_plane::ports::ApplicationLogRecordsPage),
    RecordTrajectoryQuery(control_plane::ports::RecordClientTrajectoryQueryPage),
    RecordInstructions(log_query::RecordedInstructions),
    ConversationTrajectoryQuery(control_plane::ports::ConversationClientTrajectoryQueryPage),
    RecordClientTrajectoryPage(control_plane::ports::RecordClientTrajectoryPage),
    Record(control_plane::ports::ApplicationLogRecordOverview),
    RecordConversationPage(control_plane::ports::ApplicationLogRecordConversationPage),
    WorkflowTrajectoryPage(control_plane::ports::WorkflowTrajectoryPage),
    WorkflowTrajectoryBody(control_plane::ports::WorkflowTrajectoryBody),
    ClientTrajectoryPage(control_plane::ports::ClientTrajectoryPage),
    ClientTrajectorySection(control_plane::ports::ClientTrajectorySection),
    RunPayload(serde_json::Value),
    TrajectoryPage(control_plane::ports::ProviderTrajectoryPage),
    TrajectoryBody(control_plane::ports::ProviderTrajectoryBody),
    Runs(FlowRunSummaryPageResponse),
    ConversationMessages(ApplicationConversationMessagesPageResponse),
    RunOverview(ApplicationRunOverviewResponse),
    TraceTree(ApplicationRunTraceTreeResponse),
    TraceChildren(ApplicationRunTraceNodeChildrenResponse),
    ResumeTimeline(ApplicationRunResumeTimelineResponse),
    ResumeTimelineSummary(ApplicationRunResumeTimelineSummaryResponse),
    RunNodeLastRun(Option<NodeLastRunResponse>),
    MonitoringReport(application_monitoring::ApplicationRunMonitoringReportResponse),
    RuntimeActivity(crate::runtime_activity::ApplicationRuntimeActivitySnapshot),
    RuntimeDebugStream(RuntimeDebugStreamResponse),
    NodeLastRun(Option<NodeLastRunResponse>),
}

struct ApplicationRuntimeReadsAdapter {
    store: MainDurableStore,
    cache: Arc<dyn CacheStore>,
    runtime_activity: Arc<ApplicationRuntimeActivityTracker>,
    process_started_at: OffsetDateTime,
    file_storage_registry: Arc<storage_object::FileStorageDriverRegistry>,
}

pub(crate) fn runtime_reads_port(
    store: MainDurableStore,
    cache: Arc<dyn CacheStore>,
    runtime_activity: Arc<ApplicationRuntimeActivityTracker>,
    process_started_at: OffsetDateTime,
    file_storage_registry: Arc<storage_object::FileStorageDriverRegistry>,
) -> Arc<dyn ConsoleInterfacePort<ApplicationRuntimeReadsInput, ApplicationRuntimeReadsOutput>> {
    Arc::new(ApplicationRuntimeReadsAdapter {
        store,
        cache,
        runtime_activity,
        process_started_at,
        file_storage_registry,
    })
}

impl ApplicationRuntimeReadsAdapter {
    async fn trace_projection_status(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> Result<domain::ApplicationRunTraceProjectionStatusRecord, ApiError> {
        read_application_run_trace_projection_status(&self.store, application_id, flow_run_id).await
    }

    async fn resume_timeline(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        run_id: Uuid,
    ) -> Result<ApplicationRunResumeTimelineResponse, ApiError> {
        application_for_operation(
            &self.store,
            actor,
            application_id,
            Operation::GetApplicationRunResumeTimeline,
        )
        .await?;
        let timeline = <_ as OrchestrationRuntimeRepository>::get_application_run_resume_timeline(
            &self.store,
            application_id,
            run_id,
        )
        .await?
        .ok_or(ControlPlaneError::NotFound("flow_run"))?;
        Ok(ApplicationRunResumeTimelineResponse {
            flow_run: to_flow_run_response(timeline.flow_run),
            callback_tasks: timeline
                .callback_tasks
                .into_iter()
                .map(to_callback_task_response)
                .collect(),
            events: timeline
                .events
                .into_iter()
                .map(to_run_event_response)
                .collect(),
        })
    }

    async fn resume_timeline_summary(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        run_id: Uuid,
    ) -> Result<ApplicationRunResumeTimelineSummaryResponse, ApiError> {
        application_for_operation(
            &self.store,
            actor,
            application_id,
            Operation::GetApplicationRunResumeTimelineSummary,
        )
        .await?;
        let timeline =
            <_ as OrchestrationRuntimeRepository>::get_application_run_resume_timeline_summary(
                &self.store,
                application_id,
                run_id,
            )
            .await?
            .ok_or(ControlPlaneError::NotFound("flow_run"))?;
        Ok(ApplicationRunResumeTimelineSummaryResponse {
            flow_run_status: timeline.flow_run_status.as_str().to_string(),
            callback_tasks: timeline
                .callback_tasks
                .into_iter()
                .map(|task| ApplicationRunResumeCallbackSummaryResponse {
                    id: task.id.to_string(),
                    callback_kind: task.callback_kind,
                    status: task.status.as_str().to_string(),
                    created_at: application_logs::format_time(task.created_at),
                    completed_at: application_logs::format_optional_time(task.completed_at),
                })
                .collect(),
            events: timeline
                .events
                .into_iter()
                .map(|event| ApplicationRunResumeEventSummaryResponse {
                    id: event.id.to_string(),
                    event_type: event.event_type,
                    description: event.description,
                    created_at: application_logs::format_time(event.created_at),
                })
                .collect(),
        })
    }

    async fn run_node_last_run(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        run_id: Uuid,
        node_id: String,
    ) -> Result<Option<NodeLastRunResponse>, ApiError> {
        application_for_operation(
            &self.store,
            actor,
            application_id,
            Operation::GetApplicationRunNodeLastRun,
        )
        .await?;
        let Some(last_run) = <_ as OrchestrationRuntimeRepository>::get_run_node_last_run(
            &self.store,
            application_id,
            run_id,
            &node_id,
        )
        .await?
        else {
            if <_ as OrchestrationRuntimeRepository>::get_flow_run_metadata(
                &self.store,
                application_id,
                run_id,
            )
            .await?
            .is_none()
            {
                return Err(ControlPlaneError::NotFound("flow_run").into());
            }
            return Ok(None);
        };
        let runtime_events = <_ as OrchestrationRuntimeRepository>::list_trace_enrichment_events(
            &self.store,
            run_id,
        )
        .await?;
        Ok(Some(to_node_last_run_response(
            enrich_node_last_run_visible_internal_llm_route_traces(last_run, &runtime_events),
        )))
    }

    async fn monitoring_report(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        query: application_monitoring::ApplicationRunMonitoringQuery,
    ) -> Result<application_monitoring::ApplicationRunMonitoringReportResponse, ApiError> {
        application_for_operation(
            &self.store,
            actor,
            application_id,
            Operation::GetApplicationRunMonitoringReport,
        )
        .await?;
        let started_from =
            application_monitoring::parse_optional_time(query.from.as_deref(), "from")?
                .or_else(|| application_monitoring::default_started_from(&query));
        let started_to = application_monitoring::parse_optional_time(query.to.as_deref(), "to")?
            .or_else(|| Some(time::OffsetDateTime::now_utc()));
        if started_from
            .zip(started_to)
            .is_some_and(|(from, to)| from >= to)
        {
            return Err(ControlPlaneError::InvalidInput("time_range").into());
        }
        let bucket = application_monitoring::normalize_monitoring_bucket(
            query.bucket.as_deref(),
            query.time_range_days,
        );
        let report = <_ as OrchestrationRuntimeRepository>::get_application_run_monitoring_report(
            &self.store,
            application_id,
            GetApplicationRunMonitoringReportInput {
                started_from,
                started_to,
                bucket: bucket.to_string(),
                slow_run_threshold_ms: application_monitoring::SLOW_RUN_THRESHOLD_MS,
            },
        )
        .await?;
        Ok(application_monitoring::to_report_response(
            report,
            application_monitoring::ApplicationRunMonitoringMetaResponse {
                started_from: started_from.map(application_logs::format_time),
                started_to: started_to.map(application_logs::format_time),
                bucket: bucket.to_string(),
                slow_run_threshold_ms: application_monitoring::SLOW_RUN_THRESHOLD_MS,
            },
        ))
    }

    async fn runtime_debug_stream(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        run_id: Uuid,
        query: RuntimeDebugStreamQuery,
    ) -> Result<RuntimeDebugStreamResponse, ApiError> {
        application_for_operation(
            &self.store,
            actor,
            application_id,
            Operation::GetRuntimeDebugStream,
        )
        .await?;
        <_ as OrchestrationRuntimeRepository>::get_flow_run(&self.store, application_id, run_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("flow_run"))?;

        let page_size = runtime_debug_stream_page_size(query.limit);
        let from_sequence = query.from_sequence.unwrap_or(0).max(0);
        let mut records = <_ as OrchestrationRuntimeRepository>::list_runtime_event_backfill_page(
            &self.store,
            run_id,
            from_sequence,
            page_size + 1,
        )
        .await?;
        let has_more = records.len() > page_size;
        if has_more {
            records.truncate(page_size);
        }
        let next_sequence = records
            .last()
            .map(debug_run_stream::durable_event_stream_sequence);
        let parts = records
            .iter()
            .filter_map(|event| {
                control_plane::runtime_observability::debug_read_model::fold_event_to_debug_part(
                    run_id, event,
                )
            })
            .map(to_runtime_debug_stream_part_response)
            .collect();
        Ok(RuntimeDebugStreamResponse {
            parts,
            page_size: i64::try_from(page_size).unwrap_or(i64::MAX),
            next_sequence,
            has_more,
        })
    }

    async fn node_last_run(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        node_id: String,
    ) -> Result<Option<NodeLastRunResponse>, ApiError> {
        application_for_operation(
            &self.store,
            actor,
            application_id,
            Operation::GetNodeLastRun,
        )
        .await?;
        let Some(last_run) = <_ as OrchestrationRuntimeRepository>::get_latest_node_run(
            &self.store,
            application_id,
            &node_id,
        )
        .await?
        else {
            return Ok(None);
        };
        let runtime_events = <_ as OrchestrationRuntimeRepository>::list_trace_enrichment_events(
            &self.store,
            last_run.flow_run.id,
        )
        .await?;
        Ok(Some(to_node_last_run_response(
            enrich_node_last_run_visible_internal_llm_route_traces(last_run, &runtime_events),
        )))
    }

    async fn execute_inner(
        &self,
        principal: &UserPrincipal,
        input: ApplicationRuntimeReadsInput,
    ) -> Result<ApplicationRuntimeReadsOutput, ApiError> {
        let actor = principal.actor();
        match input {
            ApplicationRuntimeReadsInput::CurrentContext { context } => {
                Ok(ApplicationRuntimeReadsOutput::CurrentContext(
                    self.current_run_context(actor, context).await?,
                ))
            }
            ApplicationRuntimeReadsInput::QueryFields => {
                self.log_visibility(actor, Operation::GetQueryFields, None)
                    .await?;
                Ok(ApplicationRuntimeReadsOutput::QueryFields(
                    log_query::QueryFields::default(),
                ))
            }
            ApplicationRuntimeReadsInput::QueryConversations { query } => {
                Ok(ApplicationRuntimeReadsOutput::Conversations(
                    self.query_log_conversations(actor, query).await?,
                ))
            }
            ApplicationRuntimeReadsInput::RecordTraceTree {
                application_id,
                record_id,
            } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::GetRecordTraceTree,
                )
                .await?;
                Ok(ApplicationRuntimeReadsOutput::RecordTraceTree(
                    self.store
                        .application_log_record_trace_tree(application_id, record_id)
                        .await?,
                ))
            }
            ApplicationRuntimeReadsInput::RecordTraceChildren {
                application_id,
                record_id,
                trace_node_id,
                query,
            } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::ListRecordTraceChildren,
                )
                .await?;
                let page_size = query.page_size.unwrap_or(50);
                if page_size < 1 || page_size.checked_add(1).is_none() {
                    return Err(ControlPlaneError::InvalidInput(
                        "page_size must be positive without lookahead overflow",
                    )
                    .into());
                }
                Ok(ApplicationRuntimeReadsOutput::RecordTraceChildren(
                    self.store
                        .application_log_record_trace_children(
                            application_id,
                            record_id,
                            trace_node_id,
                            query.cursor,
                            page_size,
                        )
                        .await?,
                ))
            }
            ApplicationRuntimeReadsInput::QueryRecords { query } => Ok(
                ApplicationRuntimeReadsOutput::Records(self.query_log_records(actor, query).await?),
            ),
            ApplicationRuntimeReadsInput::RecordInstructions {
                application_id,
                record_id,
            } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::GetLogRecordInstructions,
                )
                .await?;
                let items = self
                    .store
                    .agent_log_instructions(application_id, record_id)
                    .await?
                    .ok_or(ControlPlaneError::NotFound("log_record"))?;
                Ok(ApplicationRuntimeReadsOutput::RecordInstructions(
                    log_query::RecordedInstructions {
                        items: items
                            .into_iter()
                            .map(|item| log_query::RecordedInstruction {
                                record_id: item.record_id,
                                sequence: item.sequence,
                                kind: item.kind,
                                content: item.content,
                            })
                            .collect(),
                    },
                ))
            }
            ApplicationRuntimeReadsInput::QueryConversationTrajectory {
                application_id,
                log_conversation_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::ConversationTrajectoryQuery(
                self.query_conversation_trajectory(
                    actor,
                    application_id,
                    log_conversation_id,
                    query,
                )
                .await?,
            )),
            ApplicationRuntimeReadsInput::ConversationTrajectorySection {
                application_id,
                log_conversation_id,
                step_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::ClientTrajectorySection(
                self.conversation_trajectory_section(
                    actor,
                    application_id,
                    log_conversation_id,
                    step_id,
                    query,
                )
                .await?,
            )),
            ApplicationRuntimeReadsInput::QueryRecordTrajectory {
                application_id,
                record_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::RecordTrajectoryQuery(
                self.query_record_trajectory(actor, application_id, record_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::RecordConversationPage {
                application_id,
                record_id,
                query,
            } => {
                let app = application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::ListRecordConversationMessages,
                )
                .await?;
                let mut page = self
                    .store
                    .application_log_record_conversation_page(
                        application_id,
                        record_id,
                        query.before,
                        query.after,
                        query.limit.unwrap_or(5),
                    )
                    .await?;
                // A transcript grant alone does not authorize reading instruction bodies.
                if page.items.iter().any(|item| item.source_kind == "imported") {
                    let access = ApplicationService::new(self.store.for_actor(actor.clone()))
                        .visibility_plan_for_actor(actor, Operation::GetLogRecordInstructions)
                        .await;
                    let allowed = match access {
                        Ok(plan) => app.kind().is_some_and(|kind| {
                            plan.allows_application(actor.user_id, app.id, app.created_by, kind)
                        }),
                        Err(error)
                            if matches!(
                                error.downcast_ref::<ControlPlaneError>(),
                                Some(ControlPlaneError::PermissionDenied(_))
                            ) =>
                        {
                            false
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if allowed {
                        self.store
                            .include_agent_log_instructions(application_id, &mut page.items)
                            .await?;
                    }
                }
                Ok(ApplicationRuntimeReadsOutput::RecordConversationPage(page))
            }
            ApplicationRuntimeReadsInput::GetRecord {
                application_id,
                record_id,
            } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::GetLogRecord,
                )
                .await?;
                Ok(ApplicationRuntimeReadsOutput::Record(
                    self.store
                        .application_log_record(application_id, record_id)
                        .await?
                        .ok_or(ControlPlaneError::NotFound("log_record"))?,
                ))
            }
            ApplicationRuntimeReadsInput::RecordClientTrajectoryPage {
                application_id,
                record_id,
                query,
            } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::ListRecordClientTrajectory,
                )
                .await?;
                Ok(ApplicationRuntimeReadsOutput::RecordClientTrajectoryPage(
                    self.store
                        .record_client_trajectory_page(
                            application_id,
                            record_id,
                            query.cursor,
                            query.limit.unwrap_or(50),
                        )
                        .await?,
                ))
            }
            ApplicationRuntimeReadsInput::RecordClientTrajectorySection {
                application_id,
                record_id,
                step_id,
                query,
            } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::GetRecordClientTrajectorySection,
                )
                .await?;
                Ok(ApplicationRuntimeReadsOutput::ClientTrajectorySection(
                    self.store
                        .record_client_trajectory_section(
                            application_id,
                            record_id,
                            step_id,
                            query.section.as_deref().unwrap_or("overview"),
                            query.cursor,
                            query.limit.unwrap_or(8),
                        )
                        .await?
                        .ok_or(ControlPlaneError::NotFound("client_trajectory_section"))?,
                ))
            }
            ApplicationRuntimeReadsInput::WorkflowTrajectoryPage {
                application_id,
                run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::WorkflowTrajectoryPage(
                self.workflow_trajectory_page(actor, application_id, run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::WorkflowTrajectoryBody {
                application_id,
                run_id,
                event_id,
            } => Ok(ApplicationRuntimeReadsOutput::WorkflowTrajectoryBody(
                self.workflow_trajectory_body(actor, application_id, run_id, &event_id)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::ClientTrajectoryPage {
                application_id,
                run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::ClientTrajectoryPage(
                self.client_trajectory_page(actor, application_id, run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::ClientTrajectorySection {
                application_id,
                run_id,
                step_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::ClientTrajectorySection(
                self.client_trajectory_section(actor, application_id, run_id, step_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::RunTrajectoryPage {
                application_id,
                run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::TrajectoryPage(
                self.run_trajectory_page(actor, application_id, run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::RunPayload {
                application_id,
                run_id,
                section,
            } => Ok(ApplicationRuntimeReadsOutput::RunPayload(
                self.run_payload(actor, application_id, run_id, section)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::TrajectoryPage {
                application_id,
                run_id,
                node_run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::TrajectoryPage(
                self.trajectory_page(actor, application_id, run_id, node_run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::TrajectoryBody {
                application_id,
                run_id,
                node_run_id,
                event_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::TrajectoryBody(
                self.trajectory_body(actor, application_id, run_id, node_run_id, event_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::ListRuns {
                application_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::Runs(
                self.list_runs(actor, application_id, query).await?,
            )),
            ApplicationRuntimeReadsInput::ListConversationMessages {
                application_id,
                conversation_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::ConversationMessages(
                self.conversation_messages(actor, application_id, conversation_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::ListRunConversationMessages {
                application_id,
                run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::ConversationMessages(
                self.run_conversation_messages(actor, application_id, run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::GetRunOverview {
                application_id,
                run_id,
            } => Ok(ApplicationRuntimeReadsOutput::RunOverview(
                self.run_overview(actor, application_id, run_id).await?,
            )),
            ApplicationRuntimeReadsInput::GetTraceTree {
                application_id,
                run_id,
            } => Ok(ApplicationRuntimeReadsOutput::TraceTree(
                self.trace_tree(actor, application_id, run_id).await?,
            )),
            ApplicationRuntimeReadsInput::GetTraceChildren {
                application_id,
                run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::TraceChildren(
                self.trace_children(actor, application_id, run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::GetResumeTimeline {
                application_id,
                run_id,
            } => Ok(ApplicationRuntimeReadsOutput::ResumeTimeline(
                self.resume_timeline(actor, application_id, run_id).await?,
            )),
            ApplicationRuntimeReadsInput::GetResumeTimelineSummary {
                application_id,
                run_id,
            } => Ok(ApplicationRuntimeReadsOutput::ResumeTimelineSummary(
                self.resume_timeline_summary(actor, application_id, run_id)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::GetRunNodeLastRun {
                application_id,
                run_id,
                node_id,
            } => Ok(ApplicationRuntimeReadsOutput::RunNodeLastRun(
                self.run_node_last_run(actor, application_id, run_id, node_id)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::GetMonitoringReport {
                application_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::MonitoringReport(
                self.monitoring_report(actor, application_id, query).await?,
            )),
            ApplicationRuntimeReadsInput::GetRuntimeActivity { application_id } => {
                application_for_operation(
                    &self.store,
                    actor,
                    application_id,
                    Operation::GetApplicationRuntimeActivity,
                )
                .await?;
                Ok(ApplicationRuntimeReadsOutput::RuntimeActivity(
                    self.runtime_activity
                        .snapshot(application_id, self.process_started_at)
                        .await,
                ))
            }
            ApplicationRuntimeReadsInput::GetRuntimeDebugStream {
                application_id,
                run_id,
                query,
            } => Ok(ApplicationRuntimeReadsOutput::RuntimeDebugStream(
                self.runtime_debug_stream(actor, application_id, run_id, query)
                    .await?,
            )),
            ApplicationRuntimeReadsInput::GetNodeLastRun {
                application_id,
                node_id,
            } => Ok(ApplicationRuntimeReadsOutput::NodeLastRun(
                self.node_last_run(actor, application_id, node_id).await?,
            )),
        }
    }
}

impl ConsoleInterfacePort<ApplicationRuntimeReadsInput, ApplicationRuntimeReadsOutput>
    for ApplicationRuntimeReadsAdapter
{
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: ApplicationRuntimeReadsInput,
    ) -> ConsoleInterfaceFuture<'a, ApplicationRuntimeReadsOutput> {
        Box::pin(async move {
            self.execute_inner(principal, input)
                .await
                .map_err(ConsoleInterfaceTargetError)
        })
    }
}

pub(crate) const DECLARATIONS: &[ConsoleInterfaceDeclaration] = &[
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.conversations.query", binding_id:"http.console.applications.runtime.conversations.query.v1", method:"POST", path:"/api/console/applications/logs/conversations/query", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.trace-tree.get", binding_id:"http.console.applications.runtime.record.trace-tree.get.v1", method:"GET", path:"/api/console/applications/:id/logs/records/:record_id/trace-tree", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.trace-tree.children.list", binding_id:"http.console.applications.runtime.record.trace-tree.children.list.v1", method:"GET", path:"/api/console/applications/:id/logs/records/:record_id/trace-tree/:trace_node_id/children", mutating:false },

    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.current-context.get", binding_id:"http.console.applications.runtime.current-context.get.v1", method:"GET", path:"/api/console/applications/logs/current-context", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record-instructions.get", binding_id:"http.console.applications.runtime.record-instructions.get.v1", method:"GET", path:"/api/console/applications/:id/logs/records/:record_id/instructions", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.conversation-trajectory.query", binding_id:"http.console.applications.runtime.conversation-trajectory.query.v1", method:"POST", path:"/api/console/applications/:id/logs/conversations/:log_conversation_id/client-trajectory/query", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.conversation-trajectory.section", binding_id:"http.console.applications.runtime.conversation-trajectory.section.v1", method:"GET", path:"/api/console/applications/:id/logs/conversations/:log_conversation_id/client-trajectory/:step_id", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.records.query-fields", binding_id:"http.console.applications.runtime.records.query-fields.v1", method:"GET", path:"/api/console/applications/logs/query-fields", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.records.query", binding_id:"http.console.applications.runtime.records.query.v1", method:"POST", path:"/api/console/applications/logs/records/query", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.client-trajectory.query", binding_id:"http.console.applications.runtime.record.client-trajectory.query.v1", method:"POST", path:"/api/console/applications/:id/logs/records/:record_id/client-trajectory/query", mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.conversation.messages.list",binding_id:"http.console.applications.runtime.record.conversation.messages.list.v1",method:"GET",path:"/api/console/applications/:id/logs/records/:record_id/conversation/messages",mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.get",binding_id:"http.console.applications.runtime.record.get.v1",method:"GET",path:"/api/console/applications/:id/logs/records/:record_id",mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.client-trajectory.list",binding_id:"http.console.applications.runtime.record.client-trajectory.list.v1",method:"GET",path:"/api/console/applications/:id/logs/records/:record_id/client-trajectory",mutating:false },
    ConsoleInterfaceDeclaration { interface_id:"applications.runtime.record.client-trajectory.section.get",binding_id:"http.console.applications.runtime.record.client-trajectory.section.get.v1",method:"GET",path:"/api/console/applications/:id/logs/records/:record_id/client-trajectory/:step_id",mutating:false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.workflow-trajectory.list", binding_id: "http.console.applications.runtime.workflow-trajectory.list.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/workflow-trajectory", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.workflow-trajectory.body.get", binding_id: "http.console.applications.runtime.workflow-trajectory.body.get.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/workflow-trajectory/:event_id", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.client-trajectory.list", binding_id: "http.console.applications.runtime.client-trajectory.list.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/client-trajectory", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.client-trajectory.section.get", binding_id: "http.console.applications.runtime.client-trajectory.section.get.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/client-trajectory/:step_id", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.run.trajectory.list", binding_id: "http.console.applications.runtime.run.trajectory.list.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/trajectory", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.run.payload.get", binding_id: "http.console.applications.runtime.run.payload.get.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/payloads/:section", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.trajectory.list", binding_id: "http.console.applications.runtime.trajectory.list.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/nodes/:node_run_id/trajectory", mutating: false },
    ConsoleInterfaceDeclaration { interface_id: "applications.runtime.trajectory.body.get", binding_id: "http.console.applications.runtime.trajectory.body.get.v1", method: "GET", path: "/api/console/applications/:id/logs/runs/:run_id/nodes/:node_run_id/trajectory/:event_id", mutating: false },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.logs.list",
        binding_id: "http.console.applications.runtime.logs.list.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.conversations.messages.list",
        binding_id: "http.console.applications.runtime.conversations.messages.list.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/conversations/:conversation_id/messages",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.run-conversation.messages.list",
        binding_id: "http.console.applications.runtime.run-conversation.messages.list.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/conversation/messages",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.run.overview.get",
        binding_id: "http.console.applications.runtime.run.overview.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/overview",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.trace-tree.get",
        binding_id: "http.console.applications.runtime.trace-tree.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/trace-tree",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.trace-tree.children.get",
        binding_id: "http.console.applications.runtime.trace-tree.children.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/trace-tree/nodes",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.resume-timeline.get",
        binding_id: "http.console.applications.runtime.resume-timeline.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/resume-timeline",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.resume-timeline-summary.get",
        binding_id: "http.console.applications.runtime.resume-timeline-summary.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/resume-timeline-summary",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.run-node-last-run.get",
        binding_id: "http.console.applications.runtime.run-node-last-run.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/nodes/:node_id",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.monitoring.report.get",
        binding_id: "http.console.applications.runtime.monitoring.report.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/monitoring/run-metrics",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.monitoring.activity.get",
        binding_id: "http.console.applications.runtime.monitoring.activity.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/monitoring/runtime-activity",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.debug-stream.get",
        binding_id: "http.console.applications.runtime.debug-stream.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/logs/runs/:run_id/debug-stream",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.runtime.node-last-run.get",
        binding_id: "http.console.applications.runtime.node-last-run.get.v1",
        method: "GET",
        path: "/api/console/applications/:id/orchestration/nodes/:node_id/last-run",
        mutating: false,
    },
];

pub fn compile_registry(
    store: MainDurableStore,
    cache: Arc<dyn CacheStore>,
    runtime_activity: Arc<ApplicationRuntimeActivityTracker>,
    process_started_at: OffsetDateTime,
    file_storage_registry: Arc<storage_object::FileStorageDriverRegistry>,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.console-application-runtime-reads",
        "graph:console-application-runtime-reads-v1",
        DECLARATIONS,
        runtime_reads_port(
            store,
            cache,
            runtime_activity,
            process_started_at,
            file_storage_registry,
        ),
    )
}

#[cfg(test)]
struct UnavailableApplicationRuntimeReadsPort;

#[cfg(test)]
impl ConsoleInterfacePort<ApplicationRuntimeReadsInput, ApplicationRuntimeReadsOutput>
    for UnavailableApplicationRuntimeReadsPort
{
    fn execute<'a>(
        &'a self,
        _principal: &'a UserPrincipal,
        _input: ApplicationRuntimeReadsInput,
    ) -> ConsoleInterfaceFuture<'a, ApplicationRuntimeReadsOutput> {
        Box::pin(async {
            Err(ConsoleInterfaceTargetError(
                anyhow::anyhow!("application runtime reads fixture unavailable").into(),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use interface_runtime::BindingId;

    use super::*;

    #[test]
    fn f09r4_registry_freezes_application_runtime_read_bindings() {
        let registry = console_interface::compile_registry(
            "api-server.console-application-runtime-reads",
            "graph:console-application-runtime-reads-v1",
            DECLARATIONS,
            Arc::new(UnavailableApplicationRuntimeReadsPort),
        )
        .unwrap();
        for declaration in DECLARATIONS {
            assert!(registry
                .binding(&BindingId::new(declaration.binding_id).unwrap())
                .is_some());
        }
        assert_eq!(registry.bindings().count(), DECLARATIONS.len());
    }
}

#[path = "interface_runtime_reads/run_read_queries.rs"]
mod run_read_queries;
