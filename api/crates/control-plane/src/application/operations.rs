//! Concrete configurable endpoints in `system.applications`. The api-server inventory test
//! checks both the identity and the grant kind against the frozen route assembly.
macro_rules! operations {
    (view { $($view:ident => $view_id:literal),* $(,)? } write { $($write:ident => $write_id:literal),* $(,)? } simple { $($simple:ident => $simple_id:expr),* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ApplicationOperation { $($view,)* $($write,)* $($simple,)* }
        impl ApplicationOperation {
            pub const ALL: &'static [Self] = &[$(Self::$view,)* $(Self::$write,)* $(Self::$simple,)*];
            pub const fn operation_id(self) -> &'static str {
                match self { $(Self::$view => $view_id,)* $(Self::$write => $write_id,)* $(Self::$simple => $simple_id,)* }
            }
            pub const fn is_row(self) -> bool { !matches!(self, $(Self::$simple)|*) }
            pub const fn is_view(self) -> bool { matches!(self, $(Self::$view)|*) }
        }
    }
}

operations! {
    view {
        GetApplication => "get_application",
        GetApplicationApiDocsCatalog => "get_application_api_docs_catalog",
        GetApplicationApiDocsCategoryOpenapi => "get_application_api_docs_category_openapi",
        GetApplicationApiDocsCategoryOperations => "get_application_api_docs_category_operations",
        GetApplicationApiDocsOperationOpenapi => "get_application_api_docs_operation_openapi",
        GetApplicationApiMapping => "get_application_api_mapping",
        GetApplicationApiPublication => "get_application_api_publication",
        GetApplicationRunMonitoringReport => "get_application_run_monitoring_report",
        GetApplicationRunNodeLastRun => "get_application_run_node_last_run",
        GetApplicationRunOverview => "get_application_run_overview",
        GetApplicationRunResumeTimeline => "get_application_run_resume_timeline",
        GetApplicationRunResumeTimelineSummary => "get_application_run_resume_timeline_summary",
        GetApplicationRunTraceNodeChildren => "get_application_run_trace_node_children",
        GetApplicationRunTraceNodeContent => "get_application_run_trace_node_content",
        GetApplicationRunTraceNodeDetail => "get_application_run_trace_node_detail",
        GetApplicationRunTraceToolCallbackContent => "get_application_run_trace_tool_callback_content",
        GetApplicationRunTraceTree => "get_application_run_trace_tree",
        GetApplicationRuntimeActivity => "get_application_runtime_activity",
        GetClientTrajectorySection => "get_client_trajectory_section",
        GetConversationTrajectorySection => "get_conversation_trajectory_section",
        GetCurrentRunContext => "get_current_run_context",
        GetDebugVariableSnapshot => "get_debug_variable_snapshot",
        GetFlowDebugRunSnapshot => "get_flow_debug_run_snapshot",
        GetLogRecord => "get_log_record",
        GetNodeLastRun => "get_node_last_run",
        GetOrchestration => "get_orchestration",
        GetProviderTrajectoryBody => "get_provider_trajectory_body",
        GetQueryFields => "get_query_fields",
        GetRecordClientTrajectorySection => "get_record_client_trajectory_section",
        GetRecordTraceTree => "get_record_trace_tree",
        GetRunPayload => "get_run_payload",
        GetRuntimeDebugArtifact => "get_runtime_debug_artifact",
        GetRuntimeDebugStream => "get_runtime_debug_stream",
        GetWorkflowEventTrigger => "get_workflow_event_trigger",
        GetWorkflowScheduleTrigger => "get_workflow_schedule_trigger",
        GetWorkflowTrajectoryBody => "get_workflow_trajectory_body",
        ListApplicationApiKeys => "list_application_api_keys",
        ListApplicationConversationMessages => "list_application_conversation_messages",
        ListApplicationEnvironmentVariables => "list_application_environment_variables",
        ListApplicationJsDependencySelections => "list_application_js_dependency_selections",
        ListApplicationRunConversationMessages => "list_application_run_conversation_messages",
        ListApplicationRuns => "list_application_runs",
        ListApplications => "list_applications",
        ListClientTrajectory => "list_client_trajectory",
        ListProviderTrajectory => "list_provider_trajectory",
        ListRecordClientTrajectory => "list_record_client_trajectory",
        ListRecordConversationMessages => "list_record_conversation_messages",
        ListRecordTraceChildren => "list_record_trace_children",
        ListRunTrajectory => "list_run_trajectory",
        ListWorkflowTrajectory => "list_workflow_trajectory",
        QueryConversationTrajectory => "query_conversation_trajectory",
        QueryLogConversations => "query_log_conversations",
        QueryLogRecords => "query_log_records",
        QueryRecordTrajectory => "query_record_trajectory",
        ResolveRuntimeDebugArtifacts => "resolve_runtime_debug_artifacts",
        SubscribeFlowDebugRunStream => "subscribe_flow_debug_run_stream",
    }
    write {
        ApplicationsDelete => "applications.delete",
        StopApplicationDeletion => "stop_application_deletion",
        ResumeApplicationDeletion => "resume_application_deletion",
        CreateApplicationApiKey => "create_application_api_key",
        DeleteDebugVariableCacheEntries => "delete_debug_variable_cache_entries",
        PatchApplication => "patch_application",
        ReplaceApplicationApiMapping => "replace_application_api_mapping",
        ReplaceApplicationEnvironmentVariables => "replace_application_environment_variables",
        ReplaceApplicationJsDependencySelection => "replace_application_js_dependency_selection",
        ReplaceWorkflowEventTrigger => "replace_workflow_event_trigger",
        ReplaceWorkflowScheduleTrigger => "replace_workflow_schedule_trigger",
        RevokeApplicationApiKey => "revoke_application_api_key",
        SaveDraft => "save_draft",
        UpdateVersion => "update_version",
        UpsertDebugVariableCacheEntry => "upsert_debug_variable_cache_entry",
    }
    simple {
        ApplicationsApiSetEnabled => "applications.api.set_enabled",
        ApplicationsLogsDelete => "applications.logs.delete",
        ApplicationsLogsDeleteJobsCreate => "applications.logs.delete.jobs.create",
        ApplicationsLogsDeleteJobsGet => "applications.logs.delete.jobs.get",
        ApplicationsLogsDeleteJobsLatest => "applications.logs.delete.jobs.latest",
        ApplicationsLogsDeleteJobsStop => "applications.logs.delete.jobs.stop",
        ApplicationsLogsDeletePreview => "applications.logs.delete.preview",
        ApplicationsLogsOtlpExport => "applications.logs.otlp.export",
        ApplicationsLogsOtlpImport => "applications.logs.otlp.import",
        ApplicationsOrchestrationTemplateExport => "applications.orchestration.template.export",
        ApplicationsOrchestrationTemplateImport => "applications.orchestration.template.import",
        ApplicationsOrchestrationVersionRestore => "applications.orchestration.version.restore",
        CancelFlowRun => "cancel_flow_run",
        CompleteCallbackTask => "complete_callback_task",
        CompleteRunArchiveUploadSession => "complete_run_archive_upload_session",
        CreateApplication => "create_application",
        CreateApplicationTag => "create_application_tag",
        CreateRunArchiveUploadSession => "create_run_archive_upload_session",
        ExportApplicationRunArchive => "export_application_run_archive",
        ExportApplicationRunTraceDump => "export_application_run_trace_dump",
        ExportApplicationRunsArchive => "export_application_runs_archive",
        ExportApplicationRunsZip => "export_application_runs_zip",
        GetApplicationCatalog => "get_application_catalog",
        GetRunArchiveImportJob => "get_run_archive_import_job",
        InvokeWorkflowExtension => access_control::WorkflowExtensionTarget::ID,
        PublishApplicationApi => "publish_application_api",
        ResumeFlowRun => "resume_flow_run",
        SettingsFeatureAccessSystemApplications => "settings_feature.access.system.applications",
        StartFlowDebugRun => "start_flow_debug_run",
        StartFlowDebugRunStream => "start_flow_debug_run_stream",
        StartNodeDebugPreview => "start_node_debug_preview",
        UnpublishApplicationApi => "unpublish_application_api",
        UploadRunArchiveChunk => "upload_run_archive_chunk",
    }
}
