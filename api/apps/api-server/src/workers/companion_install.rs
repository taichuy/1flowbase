use anyhow::Result;
use control_plane::{
    application::{
        ApplicationArchiveApplication, ApplicationArchiveEntry, ApplicationArchiveService,
        ImportApplicationArchiveCommand, PreviewApplicationArchiveCommand,
    },
    application_public_api::{
        mapping::ApplicationApiMappingConfig,
        publications::{ApplicationPublicationService, PublishApplicationCommand},
        workflow_schedule::{
            ReplaceWorkflowScheduleTriggerCommand, WorkflowScheduleTriggerService,
        },
    },
    ports::AuthRepository,
};
use domain::{ApplicationType, WorkflowTriggerType};
use plugin_framework::ManagedApplicationContribution;
use serde_json::Value;
use uuid::Uuid;

use crate::app_state::ApiState;

pub(super) async fn provision(
    state: &ApiState,
    actor_user_id: Uuid,
    app: &ManagedApplicationContribution,
    store: &storage_durable_postgres::MainDurableStore,
) -> Result<Uuid> {
    // Do not discover or impersonate a more privileged user on behalf of an installer.
    let actor = store.load_actor_context_for_user(actor_user_id).await?;
    anyhow::ensure!(
        actor.is_root && actor.current_workspace_id == state.bootstrap_workspace_id,
        "companion requires a root workspace installer"
    );
    let store = store.for_actor(actor);
    let service = ApplicationArchiveService::new(store.clone());
    let command = archive_command(actor_user_id, app);
    let preview = service
        .preview_archive(PreviewApplicationArchiveCommand {
            actor_user_id,
            entry: command.entry.clone(),
            resources: command.resources.clone(),
        })
        .await?;
    // Unlike editable archive imports, signed companions cannot publish placeholders.
    anyhow::ensure!(
        preview.unresolved_nodes.is_empty(),
        "unresolved companion workflow nodes"
    );
    let application_id = service.import_archive(command).await?.application.id;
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

fn archive_command(
    actor_user_id: Uuid,
    app: &ManagedApplicationContribution,
) -> ImportApplicationArchiveCommand {
    ImportApplicationArchiveCommand {
        actor_user_id,
        name: None,
        description: None,
        // Companion ownership is frozen by register_companion, not a template release.
        source_extension_installation_id: None,
        resources: Default::default(),
        entry: ApplicationArchiveEntry {
            template_id: String::new(),
            release_version: 0,
            exported_from_system_version: String::new(),
            exported_at: String::new(),
            application: ApplicationArchiveApplication {
                application_type: ApplicationType::Workflow.as_str().into(),
                workflow_trigger_type: Some(WorkflowTriggerType::Schedule.as_str().into()),
                name: app.name.clone(),
                description: app.description.clone(),
                icon: None,
                icon_type: None,
                icon_background: None,
            },
            flow_document: app.flow_document.clone(),
            dependencies: Vec::new(),
            // Write once via replace_trigger so cron validation is not bypassed.
            workflow_trigger_config: None,
        },
    }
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
