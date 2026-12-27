// Original category ordinals retain utoipa path and schema collision precedence.
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(paths(
    crate::routes::applications::list_applications,
    crate::routes::applications::get_application_catalog,
    crate::routes::applications::create_application,
    crate::routes::applications::create_application_tag,
    crate::routes::applications::get_application,
    crate::routes::applications::list_application_environment_variables,
    crate::routes::applications::replace_application_environment_variables,
    crate::routes::applications::list_application_js_dependency_selections,
    crate::routes::applications::replace_application_js_dependency_selection,
    crate::routes::applications::set_application_sharing,
    crate::routes::applications::patch_application,
    crate::routes::applications::delete_application,
    crate::routes::applications::stop_application_deletion,
    crate::routes::applications::resume_application_deletion,
))]
struct Paths0;

#[derive(OpenApi)]
#[openapi(paths(
    crate::routes::application_api::list_application_api_keys,
    crate::routes::application_api::create_application_api_key,
    crate::routes::application_api::revoke_application_api_key,
    crate::routes::application_api::get_application_api_mapping,
    crate::routes::application_api::replace_application_api_mapping,
    crate::routes::application_api::get_application_api_publication,
    crate::routes::application_api::publish_application_api,
    crate::routes::application_api::unpublish_application_api,
    crate::routes::application_api::patch_application_api_status,
    crate::routes::application_api::get_workflow_event_trigger,
    crate::routes::application_api::replace_workflow_event_trigger,
    crate::routes::application_api::get_workflow_schedule_trigger,
    crate::routes::application_api::replace_workflow_schedule_trigger,
    crate::routes::application_api::get_application_api_docs_catalog,
    crate::routes::application_api::get_application_api_docs_category_operations,
    crate::routes::application_api::get_application_api_docs_category_openapi,
    crate::routes::application_api::get_application_api_docs_operation_openapi,
))]
struct Paths12;

#[derive(OpenApi)]
#[openapi(paths(
    crate::routes::application_runtime::log_query::current_context::get_current_run_context,
    crate::routes::application_runtime::log_query::get_query_fields,
    crate::routes::application_runtime::log_query::query_log_records,
    crate::routes::application_runtime::log_query::query_log_conversations,
    crate::routes::application_runtime::record_trace::get_record_trace_tree,
    crate::routes::application_runtime::record_trace::list_record_trace_children,
    crate::routes::application_runtime::log_query::query_record_trajectory,
    crate::routes::application_runtime::log_query::conversation_trajectory::query_conversation_trajectory,
    crate::routes::application_runtime::log_query::conversation_trajectory::get_conversation_trajectory_section,
    crate::routes::application_runtime::provider_trajectory::get_log_record,
    crate::routes::application_runtime::provider_trajectory::list_record_conversation_messages,
    crate::routes::application_runtime::provider_trajectory::list_record_client_trajectory,
    crate::routes::application_runtime::provider_trajectory::get_record_client_trajectory_section,
))]
struct Paths32;

