use domain::{ActorContext, PluginDesiredState};
use plugin_framework::{FrontendBlockCodeModuleManifest, PluginShellSurfaceMenuEntryManifest};
use std::path::PathBuf;
use storage_durable_postgres::MainDurableStore;

/// Package content is frozen with the serving router, but installation authority is live.
#[derive(Debug, Clone)]
pub struct RegisteredShellSurface {
    pub installation_id: uuid::Uuid,
    pub surface_id: String,
    pub plugin_code: String,
    pub plugin_version: String,
    pub contribution_code: String,
    pub slot: String,
    pub title: String,
    pub title_zh: Option<String>,
    pub menu_entry: Option<PluginShellSurfaceMenuEntryManifest>,
    pub required_roles: Vec<String>,
    pub required_permissions: Vec<String>,
    pub source: String,
    pub language: String,
    pub source_sha256: String,
    pub code_modules: Vec<FrontendBlockCodeModuleManifest>,
    pub package_root: PathBuf,
}

impl RegisteredShellSurface {
    pub fn allows_actor(&self, actor: &ActorContext) -> bool {
        (self.required_roles.is_empty()
            || self.required_roles.iter().any(|role| {
                role == &actor.effective_display_role
                    || (actor.is_root && matches!(role.as_str(), "root" | "admin"))
            }))
            && self
                .required_permissions
                .iter()
                .all(|code| actor.has_permission(code))
    }

    pub async fn is_available_to(
        &self,
        store: &MainDurableStore,
        actor: &ActorContext,
    ) -> anyhow::Result<bool> {
        use control_plane::ports::PluginRepository;
        if !self.allows_actor(actor) {
            return Ok(false);
        }
        Ok(store
            .get_installation(self.installation_id)
            .await?
            .is_some_and(|current| {
                current.scope_id == domain::SYSTEM_SCOPE_ID
                    && current.provider_code == self.plugin_code
                    && current.plugin_version == self.plugin_version
                    && current.desired_state == PluginDesiredState::ActiveRequested
                    && domain::managed_installation_scope(&current, domain::DEFAULT_SCOPE_ID)
                        == domain::SYSTEM_SCOPE_ID
            }))
    }
}

#[cfg(test)]
#[path = "_tests/shell_surface.rs"]
mod tests;
