pub mod mcp_projection;
mod mcp_template;
mod notification_mcp;
pub use mcp_template::{prepare_managed_mcp_bundle_template, prepare_managed_mcp_template};
mod schema;
pub use schema::prepare_managed_schema_plan;

use super::{HostContributionGrantPolicy, PluginContributionAuthorityService};
use crate::ports::{
    ManagedSchemaRepository, McpManagementRepository, ModelDefinitionRepository,
    PluginContributionAuthorityRepository, PluginRepository, RoleConsolePolicyReader,
};
use anyhow::Result;
use async_trait::async_trait;
use std::path::PathBuf;

/// Business preparation shared by every enable and version-selection entry point.
#[async_trait]
pub trait ManagedPluginActivationPort: Send + Sync {
    async fn prepare(
        &self,
        actor: &domain::ActorContext,
        installation_id: uuid::Uuid,
    ) -> Result<()>;
}

pub struct ManagedPluginActivationService<R> {
    repository: R,
    node_id: String,
    install_root: PathBuf,
    pub(super) admitted_schema: Option<(uuid::Uuid, uuid::Uuid)>,
}
impl<R> ManagedPluginActivationService<R> {
    pub fn new(repository: R, node_id: String, install_root: PathBuf) -> Self {
        Self {
            repository,
            node_id,
            install_root,
            admitted_schema: None,
        }
    }
}
#[async_trait]
impl<R> ManagedPluginActivationPort for ManagedPluginActivationService<R>
where
    R: PluginRepository
        + PluginContributionAuthorityRepository
        + RoleConsolePolicyReader
        + ManagedSchemaRepository
        + McpManagementRepository
        + ModelDefinitionRepository
        + Clone
        + Send
        + Sync,
{
    async fn prepare(
        &self,
        actor: &domain::ActorContext,
        installation_id: uuid::Uuid,
    ) -> Result<()> {
        let (manifest, package_root) =
            super::contribution_authority::verified_installed_managed_artifact(
                &self.repository,
                &self.node_id,
                &self.install_root,
                installation_id,
            )
            .await?
            .ok_or(crate::errors::ControlPlaneError::InvalidInput(
                "managed_contribution_installation_required",
            ))?;
        // Managed version switches also enter here directly, before any durable grants.
        super::ensure_plugin_host_minimum(
            &manifest.minimum_host_version,
            &super::current_plugin_host_version(),
        )?;
        super::dependencies::activation_preflight(
            &self.repository,
            &self.node_id,
            actor.current_workspace_id,
            installation_id,
            &manifest,
        )
        .await?;
        // Read and validate the complete package before authority/schema/MCP writes.
        let notification_template = notification_mcp::prepare(actor, installation_id, &manifest)?;
        let template = if let Some(reference) = manifest
            .managed_service
            .as_ref()
            .and_then(|service| service.mcp_instance.as_ref())
            .and_then(|instance| instance.template.as_ref())
        {
            let package = mcp_template::load_managed_mcp_bundle(&package_root, reference).await?;
            Some(prepare_managed_mcp_bundle_template(
                actor,
                installation_id,
                &manifest,
                package,
            )?)
        } else {
            match notification_template {
                Some(template) => Some(template),
                None => prepare_managed_mcp_template(actor, installation_id, &manifest)?,
            }
        };
        PluginContributionAuthorityService::new(
            self.repository.clone(),
            HostContributionGrantPolicy::root_composition(),
        )
        .with_node_id(self.node_id.clone())
        .prepare_activation_authority(actor, installation_id, &manifest)
        .await?;
        // Approval is durable even if later schema application or activation fails. Retry reuses
        // exact approvals; failed activation must never erase a concurrent grant or revoke.
        if self.admitted_schema != Some((actor.current_workspace_id, installation_id)) {
            apply_manifest_schema(&self.repository, actor.current_workspace_id, &manifest).await?;
        }
        if let Some(template) = template {
            self.repository
                .seed_mcp_bundle_graph_once_atomically(&template)
                .await?;
        }
        Ok(())
    }
}

/// Compile and apply only the declaration from the content-verified package.
pub(super) async fn apply_manifest_schema<
    R: ManagedSchemaRepository + ModelDefinitionRepository,
>(
    repository: &R,
    workspace: uuid::Uuid,
    manifest: &plugin_framework::PluginManifestV1,
) -> Result<
    Option<(
        crate::ports::ManagedSchemaPreview,
        crate::ports::ManagedSchemaApplyReceipt,
    )>,
> {
    if manifest.data_models.is_empty() {
        return Ok(None);
    }
    let owner = plugin_framework::PluginSchemaOwner {
        publisher_namespace: manifest.publisher_namespace.clone(),
        plugin_code: manifest.plugin_code()?.to_string(),
        plugin_version: manifest.version.clone(),
    };
    let (plan, preview) =
        prepare_managed_schema_plan(repository, workspace, owner, &manifest.data_models).await?;
    Ok(Some((
        preview,
        repository.apply_managed_schema(&plan).await?,
    )))
}