#[derive(OpenApi)]
#[openapi(paths(
    crate::routes::application_orchestration::analyze_draft,
    crate::routes::application_orchestration::get_orchestration,
    crate::routes::application_orchestration::save_draft,
    crate::routes::application_orchestration::export_application_archive,
    crate::routes::application_orchestration::preview_application_archive,
    crate::routes::application_orchestration::import_application_archive,
    crate::routes::application_orchestration::preview_installed_application_extension,
    crate::routes::application_orchestration::import_installed_application_extension,
    crate::routes::application_orchestration::restore_version,
    crate::routes::application_orchestration::update_version,
    crate::routes::application_runtime::start_flow_debug_run,
    crate::routes::application_runtime::start_flow_debug_run_stream,
    crate::routes::application_runtime::get_flow_debug_run_snapshot,
    crate::routes::application_runtime::subscribe_flow_debug_run_stream,
    crate::routes::application_runtime::cancel_flow_run,
    crate::routes::application_runtime::resume_flow_run,
    crate::routes::application_runtime::complete_callback_task,
    crate::routes::application_runtime::start_node_debug_preview,
    crate::routes::application_runtime::list_application_runs,
    crate::routes::application_runtime::log_exchange::otlp_export,
    crate::routes::application_runtime::log_exchange::otlp_import,
    crate::routes::application_runtime::logs_delete::delete_logs,
    crate::routes::application_runtime::log_reprice::reprice,
    crate::routes::application_runtime::log_query::get_log_record_instructions,
    crate::routes::application_runtime::logs_delete::jobs::preview,
    crate::routes::application_runtime::logs_delete::jobs::create,
    crate::routes::application_runtime::logs_delete::jobs::get,
    crate::routes::application_runtime::logs_delete::jobs::latest,
    crate::routes::application_runtime::logs_delete::jobs::stop,
    crate::routes::application_runtime::list_application_conversation_messages,
    crate::routes::application_runtime::list_application_run_conversation_messages,
    crate::routes::application_runtime::export_application_run_trace_dump,
    crate::routes::application_runtime::export_application_runs_zip,
    crate::routes::application_runtime::archive::routes::export_application_run_archive,
    crate::routes::application_runtime::archive::routes::export_application_runs_archive,
    crate::routes::application_runtime::archive::routes::create_run_archive_upload_session,
    crate::routes::application_runtime::archive::routes::upload_run_archive_chunk,
    crate::routes::application_runtime::archive::routes::complete_run_archive_upload_session,
    crate::routes::application_runtime::archive::routes::get_run_archive_import_job,
    crate::routes::application_runtime::application_monitoring::get_application_run_monitoring_report,
    crate::routes::application_runtime::application_monitoring::get_application_runtime_activity,
    crate::routes::application_runtime::provider_trajectory::workflow::list_workflow_trajectory,
    crate::routes::application_runtime::provider_trajectory::workflow::get_workflow_trajectory_body,
    crate::routes::application_runtime::provider_trajectory::list_run_trajectory,
    crate::routes::application_runtime::provider_trajectory::list_client_trajectory,
    crate::routes::application_runtime::provider_trajectory::get_client_trajectory_section,
    crate::routes::application_runtime::provider_trajectory::get_run_payload,
    crate::routes::application_runtime::provider_trajectory::list_provider_trajectory,
    crate::routes::application_runtime::provider_trajectory::get_provider_trajectory_body,
    crate::routes::application_runtime::get_application_run_trace_tree,
    crate::routes::application_runtime::get_application_run_overview,
    crate::routes::application_runtime::get_application_run_trace_node_children,
    crate::routes::application_runtime::get_application_run_trace_node_content,
    crate::routes::application_runtime::get_application_run_trace_node_detail,
    crate::routes::application_runtime::get_application_run_trace_tool_callback_content,
    crate::routes::application_runtime::get_application_run_resume_timeline,
    crate::routes::application_runtime::get_application_run_resume_timeline_summary,
    crate::routes::application_runtime::get_application_run_node_last_run,
    crate::routes::application_runtime::get_runtime_debug_stream,
    crate::routes::application_runtime::debug_variable_snapshot::get_debug_variable_snapshot,
    crate::routes::application_runtime::debug_variable_cache::upsert_debug_variable_cache_entry,
    crate::routes::application_runtime::debug_variable_cache::delete_debug_variable_cache_entries,
    crate::routes::application_runtime::get_runtime_debug_artifact,
    crate::routes::application_runtime::resolve_runtime_debug_artifacts,
    crate::routes::application_runtime::get_node_last_run,
))]
struct Paths57;

