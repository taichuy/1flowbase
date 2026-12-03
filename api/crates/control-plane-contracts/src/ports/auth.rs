#[path = "auth_lifecycle.rs"]
mod lifecycle;
pub use lifecycle::*;

use async_trait::async_trait;
use domain::{
    ActorContext, ApiKeyRecord, AuditLogRecord, AuthenticationConnectionRecord, DataModelScopeKind,
    LoginEntryRecord, PermissionDefinition, RoleTemplate, ScopeContext, TenantRecord,
    UserAuthIdentity, UserRecord, VerifiedExternalIdentity, WorkspaceRecord,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// Host-owned authenticated encryption for a connection's private configuration.
/// The connection identity is authenticated associated data, never caller-selected ciphertext.
pub trait AuthenticationSecretCodec: Send + Sync {
    fn seal(
        &self,
        connection_id: Uuid,
        secrets: &serde_json::Value,
    ) -> anyhow::Result<serde_json::Value>;
    fn open(
        &self,
        connection_id: Uuid,
        envelope: &serde_json::Value,
    ) -> anyhow::Result<serde_json::Value>;
}

#[async_trait]
pub trait ConsolePermissionCatalogRepository: Send + Sync {
    /// Atomically record the complete catalog and grant only first-seen operations.
    /// The first catalog is a baseline; reappearing IDs must never become new again.
    async fn sync_console_permission_catalog(
        &self,
        catalog: &crate::CompiledConsolePolicyCatalog,
    ) -> anyhow::Result<()>;
}

#[async_trait]
pub trait BootstrapRepository: Send + Sync {
    async fn replace_login_entry_public_ui_block_if_matches(
        &self,
        login_entry_id: Uuid,
        expected: &str,
        replacement: &str,
    ) -> anyhow::Result<bool>;
    async fn upsert_login_entry(&self, authenticator: &LoginEntryRecord) -> anyhow::Result<()>;
    async fn upsert_permission_catalog(
        &self,
        permissions: &[PermissionDefinition],
    ) -> anyhow::Result<()>;
    async fn upsert_root_tenant(&self) -> anyhow::Result<TenantRecord>;
    async fn root_workspace_requires_official_catalog_seed(
        &self,
        workspace_name: &str,
    ) -> anyhow::Result<bool>;
    async fn upsert_workspace(
        &self,
        tenant_id: Uuid,
        workspace_name: &str,
    ) -> anyhow::Result<WorkspaceRecord> {
        Ok(self
            .upsert_workspace_for_bootstrap(tenant_id, workspace_name)
            .await?
            .workspace)
    }
    async fn upsert_workspace_for_bootstrap(
        &self,
        tenant_id: Uuid,
        workspace_name: &str,
    ) -> anyhow::Result<WorkspaceBootstrapResult>;
    async fn upsert_root_workspace_with_official_catalog(
        &self,
        tenant_id: Uuid,
        workspace_name: &str,
        seed: &crate::i18n_catalog::VerifiedOfficialCatalogSeed,
    ) -> anyhow::Result<WorkspaceRecord> {
        Ok(self
            .upsert_root_workspace_with_official_catalog_for_bootstrap(
                tenant_id,
                workspace_name,
                seed,
            )
            .await?
            .workspace)
    }
    async fn upsert_root_workspace_with_official_catalog_for_bootstrap(
        &self,
        tenant_id: Uuid,
        workspace_name: &str,
        seed: &crate::i18n_catalog::VerifiedOfficialCatalogSeed,
    ) -> anyhow::Result<WorkspaceBootstrapResult>;
    async fn upsert_root_role(
        &self,
        workspace_id: Uuid,
        templates: &[RoleTemplate],
    ) -> anyhow::Result<()>;
    async fn seed_workspace_role_templates(
        &self,
        workspace_id: Uuid,
        templates: &[RoleTemplate],
    ) -> anyhow::Result<()>;
    async fn upsert_builtin_roles(
        &self,
        workspace_id: Uuid,
        templates: &[RoleTemplate],
    ) -> anyhow::Result<()> {
        let root_templates = templates
            .iter()
            .filter(|template| matches!(template.scope_kind, domain::RoleScopeKind::System))
            .cloned()
            .collect::<Vec<_>>();
        self.upsert_root_role(workspace_id, &root_templates).await?;
        let workspace_templates = templates
            .iter()
            .filter(|template| matches!(template.scope_kind, domain::RoleScopeKind::Workspace))
            .cloned()
            .collect::<Vec<_>>();
        self.seed_workspace_role_templates(workspace_id, &workspace_templates)
            .await
    }
    async fn upsert_root_user(
        &self,
        workspace_id: Uuid,
        account: &str,
        email: &str,
        password_hash: &str,
        name: &str,
        nickname: &str,
    ) -> anyhow::Result<UserRecord>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceBootstrapResult {
    pub workspace: WorkspaceRecord,
    pub created: bool,
}

#[async_trait]
pub trait AuthRepository: Send + Sync {
    /// Check session scope against persisted workspace, tenant and membership state.
    /// Adapters without lifecycle state must not report access as verified.
    async fn verify_workspace_access(
        &self,
        _user_id: Uuid,
        _tenant_id: Uuid,
        _workspace_id: Uuid,
        _is_root: bool,
    ) -> anyhow::Result<()> {
        Err(crate::ControlPlaneContractError::PermissionDenied("workspace_access_denied").into())
    }
    async fn find_authentication_connection(
        &self,
        id: Uuid,
    ) -> anyhow::Result<Option<AuthenticationConnectionRecord>>;
    async fn find_login_entry(&self, id: Uuid) -> anyhow::Result<Option<LoginEntryRecord>>;
    async fn list_login_entries(&self) -> anyhow::Result<Vec<LoginEntryRecord>> {
        Ok(self
            .find_login_entry(domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID)
            .await?
            .into_iter()
            .collect())
    }
    async fn find_user_for_password_login(
        &self,
        connection_id: Uuid,
        identifier: &str,
    ) -> anyhow::Result<Option<UserRecord>>;
    async fn find_user_by_id(&self, user_id: Uuid) -> anyhow::Result<Option<UserRecord>>;
    async fn find_user_for_verified_external_identity(
        &self,
        identity: &VerifiedExternalIdentity,
    ) -> anyhow::Result<Option<UserRecord>>;
    async fn bind_verified_external_identity(
        &self,
        user_id: Uuid,
        identity: &VerifiedExternalIdentity,
        audit: &AuditLogRecord,
    ) -> anyhow::Result<UserAuthIdentity>;
    async fn default_scope_for_user(&self, user_id: Uuid) -> anyhow::Result<ScopeContext>;
    async fn load_actor_context_for_user(
        &self,
        actor_user_id: Uuid,
    ) -> anyhow::Result<ActorContext>;
    async fn load_actor_context(
        &self,
        user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
        display_role: Option<&str>,
    ) -> anyhow::Result<ActorContext>;
    /// Validate workspace access and resolve the current role without loading legacy grants.
    async fn resolve_actor_role(
        &self,
        user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
        display_role: Option<&str>,
    ) -> anyhow::Result<ActorContext> {
        self.load_actor_context(user_id, tenant_id, workspace_id, display_role)
            .await
    }

    async fn resolve_loaded_user_role(
        &self,
        user: &UserRecord,
        tenant_id: Uuid,
        workspace_id: Uuid,
        display_role: Option<&str>,
    ) -> anyhow::Result<ActorContext> {
        self.resolve_actor_role(user.id, tenant_id, workspace_id, display_role)
            .await
    }

    async fn load_actor_context_for_bound_role(
        &self,
        user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
        role_code: &str,
    ) -> anyhow::Result<ActorContext> {
        self.load_actor_context(user_id, tenant_id, workspace_id, Some(role_code))
            .await
    }
    async fn update_password_hash(
        &self,
        user_id: Uuid,
        password_hash: &str,
        actor_id: Uuid,
    ) -> anyhow::Result<i64>;
    async fn update_profile(&self, input: &UpdateProfileInput) -> anyhow::Result<UserRecord>;
    async fn update_user_meta(&self, input: &UpdateUserMetaInput) -> anyhow::Result<UserRecord>;
    async fn bump_session_version(&self, user_id: Uuid, actor_id: Uuid) -> anyhow::Result<i64>;
    async fn list_permissions(&self) -> anyhow::Result<Vec<PermissionDefinition>>;
    async fn append_audit_log(&self, event: &AuditLogRecord) -> anyhow::Result<()>;
}

#[async_trait]
pub trait LoginEntrySettingsRepository: Send + Sync {
    async fn create_login_entry(&self, login_entry: &LoginEntryRecord) -> anyhow::Result<()>;
    async fn update_login_entry(&self, login_entry: &LoginEntryRecord) -> anyhow::Result<()>;
    async fn delete_login_entry(&self, id: Uuid) -> anyhow::Result<()>;
    async fn update_login_entry_order(&self, ids: &[Uuid]) -> anyhow::Result<()>;
}

#[derive(Debug, Clone)]
pub struct CreateApiKeyInput {
    pub id: Uuid,
    pub name: String,
    pub token_hash: String,
    pub token_prefix: String,
    pub key_kind: domain::ApiKeyKind,
    pub application_id: Option<Uuid>,
    pub role_code: Option<String>,
    pub creator_user_id: Uuid,
    pub tenant_id: Uuid,
    pub scope_kind: DataModelScopeKind,
    pub scope_id: Uuid,
    pub enabled: bool,
    pub expires_at: Option<OffsetDateTime>,
}

#[async_trait]
pub trait ApiKeyRepository: Send + Sync {
    async fn create_api_key(&self, input: &CreateApiKeyInput) -> anyhow::Result<ApiKeyRecord>;
    async fn find_api_key_by_token_hash(
        &self,
        token_hash: &str,
    ) -> anyhow::Result<Option<ApiKeyRecord>>;
    async fn mark_api_key_used(&self, api_key_id: Uuid) -> anyhow::Result<()>;
    async fn list_user_api_keys(
        &self,
        creator_user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
    ) -> anyhow::Result<Vec<ApiKeyRecord>>;
    async fn revoke_user_api_key(
        &self,
        api_key_id: Uuid,
        creator_user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
    ) -> anyhow::Result<()>;
    async fn list_application_api_keys(
        &self,
        application_id: Uuid,
        creator_user_id: Uuid,
    ) -> anyhow::Result<Vec<ApiKeyRecord>>;
    async fn revoke_application_api_key(
        &self,
        api_key_id: Uuid,
        application_id: Uuid,
        creator_user_id: Uuid,
    ) -> anyhow::Result<()>;
}

#[async_trait]
pub trait WorkspaceRepository: Send + Sync {
    async fn get_workspace(&self, workspace_id: Uuid) -> anyhow::Result<Option<WorkspaceRecord>>;
    async fn list_accessible_workspaces(
        &self,
        user_id: Uuid,
    ) -> anyhow::Result<Vec<WorkspaceRecord>>;
    async fn get_accessible_workspace(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
    ) -> anyhow::Result<Option<WorkspaceRecord>>;
    async fn update_workspace(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
        name: &str,
        logo_url: Option<&str>,
        introduction: &str,
    ) -> anyhow::Result<WorkspaceRecord>;
}
#[derive(Debug, Clone)]
pub struct CreateMemberInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub account: String,
    pub email: String,
    pub phone: Option<String>,
    pub password_hash: String,
    pub name: String,
    pub nickname: String,
    pub introduction: String,
    pub email_login_enabled: bool,
    pub phone_login_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct CreateSelfRegisteredMemberInput {
    pub connection_id: Uuid,
    pub account: String,
    pub email: String,
    pub password_hash: String,
}

/// Host-verified external identity; storage must atomically create only a normal member.
#[derive(Debug, Clone)]
pub struct CreateExternalRegisteredMemberInput {
    pub identity: VerifiedExternalIdentity,
    pub email: String,
    /// Validated onboarding hints. Storage resolves account collisions atomically.
    pub account: Option<String>,
    /// Explicit provider-owned name hint. No account-derived default is applied.
    pub name: Option<String>,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    pub audit: AuditLogRecord,
}

#[async_trait]
pub trait ExternalRegistrationRepository: Send + Sync {
    /// Concurrent registration of the same identity returns the same user. Email collisions
    /// with another identity fail closed; email is never an identity merge key.
    async fn create_external_registered_member(
        &self,
        input: &CreateExternalRegisteredMemberInput,
    ) -> anyhow::Result<UserRecord>;
}

#[derive(Debug, Clone)]
pub struct UpdateMemberInput {
    pub actor_user_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub nickname: String,
    pub email: String,
    pub phone: Option<String>,
    pub introduction: String,
}

#[derive(Debug, Clone)]
pub struct UpdateProfileInput {
    pub actor_user_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub nickname: String,
    pub email: String,
    pub phone: Option<String>,
    pub avatar_url: Option<String>,
    pub introduction: String,
    pub preferred_locale: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UpdateUserMetaInput {
    pub actor_user_id: Uuid,
    pub user_id: Uuid,
    pub meta: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct CreateWorkspaceRoleInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub code: String,
    pub name: String,
    pub introduction: String,
    pub auto_grant_new_permissions: bool,
    pub is_default_member_role: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateWorkspaceRoleInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub role_code: String,
    pub name: String,
    pub introduction: String,
    pub auto_grant_new_permissions: Option<bool>,
    pub is_default_member_role: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct RoleDataPolicyDefaultsInput {
    pub can_view: bool,
    pub can_create: bool,
    pub can_update: bool,
    pub can_delete: bool,
    pub default_view_scope: domain::RoleDataPolicyScope,
    pub default_update_scope: domain::RoleDataPolicyScope,
    pub default_delete_scope: domain::RoleDataPolicyScope,
}

#[derive(Debug, Clone)]
pub struct RoleDataModelPolicyInput {
    pub data_model_id: Uuid,
    pub can_create_override: Option<bool>,
    pub view_scope_override: Option<domain::RoleDataPolicyScope>,
    pub update_scope_override: Option<domain::RoleDataPolicyScope>,
    pub delete_scope_override: Option<domain::RoleDataPolicyScope>,
}

#[derive(Debug, Clone)]
pub struct ReplaceRoleDataPolicyInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub role_code: String,
    pub default_policy: RoleDataPolicyDefaultsInput,
    pub model_policies: Vec<RoleDataModelPolicyInput>,
}

#[derive(Debug, Clone)]
pub struct RoleDataPolicyView {
    pub role_code: String,
    pub default_policy: domain::RoleDataPolicyRecord,
    pub model_policies: Vec<domain::RoleDataModelPolicyRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RoleApplicationScopeView {
    pub role_code: String,
    pub kind_tree: Vec<RoleApplicationScopeKind>,
    pub rules: Vec<ReplaceRoleApplicationKindScopeRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RoleApplicationScopeKind {
    pub key: &'static str,
    pub kind: Option<domain::ApplicationKind>,
    pub application_type: domain::ApplicationType,
    pub workflow_trigger_type: Option<domain::WorkflowTriggerType>,
    pub label: &'static str,
    pub children: Vec<Self>,
}

impl RoleApplicationScopeKind {
    pub fn for_locale(locale: &str) -> Vec<Self> {
        fn project(
            nodes: &[domain::application::ApplicationKindNode],
            locale: &str,
        ) -> Vec<RoleApplicationScopeKind> {
            nodes
                .iter()
                .map(|n| RoleApplicationScopeKind {
                    key: n.key,
                    kind: n.kind,
                    application_type: n.application_type,
                    workflow_trigger_type: n.workflow_trigger_type,
                    label: if locale == "zh_Hans" {
                        n.zh_hans
                    } else {
                        n.en_us
                    },
                    children: project(n.children, locale),
                })
                .collect()
        }
        project(domain::APPLICATION_KIND_TREE, locale)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReplaceRoleApplicationKindScopeRule {
    pub kind: domain::ApplicationKind,
    pub mode: domain::RoleApplicationScopeMode,
    pub application_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RoleApplicationScopeItem {
    pub updated_at: time::OffsetDateTime,
    pub selected: bool,
    pub id: Uuid,
    pub kind: domain::ApplicationKind,
    pub name: String,
    pub description: String,
    pub application_type: domain::ApplicationType,
    pub workflow_trigger_type: Option<domain::WorkflowTriggerType>,
    pub api_enabled: bool,
    pub extension_method: Option<String>,
    pub extension_slug: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct RoleApplicationScopePageQuery {
    pub kind: domain::ApplicationKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
}
impl RoleApplicationScopePageQuery {
    pub fn page(&self) -> u32 {
        self.page.unwrap_or(1).max(1)
    }
    pub fn page_size(&self) -> u32 {
        self.page_size.unwrap_or(10).clamp(1, 50)
    }
}

#[derive(Debug, Clone)]
pub struct RoleApplicationScopeApplicationsPage {
    pub role_code: String,
    pub kind: domain::ApplicationKind,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub items: Vec<RoleApplicationScopeItem>,
}

#[derive(Debug, Clone)]
pub struct ReplaceRoleApplicationScopeInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub role_code: String,
    pub locale: String,
    pub rules: Vec<ReplaceRoleApplicationKindScopeRule>,
}

#[derive(Debug, Clone)]
pub struct ReplaceRoleConsolePolicyInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub role_code: String,
    pub groups: Vec<domain::RoleConsoleGroupPolicy>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RoleConsolePolicyMigrationSource {
    pub permission_resources: Vec<String>,
    pub exact_permission_codes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleConsolePolicyMigrationGrantInventory {
    pub role_id: Uuid,
    pub workspace_id: Uuid,
    pub role_code: String,
    pub source_grants: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RoleConsolePolicyMigrationRehearsalInput {
    pub run_id: Uuid,
    pub source_contract: String,
    pub source: RoleConsolePolicyMigrationSource,
    pub plan: crate::console_policy_migration::CompiledConsolePolicyMigrationPlan,
    pub previews: Vec<crate::console_policy_migration::ConsolePolicyMigrationPreview>,
    pub actor_previews: Vec<crate::console_policy_migration::ConsolePolicyMigrationActorPreview>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleConsolePolicyMigrationCutoverMarker {
    Legacy,
    Fenced,
    ConsolePolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleConsolePolicyMigrationCutoverState {
    pub marker: RoleConsolePolicyMigrationCutoverMarker,
    pub run_id: Option<Uuid>,
    pub catalog_fingerprint: Option<String>,
    pub mapping_fingerprint: Option<String>,
}

#[async_trait]
pub trait RoleConsolePolicyMigrationRepository: Send + Sync {
    async fn list_role_console_policy_migration_grants(
        &self,
        source: &RoleConsolePolicyMigrationSource,
    ) -> anyhow::Result<Vec<RoleConsolePolicyMigrationGrantInventory>>;
    async fn rehearse_role_console_policy_migration(
        &self,
        input: &RoleConsolePolicyMigrationRehearsalInput,
    ) -> anyhow::Result<()>;
    async fn apply_role_console_policy_migration(
        &self,
        input: &RoleConsolePolicyMigrationRehearsalInput,
        actor_user_id: Uuid,
    ) -> anyhow::Result<()>;
    async fn finalize_role_console_policy_migration(
        &self,
        run_id: Uuid,
        actor_user_id: Uuid,
    ) -> anyhow::Result<()>;
    async fn rollback_role_console_policy_migration(
        &self,
        run_id: Uuid,
        actor_user_id: Uuid,
    ) -> anyhow::Result<()>;
    async fn role_console_policy_migration_cutover_state(
        &self,
    ) -> anyhow::Result<RoleConsolePolicyMigrationCutoverState>;
}

#[async_trait]
pub trait RoleConsolePolicyReader: Send + Sync {
    async fn load_role_console_policies_for_user(
        &self,
        actor: &ActorContext,
    ) -> anyhow::Result<Vec<domain::RoleConsolePolicy>>;
}

#[async_trait]
pub trait MemberRepository: Send + Sync {
    async fn load_actor_context_for_user(
        &self,
        actor_user_id: Uuid,
    ) -> anyhow::Result<ActorContext>;
    async fn create_member_with_default_role(
        &self,
        input: &CreateMemberInput,
    ) -> anyhow::Result<UserRecord>;
    async fn update_member_profile(&self, input: &UpdateMemberInput) -> anyhow::Result<UserRecord>;
    async fn disable_member(&self, actor_user_id: Uuid, target_user_id: Uuid)
        -> anyhow::Result<()>;
    async fn enable_member(&self, actor_user_id: Uuid, target_user_id: Uuid) -> anyhow::Result<()>;
    async fn delete_member(&self, actor_user_id: Uuid, target_user_id: Uuid) -> anyhow::Result<()>;
    async fn reset_member_password(
        &self,
        actor_user_id: Uuid,
        target_user_id: Uuid,
        password_hash: &str,
    ) -> anyhow::Result<()>;
    // Scoped entry points for MemberService. Retain the older call shapes for
    // existing repository callers; durable adapters must enforce this scope.
    async fn create_member_with_default_role_in_scope(
        &self,
        _actor: &ActorContext,
        input: &CreateMemberInput,
    ) -> anyhow::Result<UserRecord> {
        self.create_member_with_default_role(input).await
    }
    async fn update_member_profile_in_scope(
        &self,
        _actor: &ActorContext,
        input: &UpdateMemberInput,
    ) -> anyhow::Result<UserRecord> {
        self.update_member_profile(input).await
    }
    async fn disable_member_in_scope(
        &self,
        actor: &ActorContext,
        target_user_id: Uuid,
    ) -> anyhow::Result<()> {
        self.disable_member(actor.user_id, target_user_id).await
    }
    async fn enable_member_in_scope(
        &self,
        actor: &ActorContext,
        target_user_id: Uuid,
    ) -> anyhow::Result<()> {
        self.enable_member(actor.user_id, target_user_id).await
    }
    async fn delete_member_in_scope(
        &self,
        actor: &ActorContext,
        target_user_id: Uuid,
    ) -> anyhow::Result<()> {
        self.delete_member(actor.user_id, target_user_id).await
    }
    async fn reset_member_password_in_scope(
        &self,
        actor: &ActorContext,
        target_user_id: Uuid,
        password_hash: &str,
    ) -> anyhow::Result<()> {
        self.reset_member_password(actor.user_id, target_user_id, password_hash)
            .await
    }
    async fn replace_member_roles(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
        target_user_id: Uuid,
        role_codes: &[String],
    ) -> anyhow::Result<()>;
    async fn list_members(
        &self,
        workspace_id: Uuid,
        department_id: Option<Uuid>,
    ) -> anyhow::Result<Vec<UserRecord>>;
    async fn append_audit_log(&self, event: &AuditLogRecord) -> anyhow::Result<()>;
}

#[async_trait]
pub trait SelfRegistrationRepository: Send + Sync {
    async fn create_self_registered_member(
        &self,
        input: &CreateSelfRegisteredMemberInput,
    ) -> anyhow::Result<UserRecord>;
}

#[async_trait]
pub trait RoleRepository: Send + Sync {
    async fn bootstrap_workspace_id(&self) -> anyhow::Result<Uuid> {
        Ok(domain::DEFAULT_SCOPE_ID)
    }
    async fn load_actor_context_for_user(
        &self,
        actor_user_id: Uuid,
    ) -> anyhow::Result<ActorContext>;
    async fn list_roles(&self, workspace_id: Uuid) -> anyhow::Result<Vec<RoleTemplate>>;
    async fn get_workspace_console_settings_order(
        &self,
        _workspace_id: Uuid,
    ) -> anyhow::Result<WorkspaceConsoleSettingsOrder> {
        Ok(WorkspaceConsoleSettingsOrder {
            revision: 0,
            group_ids: Vec::new(),
        })
    }
    async fn replace_workspace_console_settings_order(
        &self,
        input: &ReplaceWorkspaceConsoleSettingsOrderInput,
    ) -> anyhow::Result<WorkspaceConsoleSettingsOrder> {
        Ok(WorkspaceConsoleSettingsOrder {
            revision: input.expected_revision + 1,
            group_ids: input.group_ids.clone(),
        })
    }
    async fn create_team_role(&self, input: &CreateWorkspaceRoleInput) -> anyhow::Result<()>;
    async fn update_team_role(&self, input: &UpdateWorkspaceRoleInput) -> anyhow::Result<()>;
    async fn delete_team_role(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
        role_code: &str,
    ) -> anyhow::Result<()>;
    async fn replace_role_permissions(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
        role_code: &str,
        permission_codes: &[String],
    ) -> anyhow::Result<()>;
    async fn list_role_permissions(
        &self,
        workspace_id: Uuid,
        role_code: &str,
    ) -> anyhow::Result<Vec<String>>;
    async fn get_role_console_policy(
        &self,
        workspace_id: Uuid,
        role_code: &str,
    ) -> anyhow::Result<domain::RoleConsolePolicy>;
    async fn replace_role_console_policy(
        &self,
        input: &ReplaceRoleConsolePolicyInput,
    ) -> anyhow::Result<domain::RoleConsolePolicy>;
    async fn list_role_application_scope_applications(
        &self,
        workspace_id: Uuid,
        role_code: &str,
        query: &RoleApplicationScopePageQuery,
    ) -> anyhow::Result<RoleApplicationScopeApplicationsPage>;
    async fn get_role_application_scope(
        &self,
        workspace_id: Uuid,
        role_code: &str,
        locale: &str,
    ) -> anyhow::Result<RoleApplicationScopeView>;
    async fn replace_role_application_scope(
        &self,
        input: &ReplaceRoleApplicationScopeInput,
    ) -> anyhow::Result<RoleApplicationScopeView>;
    async fn get_role_data_policy(
        &self,
        workspace_id: Uuid,
        role_code: &str,
    ) -> anyhow::Result<RoleDataPolicyView>;
    async fn replace_role_data_policy(
        &self,
        input: &ReplaceRoleDataPolicyInput,
    ) -> anyhow::Result<RoleDataPolicyView>;
    async fn append_audit_log(&self, event: &AuditLogRecord) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceConsoleSettingsOrder {
    pub revision: i64,
    pub group_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ReplaceWorkspaceConsoleSettingsOrderInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub expected_revision: i64,
    pub group_ids: Vec<String>,
}
