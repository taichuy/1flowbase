//! Installation is reconciled after publication and on the existing schedule tick.
//! Never seed an application from a speculative or rolled-back generation.
use crate::app_state::ApiState;
use anyhow::{ensure, Context, Result};
use api_host_kernel::managed_services::ManagedServiceRegistration;
use control_plane::system_recovery::SystemWriteOwner;
use control_plane_contracts::ports::{PluginRepository, PortableTemplateTransactionRepository};
use plugin_framework::ManagedApplicationContribution;
use std::sync::Arc;

pub(crate) fn after_publication(state: &Arc<ApiState>) {
    if !state
        .console_surface_registry
        .managed_services()
        .iter()
        .any(|s| !s.declaration.application_contributions.is_empty())
    {
        return;
    }
    let weak = Arc::downgrade(state);
    tokio::spawn(async move {
        let Some(state) = weak.upgrade() else { return };
        let Ok(_permit) = state
            .system_maintenance
            .try_enter_write(SystemWriteOwner::WorkflowScheduleDispatch)
        else {
            return;
        };
        reconcile(&state).await;
    });
}

pub(super) async fn reconcile(state: &ApiState) {
    for service in state.console_surface_registry.managed_services() {
        for app in &service.declaration.application_contributions {
            if let Err(error) = install_missing(state, service, app).await {
                tracing::error!(plugin=%service.plugin_code, contribution=%app.code, error=?error, "managed schedule import failed");
            }
        }
    }
}

async fn install_missing(
    state: &ApiState,
    service: &ManagedServiceRegistration,
    app: &ManagedApplicationContribution,
) -> Result<()> {
    let workspace = state.bootstrap_workspace_id;
    let publisher = service.publisher_namespace.as_str();
    let plugin = service.plugin_code.as_str();
    if state
        .store
        .companion_known(workspace, publisher, plugin, &app.code)
        .await?
    {
        return Ok(());
    }
    let paths = app.operation_paths()?;
    // Shared portable installation lock and native savepoints: no visible half-published app.
    let mut tx = state.store.begin_portable_template_transaction().await?;
    let store = &tx.repository;
    let result: Result<()> = async {
        if store
            .companion_known(workspace, publisher, plugin, &app.code)
            .await?
        {
            return Ok(());
        }
        let owner = store
            .get_installation(service.installation_id)
            .await?
            .context("managed owner missing")?;
        ensure!(
            owner.scope_id == domain::SYSTEM_SCOPE_ID
                && owner.organization == publisher
                && owner.provider_code == plugin
                && owner.plugin_version == service.plugin_version
                && owner.desired_state == domain::PluginDesiredState::ActiveRequested
                && owner.verification_status == domain::PluginVerificationStatus::Valid
                && owner.signature_status == domain::ExtensionSignatureStatus::Verified
                && owner.metadata_json["managed_service"]["application_contributions"]
                    == serde_json::to_value(&service.declaration.application_contributions)?,
            "managed workflow owner mismatch"
        );
        let id = super::companion_install::provision(state, owner.created_by, app, store).await?;
        store
            .register_companion(workspace, publisher, plugin, &app.code, id, &paths)
            .await?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tx.guard.rollback().await?;
        return Err(error);
    }
    tx.guard.commit().await
}