#[derive(OpenApi)]
#[openapi(components(schemas(
    crate::routes::applications::ApplicationApiSectionResponse,
    crate::routes::applications::ApplicationCatalogResponse,
    crate::routes::applications::ApplicationDetailResponse,
    crate::routes::applications::ApplicationDeletionStatusResponse,
    crate::routes::applications::ApplicationEnvironmentVariableBody,
    crate::routes::applications::ApplicationEnvironmentVariableResponse,
    crate::routes::applications::ApplicationJsDependencyPermissionsResponse,
    crate::routes::applications::ApplicationJsDependencySelectionResponse,
    crate::routes::applications::ApplicationLogsSectionResponse,
    crate::routes::applications::ApplicationMonitoringSectionResponse,
    crate::routes::applications::ApplicationOrchestrationSectionResponse,
    crate::routes::applications::ApplicationSectionsResponse,
    crate::routes::applications::ApplicationSummaryResponse,
    crate::routes::applications::ApplicationTagCatalogResponse,
    crate::routes::applications::ApplicationTagResponse,
    crate::routes::applications::ApplicationTypeDto,
    crate::routes::applications::ApplicationTypeOptionResponse,
    crate::routes::applications::CreateApplicationBody,
    crate::routes::applications::CreateWorkflowTriggerConfigBody,
    crate::routes::applications::CreateApplicationTagBody,
    crate::routes::applications::ApplicationSharing,
    crate::routes::applications::PatchApplicationBody,
    crate::routes::applications::ReplaceApplicationEnvironmentVariablesBody,
    crate::routes::applications::ReplaceApplicationJsDependencySelectionBody,
    crate::routes::applications::WorkflowTriggerTypeDto,
    crate::routes::applications::WorkflowTriggerTypeOptionResponse,
)))]
struct Schemas0;

#[derive(OpenApi)]
#[openapi(components(schemas(
    crate::routes::application_api::ApplicationApiKeyResponse,
    crate::routes::application_api::ApplicationApiMappingBody,
    crate::routes::application_api::ApplicationApiMappingInputBody,
    crate::routes::application_api::ApplicationApiMappingOutputBody,
    crate::routes::application_api::ApplicationApiStatusResponse,
    crate::routes::application_api::ApplicationPublicationJsDependencyPermissionsResponse,
    crate::routes::application_api::ApplicationPublicationJsDependencySnapshotResponse,
    crate::routes::application_api::ApplicationPublicationResponse,
    crate::routes::application_api::CreateApplicationApiKeyBody,
    crate::routes::application_api::CreatedApplicationApiKeyResponse,
    crate::routes::application_api::PatchApplicationApiStatusBody,
    crate::routes::application_api::PublishedWorkflowOperationResponse,
    crate::routes::application_api::PublishApplicationApiBody,
    crate::routes::application_api::WorkflowExtensionApiBody,
    crate::routes::application_api::WorkflowExtensionHttpMethodBody,
    crate::routes::application_api::WorkflowExtensionResponseModeBody,
    crate::routes::application_api::WorkflowScheduleTriggerBody,
    crate::routes::application_api::WorkflowScheduleTriggerResponse,
)))]
struct Schemas27;

