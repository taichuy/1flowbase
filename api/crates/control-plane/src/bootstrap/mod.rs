use access_control::{bootstrap_role_templates, permission_catalog};
use anyhow::Result;
use domain::LoginEntryRecord;

use crate::i18n_catalog::VerifiedOfficialCatalogSeed;
use crate::ports::BootstrapRepository;

#[derive(Debug, Clone)]
pub struct BootstrapConfig {
    pub workspace_name: String,
    pub root_account: String,
    pub root_email: String,
    pub root_password_hash: String,
    pub root_name: String,
    pub root_nickname: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootstrapResult {
    pub workspace_id: uuid::Uuid,
    pub root_user_id: uuid::Uuid,
}

pub struct BootstrapService<R> {
    repository: R,
}

pub async fn upsert_permission_catalog<R>(repository: &R) -> Result<()>
where
    R: BootstrapRepository,
{
    repository
        .upsert_permission_catalog(&permission_catalog())
        .await
}

pub async fn upsert_builtin_roles<R>(repository: &R, workspace_id: uuid::Uuid) -> Result<()>
where
    R: BootstrapRepository,
{
    repository
        .upsert_builtin_roles(workspace_id, &bootstrap_role_templates())
        .await
}

impl<R> BootstrapService<R>
where
    R: BootstrapRepository,
{
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn run(&self, config: &BootstrapConfig) -> Result<BootstrapResult> {
        self.run_without_official_catalog(config).await
    }

    pub async fn run_with_official_catalog(
        &self,
        config: &BootstrapConfig,
        seed: &VerifiedOfficialCatalogSeed,
    ) -> Result<BootstrapResult> {
        self.run_auth_bootstrap(config, Some(seed)).await
    }

    pub async fn run_with_official_catalog_loader<F>(
        &self,
        config: &BootstrapConfig,
        load_seed: F,
    ) -> Result<BootstrapResult>
    where
        F: FnOnce() -> Result<VerifiedOfficialCatalogSeed>,
    {
        if self
            .repository
            .root_workspace_requires_official_catalog_seed(&config.workspace_name)
            .await?
        {
            let seed = load_seed()?;
            self.run_with_official_catalog(config, &seed).await
        } else {
            self.run_without_official_catalog(config).await
        }
    }

    async fn run_without_official_catalog(
        &self,
        config: &BootstrapConfig,
    ) -> Result<BootstrapResult> {
        self.run_auth_bootstrap(config, None).await
    }

    async fn run_auth_bootstrap(
        &self,
        config: &BootstrapConfig,
        official_catalog: Option<&VerifiedOfficialCatalogSeed>,
    ) -> Result<BootstrapResult> {
        self.repository
            .replace_login_entry_public_ui_block_if_matches(
                domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
                crate::auth::public_ui::PREVIOUS_PASSWORD_LOCAL_PUBLIC_UI_BLOCK,
                crate::auth::public_ui::SELECTOR_PASSWORD_LOCAL_PUBLIC_UI_BLOCK,
            )
            .await?;
        self.repository
            .upsert_login_entry(&LoginEntryRecord {
                id: domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
                connection_id: domain::PASSWORD_LOCAL_CONNECTION_ID,
                auth_type: "password-local".into(),
                title: "Password".into(),
                enabled: true,
                is_builtin: true,
                sort_order: 0,
                public_ui_block: crate::auth::public_ui::PASSWORD_LOCAL_PUBLIC_UI_BLOCK.to_string(),
                options: crate::auth::public_ui::password_local_options(Some(
                    "Local password authentication".to_string(),
                )),
            })
            .await?;
        upsert_permission_catalog(&self.repository).await?;

        let tenant = self.repository.upsert_root_tenant().await?;
        let workspace_result = match official_catalog {
            Some(seed) => {
                self.repository
                    .upsert_root_workspace_with_official_catalog_for_bootstrap(
                        tenant.id,
                        &config.workspace_name,
                        seed,
                    )
                    .await?
            }
            None => {
                self.repository
                    .upsert_workspace_for_bootstrap(tenant.id, &config.workspace_name)
                    .await?
            }
        };
        let role_templates = bootstrap_role_templates();
        let root_role_templates = role_templates
            .iter()
            .filter(|role| matches!(role.scope_kind, domain::RoleScopeKind::System))
            .cloned()
            .collect::<Vec<_>>();
        self.repository
            .upsert_root_role(workspace_result.workspace.id, &root_role_templates)
            .await?;
        if workspace_result.created {
            let workspace_role_templates = role_templates
                .into_iter()
                .filter(|role| matches!(role.scope_kind, domain::RoleScopeKind::Workspace))
                .collect::<Vec<_>>();
            self.repository
                .seed_workspace_role_templates(
                    workspace_result.workspace.id,
                    &workspace_role_templates,
                )
                .await?;
        }
        let root_user = self
            .repository
            .upsert_root_user(
                workspace_result.workspace.id,
                &config.root_account,
                &config.root_email,
                &config.root_password_hash,
                &config.root_name,
                &config.root_nickname,
            )
            .await?;

        Ok(BootstrapResult {
            workspace_id: workspace_result.workspace.id,
            root_user_id: root_user.id,
        })
    }
}
