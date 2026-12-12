use std::{future::Future, pin::Pin};

use control_plane::{
    application_public_api::{
        mapping::WorkflowExtensionResponseMode,
        published_workflow_operation::PublishedWorkflowOperation,
    },
    privacy_masking::PrivacyOutputCatalog,
};
use extension_contracts::{
    PrivacyMaskingOutputTargetDto as Target, PrivacyMaskingOutputTargetKind as Kind,
    PrivacyMaskingPathStep as Step,
};
use runtime_core::data_model_template_registry::DataModelTemplateCatalog;
use serde_json::Value;
use storage_durable_postgres::MainDurableStore;

use super::capability_catalog::{model_interfaces, published_models, published_workflows};

/// Only the two published data sources, never the console or activated admin registry.
pub struct PrivacyOutputCatalogAdapter {
    store: MainDurableStore,
    templates: DataModelTemplateCatalog,
}

impl PrivacyOutputCatalogAdapter {
    pub fn new(store: MainDurableStore, templates: DataModelTemplateCatalog) -> Self {
        Self { store, templates }
    }
}

impl PrivacyOutputCatalog for PrivacyOutputCatalogAdapter {
    fn list(
        &self,
        workspace_id: uuid::Uuid,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<Vec<Target>>> + Send + '_>> {
        Box::pin(async move {
            let mut targets = Vec::new();
            for model in published_models(&self.store, workspace_id)
                .await
                .map_err(|e| e.0)?
            {
                targets.extend(model_targets(&model, workspace_id, &self.templates));
            }
            let workflows = published_workflows(&self.store, workspace_id)
                .await
                .map_err(|e| e.0)?;
            targets.extend(workflows.iter().filter_map(workflow_target));
            Ok(targets)
        })
    }
}

fn workflow_target(operation: &PublishedWorkflowOperation) -> Option<Target> {
    // 202 is a receipt, not the workflow's output_payload.
    if operation.response_mode != WorkflowExtensionResponseMode::Sync {
        return None;
    }
    let paths = string_paths(&operation.result_schema);
    (!paths.is_empty()).then(|| Target {
        target_kind: Kind::Interface,
        target_id: operation.interface_id.clone(),
        name: operation.public_path(),
        paths,
    })
}

fn model_targets(
    model: &domain::ModelDefinitionRecord,
    workspace_id: uuid::Uuid,
    templates: &DataModelTemplateCatalog,
) -> Vec<Target> {
    let mut targets = Vec::new();
    // A nil repository scope lists all workspaces; it is not a privacy grant.
    if (model.scope_kind == domain::DataModelScopeKind::Workspace && model.scope_id != workspace_id)
        || model.availability_status != domain::MetadataAvailabilityStatus::Available
    {
        return targets;
    }
    let capabilities = domain::data_model_capabilities(model).record;
    let columns: std::collections::HashSet<_> = model
        .fields
        .iter()
        .filter(|field| field.availability_status == domain::MetadataAvailabilityStatus::Available)
        .map(|field| field.code.as_str())
        .collect();
    for interface in model_interfaces(model, templates) {
        let Ok(Some((_, code))) =
            crate::runtime_data_model_docs::parse_operation_id(&interface.operation_id)
        else {
            continue;
        };
        if (code == "create_record" && !capabilities.can_create)
            || (code == "update_record" && !capabilities.can_update)
        {
            continue;
        }
        let mut paths = string_paths(&interface.response_schema);
        // CRUD responses are projected before ApiSuccess wrapping. Keep cursor and
        // transport metadata out of both the list and the logical table target.
        paths.retain(|path| match (code.as_str(), path.as_slice()) {
            ("list_records", [Step::Key(items), Step::Each, Step::Key(key)]) => {
                items == "items" && columns.contains(key.as_str())
            }
            ("get_record" | "create_record" | "update_record", [Step::Key(key)]) => {
                columns.contains(key.as_str())
            }
            ("list_records" | "get_record" | "create_record" | "update_record", _) => false,
            _ => true,
        });
        if paths.is_empty() {
            continue;
        }
        if code == "get_record" {
            targets.push(Target {
                target_kind: Kind::Table,
                target_id: model.code.clone(),
                name: model.title.clone(),
                paths: paths.clone(),
            });
        }
        targets.push(Target {
            target_kind: Kind::Interface,
            target_id: interface.operation_id,
            name: interface.name,
            paths,
        });
    }
    targets
}

fn string_paths(schema: &Value) -> Vec<Vec<Step>> {
    fn visit(schema: &Value, path: &mut Vec<Step>, paths: &mut Vec<Vec<Step>>) {
        // Accept a single declared non-null branch, never guess from examples,
        // arbitrary JSON, expanded relations, or heterogeneous alternatives.
        for keyword in ["anyOf", "oneOf"] {
            if let Some(branches) = schema[keyword].as_array() {
                let mut non_null = branches.iter().filter(|branch| branch["type"] != "null");
                if let (Some(branch), None) = (non_null.next(), non_null.next()) {
                    visit(branch, path, paths);
                }
                return;
            }
        }
        let kind = match &schema["type"] {
            Value::Array(types) if types.len() == 2 && types.iter().any(|t| t == "null") => types
                .iter()
                .find_map(|t| t.as_str().filter(|t| *t != "null")),
            value => value.as_str(),
        };
        match kind {
            Some("string")
                if !path.is_empty()
                    && !matches!(
                        schema["format"].as_str(),
                        Some("uuid" | "date-time" | "binary" | "byte")
                    ) =>
            {
                paths.push(path.clone())
            }
            Some("object") => {
                if let Some(properties) = schema["properties"].as_object() {
                    for (key, child) in properties {
                        path.push(Step::Key(key.clone()));
                        visit(child, path, paths);
                        path.pop();
                    }
                }
            }
            Some("array") => {
                path.push(Step::Each);
                visit(&schema["items"], path, paths);
                path.pop();
            }
            _ => {}
        }
    }
    let mut paths = Vec::new();
    visit(schema, &mut Vec::new(), &mut paths);
    paths
}

#[cfg(test)]
#[path = "_tests/privacy_output.rs"]
mod tests;
