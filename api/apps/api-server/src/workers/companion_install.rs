use anyhow::{Context, Result};
use control_plane::{
    application::{ApplicationService, CreateApplicationCommand},
    application_public_api::{
        mapping::ApplicationApiMappingConfig,
        publications::{ApplicationPublicationService, PublishApplicationCommand},
        workflow_schedule::{
            ReplaceWorkflowScheduleTriggerCommand, WorkflowScheduleTriggerService,
        },
    },
    flow::{FlowService, SaveFlowDraftCommand},
    ports::AuthRepository,
};
use domain::{ApplicationType, FlowChangeKind, WorkflowTriggerType};
use serde_json::Value;
use uuid::Uuid;

use crate::app_state::ApiState;

pub(super) async fn provision(
    state: &ApiState,
    actor_user_id: Uuid,
    app: &plugin_framework::ManagedApplicationContribution,
    store: &storage_durable_postgres::MainDurableStore,
) -> Result<Uuid> {
    // Do not discover or impersonate a more privileged user on behalf of an installer.
    let actor = store.load_actor_context_for_user(actor_user_id).await?;
    anyhow::ensure!(
        actor.is_root && actor.current_workspace_id == state.bootstrap_workspace_id,
        "companion requires a root workspace installer"
    );
    let store = store.for_actor(actor);
    let application_id = ApplicationService::new(store.clone())
        .create_application(CreateApplicationCommand {
            actor_user_id,
            application_type: ApplicationType::Workflow,
            workflow_trigger_type: Some(WorkflowTriggerType::Schedule),
            // Write the configuration once through replace_trigger's cron validation.
            workflow_trigger_config: None,
            name: app.name.clone(),
            description: app.description.clone(),
            icon: None,
            icon_type: None,
            icon_background: None,
        })
        .await?
        .id;

    let flows = FlowService::new(store.clone());
    let editor = flows
        .get_or_create_editor_state(actor_user_id, application_id)
        .await?;
    flows
        .save_draft(SaveFlowDraftCommand {
            actor_user_id,
            application_id,
            document: bind_flow(&app.flow_document, editor.flow.id)?,
            change_kind: FlowChangeKind::Logical,
            summary: format!("Install managed workflow {}", app.code),
        })
        .await?;
    let (publish, schedule) =
        activation_commands(actor_user_id, application_id, &app.cron, &app.input_payload);
    ApplicationPublicationService::new(store.clone())
        .publish_active_version(publish)
        .await?;
    WorkflowScheduleTriggerService::new(store)
        .replace_trigger(schedule)
        .await?;
    Ok(application_id)
}

fn bind_flow(source: &Value, flow_id: Uuid) -> Result<Value> {
    let mut document = source.clone();
    let meta = document
        .get_mut("meta")
        .and_then(Value::as_object_mut)
        .context("companion workflow requires a meta object")?;
    meta.insert("flowId".into(), Value::String(flow_id.to_string()));
    Ok(document)
}

fn activation_commands(
    actor_user_id: Uuid,
    application_id: Uuid,
    cron: &str,
    input_payload: &Value,
) -> (
    PublishApplicationCommand,
    ReplaceWorkflowScheduleTriggerCommand,
) {
    (
        PublishApplicationCommand {
            actor_user_id,
            application_id,
            mapping: ApplicationApiMappingConfig::default_native(),
            api_enabled: false,
        },
        ReplaceWorkflowScheduleTriggerCommand {
            actor_user_id,
            application_id,
            enabled: false,
            cron: cron.to_owned(),
            timezone: String::new(), // Follow the server timezone.
            input_payload: input_payload.clone(),
        },
    )
}

#[cfg(test)]
#[path = "_tests/companion_install.rs"]
mod tests;