#[derive(OpenApi)]
#[openapi(components(schemas(
    crate::routes::application_orchestration::FlowDraftResponse,
    crate::routes::application_orchestration::FlowVersionResponse,
    crate::routes::application_orchestration::OrchestrationStateResponse,
    crate::routes::application_orchestration::ReferencedI18nMessageResponse,
    crate::routes::application_orchestration::AgentFlowTemplateApplicationResponse,
    crate::routes::application_orchestration::AgentFlowTemplateDependencyResponse,
    crate::routes::application_orchestration::AgentFlowTemplateDependencyStatusResponse,
    crate::routes::application_orchestration::AgentFlowTemplateImportedApplicationResponse,
    crate::routes::application_orchestration::ExportApplicationArchiveBody,
    crate::routes::application_orchestration::ApplicationArchiveUploadBody,
    crate::routes::application_orchestration::AgentFlowTemplatePreviewResponse,
    crate::routes::application_orchestration::AgentFlowTemplateUnresolvedNodeResponse,
    crate::routes::application_orchestration::ImportAgentFlowTemplateResponse,
    crate::routes::application_orchestration::AnalyzeDraftBody,
    domain::flow::FlowDocumentAnalysis,
    domain::flow::FlowAnalysisDiagnostic,
    domain::flow::FlowNodeOutputs,
    domain::flow::FlowResolvedOutput,
    domain::flow::FlowVariableCatalog,
    domain::flow::FlowVariableOption,
    crate::routes::application_orchestration::SaveDraftBody,
    crate::routes::application_runtime::ApplicationRunDetailResponse,
    crate::routes::application_runtime::ApplicationRunOverviewResponse,
    crate::routes::application_runtime::ApplicationRunSelectedExportBody,
    crate::routes::application_runtime::ApplicationRunSelectedExportManifestResponse,
    crate::routes::application_runtime::ApplicationRunSelectedExportManifestRunResponse,
    crate::routes::application_runtime::ApplicationRunArchiveBody,
    crate::routes::application_runtime::ApplicationRunTraceExportNodeResponse,
    crate::routes::application_runtime::ApplicationRunTraceExportResponse,
    crate::routes::application_runtime::ApplicationRunTraceExportTreeResponse,
    crate::routes::application_runtime::ApplicationRunTraceExportWarningResponse,
    crate::routes::application_runtime::RunArchiveChunkUploadResponse,
    crate::routes::application_runtime::RunArchiveImportJobResponse,
    crate::routes::application_runtime::RunArchiveImportRunMappingResponse,
    crate::routes::application_runtime::RunArchiveUploadSessionCreateBody,
    crate::routes::application_runtime::RunArchiveUploadSessionResponse,
    crate::routes::application_runtime::RunArchiveV1EntryResponse,
    crate::routes::application_runtime::RunArchiveV1ManifestEntryResponse,
    crate::routes::application_runtime::RunArchiveV1ManifestResponse,
    crate::routes::application_runtime::RunArchiveV1Response,
    crate::routes::application_runtime::RunArchiveV1SourceResponse,
    crate::routes::application_runtime::ApplicationRunTraceToolCallbackContentResponse,
    crate::routes::application_runtime::application_monitoring::ApplicationRunMonitoringReportResponse,
    crate::runtime_activity::ApplicationRuntimeActivitySnapshot,
    crate::routes::application_runtime::ApplicationConversationMessageResponse,
    crate::routes::application_runtime::ApplicationConversationMessagesPageInfoResponse,
    crate::routes::application_runtime::ApplicationConversationMessagesPageResponse,
    crate::routes::application_runtime::CallbackTaskResponse,
    crate::routes::application_runtime::CheckpointResponse,
    crate::routes::application_runtime::CompleteCallbackTaskBody,
    crate::routes::application_runtime::DebugVariableSnapshotResponse,
    crate::routes::application_runtime::FlowRunResponse,
    crate::routes::application_runtime::FlowRunMetadataResponse,
    crate::routes::application_runtime::FlowRunSummaryPageResponse,
    crate::routes::application_runtime::FlowRunSummaryResponse,
    crate::routes::application_runtime::NodeLastRunResponse,
    crate::routes::application_runtime::NodeRunResponse,
    crate::routes::application_runtime::ResumeFlowRunBody,
    crate::routes::application_runtime::RuntimeDebugStreamPartResponse,
    crate::routes::application_runtime::RuntimeDebugStreamResponse,
    crate::routes::application_runtime::RunEventResponse,
    crate::routes::application_runtime::StartFlowDebugRunBody,
    crate::routes::application_runtime::StartNodeDebugPreviewBody,
)))]
struct Schemas69;

#[doc(hidden)]
pub fn paths_fragments() -> Vec<(usize, utoipa::openapi::OpenApi)> {
    vec![
        (0, Paths0::openapi()),
        (12, Paths12::openapi()),
        (32, Paths32::openapi()),
        (57, Paths57::openapi()),
    ]
}

#[doc(hidden)]
pub fn schemas_fragments() -> Vec<(usize, utoipa::openapi::OpenApi)> {
    vec![
        (0, Schemas0::openapi()),
        (27, Schemas27::openapi()),
        (69, Schemas69::openapi()),
    ]
}

struct ApplicationApiKeySecurity;

impl utoipa::Modify for ApplicationApiKeySecurity {
    fn modify(&self, document: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};

        document
            .components
            .get_or_insert_with(Default::default)
            .add_security_scheme(
                "applicationApiKey",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("Application API Key")
                        .description(Some(
                            "Use Authorization: Bearer with an application API key bound to the target application and workspace.",
                        ))
                        .build(),
                ),
            );
    }
}

#[doc(hidden)]
pub fn apply_modifier(document: &mut utoipa::openapi::OpenApi) {
    utoipa::Modify::modify(&ApplicationApiKeySecurity, document);
}
