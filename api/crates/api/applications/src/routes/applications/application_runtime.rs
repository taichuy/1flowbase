use std::{collections::HashSet, convert::Infallible, sync::Arc};

use access_control::{
    APPLICATIONS_LOGS_DELETE_OPERATION_ID, APPLICATIONS_LOGS_EXPORT_OPERATION_ID,
    APPLICATIONS_LOGS_IMPORT_OPERATION_ID, APPLICATIONS_RUN_OPERATION_ID,
    APPLICATIONS_UPDATE_OPERATION_ID, APPLICATIONS_VIEW_OPERATION_ID,
};
use axum::{
    extract::{Path, Query, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::sse::{Event, KeepAlive, Sse},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use control_plane::{
    errors::ControlPlaneError,
    orchestration_runtime::trace_projection::APPLICATION_RUN_TRACE_PROJECTION_VERSION,
    ports::{
        ApplicationRunOverviewReadModel, ApplicationRunTraceChildrenCursor,
        ApplicationRunTraceProjectionStatistics, OrchestrationRuntimeRepository,
    },
};
use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, Duration, OffsetDateTime};
use tokio::sync::mpsc;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::console_route_assembly::{
        console_delete, console_get, console_post, console_put, ConsoleRouteAssembly,
    },
    runtime_activity::{scope_application_activity, ApplicationActivityKind},
};

use super::debug_run_stream;
pub mod provider_trajectory;
use provider_trajectory::workflow::{get_workflow_trajectory_body, list_workflow_trajectory};
use provider_trajectory::{
    get_client_trajectory_section, get_log_record, get_provider_trajectory_body,
    get_record_client_trajectory_section, get_run_payload, list_client_trajectory,
    list_provider_trajectory, list_record_client_trajectory, list_record_conversation_messages,
    list_run_trajectory,
};
mod application_logs;
pub mod application_monitoring;
pub mod archive;
pub mod debug_variable_cache;
pub mod debug_variable_snapshot;
pub mod interface_debug_artifacts;
pub mod interface_debug_commands;
pub mod interface_debug_variables;
pub mod interface_runtime_reads;
pub mod interface_trace_exports;
pub mod interface_trace_payloads;
pub mod log_exchange;
pub mod log_query;
pub mod log_reprice;
pub mod logs_delete;
#[path = "application_runtime/response_projection/managed_detail_projection/mod.rs"]
mod managed_detail_projection;
pub mod record_trace;
mod runtime_debug_artifacts;

use archive::{
    complete_run_archive_upload_session, create_run_archive_upload_session,
    export_application_run_archive, export_application_runs_archive, get_run_archive_import_job,
    upload_run_archive_chunk,
};
pub use debug_variable_cache::{
    delete_debug_variable_cache_entries, upsert_debug_variable_cache_entry,
};
pub use debug_variable_snapshot::{get_debug_variable_snapshot, DebugVariableSnapshotResponse};
pub(crate) use runtime_debug_artifacts::enrich_application_run_detail_visible_internal_llm_route_traces;
pub use runtime_debug_artifacts::enrich_application_run_trace_projection_source_visible_internal_llm_route_traces;
use runtime_debug_artifacts::{
    application_run_model, application_run_query, count_llm_tool_callback_trace_items,
    enrich_node_last_run_visible_internal_llm_route_traces, load_runtime_debug_artifact_content,
    load_runtime_debug_artifact_json_value_with_dependencies,
    offload_application_run_detail_artifacts_with_dependencies, RuntimeDebugArtifactContent,
    RuntimeDebugArtifactReadDependencies,
};

pub(super) const APPLICATION_RUN_LOG_DEFAULT_TIME_RANGE_DAYS: i64 = 7;
pub(super) const RUNTIME_DEBUG_STREAM_DEFAULT_PAGE_SIZE: usize = 500;
pub(super) const RUNTIME_DEBUG_STREAM_MAX_PAGE_SIZE: usize = 1_000;
pub(super) const RUNTIME_DEBUG_ARTIFACT_RESOLVE_MAX_REFS: usize = 50;

include!("application_runtime/response_projection/types.rs");

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

