use super::*;
use domain::{
    ConsoleOperationRowScope::{Own, ScopeAll},
    ConsolePolicyGroupKind::{Other, SettingsFeature},
};
use std::collections::BTreeSet;

pub fn validate_portable_roles(package: &PortableTemplatePackage) -> Result<()> {
    anyhow::ensure!(
        package.roles.is_empty() || package.schema_version == PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION,
        "portable_template_roles_require_v4"
    );
    let mut codes = BTreeSet::new();
    for role in &package.roles {
        let code = role.code.as_str();
        anyhow::ensure!(
            !code.trim().is_empty()
                && code.trim() == code
                && !code.chars().any(char::is_control)
                && !matches!(
                    code.to_ascii_lowercase().as_str(),
                    "admin" | "root" | "member"
                )
                && codes.insert(code.to_ascii_lowercase())
                && !role.name.trim().is_empty(),
            "portable_template_invalid_role:{code}"
        );
        for preset in
            std::iter::once(&role.own_application_kinds).chain(role.shared_application_kinds.iter())
        {
            let mut kinds = BTreeSet::new();
            anyhow::ensure!(
                preset.iter().all(|kind| kinds.insert(kind)),
                "portable_template_duplicate_role_kind:{code}"
            );
        }
        let mut groups = BTreeSet::new();
        let mut operations = BTreeSet::new();
        for policy in &role.groups {
            anyhow::ensure!(
                groups.insert(policy.group())
                    && policy.mode() == domain::ConsolePolicyMode::Custom
                    && !policy.operations().is_empty(),
                "portable_template_invalid_role_group:{code}"
            );
            for op in policy.operations() {
                let id = op.operation_id().as_str();
                anyhow::ensure!(
                    operations.insert(id) && allowed(policy.group(), op),
                    "portable_template_invalid_role_operation:{code}:{id}"
                );
            }
        }
    }
    Ok(())
}

// Match the expanded per-route IDs, not a prefix or an authorization profile.
// New interfaces must be explicitly admitted before a package can grant them.
fn allowed(group: &domain::ConsolePolicyGroup, op: &domain::ConsoleOperationPolicy) -> bool {
    let id = op.operation_id().as_str();
    let simple = op.simple_enabled() == Some(true);
    match (group.kind(), group.group_id().as_str()) {
        (Other, "other.frontend-blocks") => {
            simple
                && matches!(
                    id,
                    "frontend_blocks.view" | "frontend_blocks.type_declarations.view"
                )
        }
        (SettingsFeature, "system.ui-management") => {
            simple
                && matches!(
                    id,
                    "frontstage.blocks.open"
                        | "frontstage.blocks.search"
                        | "frontstage.blocks.runtime.view"
                        | "list_frontstage_block_roots"
                        | "get_frontstage_block_node"
                        | "list_frontstage_block_children"
                        | "list_frontstage_block_ancestors"
                        | "list_frontstage_block_descendants"
                        | "get_frontstage_block_delete_impact"
                        | "get_frontstage_block_node_code"
                        | "search_frontstage_block_code"
                        | "get_frontstage_block_code_fragment"
                )
        }
        (SettingsFeature, "system.applications") => match id {
            "applications.delete"
            | "create_application_api_key"
            | "delete_debug_variable_cache_entries"
            | "get_application"
            | "get_application_api_docs_catalog"
            | "get_application_api_docs_category_openapi"
            | "get_application_api_docs_category_operations"
            | "get_application_api_docs_operation_openapi"
            | "get_application_api_mapping"
            | "get_application_api_publication"
            | "get_application_run_node_last_run"
            | "get_application_run_overview"
            | "get_application_run_resume_timeline"
            | "get_application_run_resume_timeline_summary"
            | "get_application_run_trace_node_children"
            | "get_application_run_trace_node_content"
            | "get_application_run_trace_node_detail"
            | "get_application_run_trace_tool_callback_content"
            | "get_application_run_trace_tree"
            | "get_client_trajectory_section"
            | "get_debug_variable_snapshot"
            | "get_flow_debug_run_snapshot"
            | "get_log_record"
            | "get_node_last_run"
            | "get_orchestration"
            | "get_provider_trajectory_body"
            | "get_record_client_trajectory_section"
            | "get_run_payload"
            | "get_runtime_debug_artifact"
            | "get_runtime_debug_stream"
            | "get_workflow_event_trigger"
            | "get_workflow_schedule_trigger"
            | "get_workflow_trajectory_body"
            | "list_application_api_keys"
            | "list_application_conversation_messages"
            | "list_application_environment_variables"
            | "list_application_js_dependency_selections"
            | "list_application_run_conversation_messages"
            | "list_application_runs"
            | "list_applications"
            | "list_client_trajectory"
            | "list_provider_trajectory"
            | "list_record_client_trajectory"
            | "list_record_conversation_messages"
            | "list_run_trajectory"
            | "list_workflow_trajectory"
            | "patch_application"
            | "replace_application_api_mapping"
            | "replace_application_environment_variables"
            | "replace_application_js_dependency_selection"
            | "replace_workflow_event_trigger"
            | "replace_workflow_schedule_trigger"
            | "resolve_runtime_debug_artifacts"
            | "resume_application_deletion"
            | "revoke_application_api_key"
            | "save_draft"
            | "stop_application_deletion"
            | "subscribe_flow_debug_run_stream"
            | "update_version"
            | "upsert_debug_variable_cache_entry" => matches!(op.row_scope(), Some(Own | ScopeAll)),
            "applications.api.set_enabled"
            | "applications.logs.delete"
            | "applications.logs.delete.jobs.create"
            | "applications.logs.delete.jobs.get"
            | "applications.logs.delete.jobs.latest"
            | "applications.logs.delete.jobs.stop"
            | "applications.logs.delete.preview"
            | "applications.logs.otlp.export"
            | "applications.logs.otlp.import"
            | "applications.logs.reprice"
            | "applications.orchestration.template.export"
            | "applications.orchestration.template.import"
            | "applications.orchestration.version.restore"
            | "cancel_flow_run"
            | "complete_callback_task"
            | "complete_run_archive_upload_session"
            | "create_application"
            | "create_application_tag"
            | "create_run_archive_upload_session"
            | "export_application_run_archive"
            | "export_application_run_trace_dump"
            | "export_application_runs_archive"
            | "export_application_runs_zip"
            | "get_application_catalog"
            | "get_run_archive_import_job"
            | "publish_application_api"
            | "resume_flow_run"
            | "settings_feature.access.system.applications"
            | "start_flow_debug_run"
            | "start_flow_debug_run_stream"
            | "start_node_debug_preview"
            | "unpublish_application_api"
            | "upload_run_archive_chunk" => simple,
            _ => false,
        },
        _ => false,
    }
}