async fn application_for_operation(
    store: &storage_durable_postgres::MainDurableStore,
    actor: &domain::ActorContext,
    application_id: Uuid,
    operation: control_plane::application::ApplicationOperation,
) -> Result<domain::ApplicationRecord, ApiError> {
    Ok(
        control_plane::application::ApplicationService::new(store.for_actor(actor.clone()))
            .load_application_for_operation_for_actor(actor, application_id, operation)
            .await?,
    )
}

#[allow(deprecated)]
pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::ConsoleOperation;

    ConsoleRouteAssembly::new()
        .merge(log_exchange::route_assembly())
        .route("/applications/logs/current-context", console_get(log_query::current_context::get_current_run_context, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/logs/query-fields", console_get(log_query::get_query_fields, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/logs/conversations/query", console_post(log_query::query_log_conversations, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id/trace-tree", console_get(record_trace::get_record_trace_tree, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id/trace-tree/:trace_node_id/children", console_get(record_trace::list_record_trace_children, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/logs/records/query", console_post(log_query::query_log_records, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/conversations/:log_conversation_id/client-trajectory/query", console_post(log_query::conversation_trajectory::query_conversation_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/conversations/:log_conversation_id/client-trajectory/:step_id", console_get(log_query::conversation_trajectory::get_conversation_trajectory_section, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id/client-trajectory/query", console_post(log_query::query_record_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/reprice", console_post(log_reprice::reprice, ConsoleOperation("applications.logs.reprice".to_string())))
        .route("/applications/:id/logs/records/:record_id/instructions", console_get(log_query::get_log_record_instructions, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/deletion-preview", console_post(logs_delete::jobs::preview, ConsoleOperation("applications.logs.delete.preview".to_string())))
        .route("/applications/:id/logs/deletion-jobs", console_post(logs_delete::jobs::create, ConsoleOperation("applications.logs.delete.jobs.create".to_string())))
        .route("/applications/:id/logs/deletion-jobs/:job_id", console_get(logs_delete::jobs::get, ConsoleOperation("applications.logs.delete.jobs.get".to_string())))
        .route("/applications/:id/logs/deletion-jobs/latest", console_get(logs_delete::jobs::latest, ConsoleOperation("applications.logs.delete.jobs.latest".to_string())))
        .route("/applications/:id/logs/deletion-jobs/:job_id/stop", console_post(logs_delete::jobs::stop, ConsoleOperation("applications.logs.delete.jobs.stop".to_string())))
        .route("/applications/:id/logs", console_delete(logs_delete::delete_logs, ConsoleOperation(APPLICATIONS_LOGS_DELETE_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id/conversation/messages", console_get(list_record_conversation_messages, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id", console_get(get_log_record, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id/client-trajectory", console_get(list_record_client_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/records/:record_id/client-trajectory/:step_id", console_get(get_record_client_trajectory_section, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/client-trajectory", console_get(list_client_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/client-trajectory/:step_id", console_get(get_client_trajectory_section, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/workflow-trajectory", console_get(list_workflow_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/workflow-trajectory/:event_id", console_get(get_workflow_trajectory_body, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/trajectory", console_get(list_run_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/payloads/:section", console_get(get_run_payload, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/nodes/:node_run_id/trajectory", console_get(list_provider_trajectory, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route("/applications/:id/logs/runs/:run_id/nodes/:node_run_id/trajectory/:event_id", console_get(get_provider_trajectory_body, ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string())))
        .route(
            "/applications/:id/orchestration/debug-runs",
            console_post(
                start_flow_debug_run,
                ConsoleOperation(APPLICATIONS_RUN_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/debug-runs/stream",
            console_post(
                start_flow_debug_run_stream,
                ConsoleOperation(APPLICATIONS_RUN_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/runs/:run_id/debug-stream",
            console_get(
                subscribe_flow_debug_run_stream,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/runs/:run_id/debug-snapshot",
            console_get(
                get_flow_debug_run_snapshot,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/runs/:run_id/resume",
            console_post(
                resume_flow_run,
                ConsoleOperation(APPLICATIONS_RUN_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/runs/:run_id/cancel",
            console_post(
                cancel_flow_run,
                ConsoleOperation(APPLICATIONS_RUN_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/callback-tasks/:callback_task_id/complete",
            console_post(
                complete_callback_task,
                ConsoleOperation(APPLICATIONS_RUN_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/nodes/:node_id/debug-runs",
            console_post(
                start_node_debug_preview,
                ConsoleOperation(APPLICATIONS_RUN_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/debug-variable-snapshot",
            console_get(
                get_debug_variable_snapshot,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/debug-variable-cache",
            console_put(
                upsert_debug_variable_cache_entry,
                ConsoleOperation(APPLICATIONS_UPDATE_OPERATION_ID.to_string()),
            )
            .delete(
                delete_debug_variable_cache_entries,
                ConsoleOperation(APPLICATIONS_UPDATE_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/debug-artifacts/resolve",
            console_post(
                resolve_runtime_debug_artifacts,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/debug-artifacts/:artifact_id",
            console_get(
                get_runtime_debug_artifact,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs",
            console_get(
                list_application_runs,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/export",
            console_post(
                export_application_runs_zip,
                ConsoleOperation(APPLICATIONS_LOGS_EXPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/archive",
            console_post(
                export_application_runs_archive,
                ConsoleOperation(APPLICATIONS_LOGS_EXPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/archive/import-sessions",
            console_post(
                create_run_archive_upload_session,
                ConsoleOperation(APPLICATIONS_LOGS_IMPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/archive/import-sessions/:session_id/chunks/:chunk_index",
            console_put(
                upload_run_archive_chunk,
                ConsoleOperation(APPLICATIONS_LOGS_IMPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/archive/import-sessions/:session_id/complete",
            console_post(
                complete_run_archive_upload_session,
                ConsoleOperation(APPLICATIONS_LOGS_IMPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/archive/import-jobs/:job_id",
            console_get(
                get_run_archive_import_job,
                ConsoleOperation(APPLICATIONS_LOGS_IMPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/monitoring/run-metrics",
            console_get(
                application_monitoring::get_application_run_monitoring_report,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/monitoring/runtime-activity",
            console_get(
                application_monitoring::get_application_runtime_activity,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/conversations/:conversation_id/messages",
            console_get(
                list_application_conversation_messages,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/conversation/messages",
            console_get(
                list_application_run_conversation_messages,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/overview",
            console_get(
                get_application_run_overview,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/trace-tree",
            console_get(
                get_application_run_trace_tree,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/export",
            console_get(
                export_application_run_trace_dump,
                ConsoleOperation(APPLICATIONS_LOGS_EXPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/archive",
            console_get(
                export_application_run_archive,
                ConsoleOperation(APPLICATIONS_LOGS_EXPORT_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/trace-tree/nodes",
            console_get(
                get_application_run_trace_node_children,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/trace-tree/nodes/:trace_node_id/content",
            console_get(
                get_application_run_trace_node_content,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/trace-tree/nodes/:trace_node_id/details/:detail_ref_id",
            console_get(
                get_application_run_trace_node_detail,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/trace-tree/nodes/:trace_node_id/tool-callbacks/:tool_call_id/content",
            console_get(
                get_application_run_trace_tool_callback_content,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/resume-timeline",
            console_get(
                get_application_run_resume_timeline,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/resume-timeline-summary",
            console_get(
                get_application_run_resume_timeline_summary,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/nodes/:node_id",
            console_get(
                get_application_run_node_last_run,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/logs/runs/:run_id/debug-stream",
            console_get(
                get_runtime_debug_stream,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/applications/:id/orchestration/nodes/:node_id/last-run",
            console_get(
                get_node_last_run,
                ConsoleOperation(APPLICATIONS_VIEW_OPERATION_ID.to_string()),
            ),
        )
}

include!("application_runtime/response_projection/summary_responses.rs");

include!("application_runtime/response_projection/conversation_helpers.rs");

include!("application_runtime/response_projection/detail_responses.rs");

include!("application_runtime/handlers/debug_handlers.rs");

include!("application_runtime/handlers/log_handlers.rs");

include!("application_runtime/handlers/export_handlers.rs");

#[cfg(test)]
use archive::{build_archive_from_trace_exports, parse_run_archive_v1};

#[cfg(test)]
mod tests;
