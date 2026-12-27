use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplicationManagementSortField {
    UpdatedAt,
    CreatedAt,
    Name,
    ApplicationType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplicationManagementSortDirection {
    Asc,
    Desc,
}

#[derive(Debug, Clone)]
pub struct ApplicationManagementQuery {
    pub filter: domain::ResourceFilterExpr,
    pub sort_field: ApplicationManagementSortField,
    pub sort_direction: ApplicationManagementSortDirection,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone)]
pub struct ApplicationManagementRecord {
    pub id: Uuid,
    pub application_type: domain::ApplicationType,
    pub workflow_trigger_type: Option<domain::WorkflowTriggerType>,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub icon_type: Option<String>,
    pub icon_background: Option<String>,
    pub created_by: Uuid,
    pub created_by_display_name: String,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub tags: Vec<domain::ApplicationTag>,
    pub publication_status: domain::ApplicationPublicationStatus,
    pub lifecycle_state: String,
    pub deletion_total_units: i64,
    pub deletion_completed_units: i64,
    pub api_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct ApplicationManagementPage {
    pub items: Vec<ApplicationManagementRecord>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Clone)]
pub enum CreateWorkflowTriggerConfig {
    Event {
        configuration: domain::event_center::WorkflowEventTriggerInput,
    },
    Schedule {
        cron: String,
        timezone: String,
        input_payload: serde_json::Value,
    },
    Extension {
        subpath: String,
        http_method: String,
        response_mode: String,
    },
}

#[derive(Debug, Clone)]
pub struct CreateApplicationInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub application_type: domain::ApplicationType,
    pub workflow_trigger_type: Option<domain::WorkflowTriggerType>,
    pub workflow_trigger_config: Option<CreateWorkflowTriggerConfig>,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub icon_type: Option<String>,
    pub icon_background: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UpdateApplicationInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub name: String,
    pub description: String,
    pub tag_ids: Vec<Uuid>,
    pub icon: Option<Option<String>>,
    pub icon_type: Option<Option<String>>,
    pub icon_background: Option<Option<String>>,
}

#[derive(Debug, Clone)]
pub struct DeleteApplicationInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct CreateApplicationTagInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct ApplicationEnvironmentVariableInput {
    pub name: String,
    pub value_type: String,
    pub value: serde_json::Value,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct ReplaceApplicationEnvironmentVariablesInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub variables: Vec<ApplicationEnvironmentVariableInput>,
}

#[derive(Debug, Clone)]
pub struct ReplaceApplicationJsDependencySelectionInput {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub installation_id: Uuid,
    pub provider_code: String,
    pub plugin_id: String,
    pub plugin_version: String,
    pub alias: String,
    pub package: String,
    pub version: String,
    pub target: String,
    pub artifact_path: String,
    pub artifact_hash: String,
    pub integrity: String,
    pub permissions: domain::JsDependencyPermissions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationArchiveReleaseDigest {
    pub application_id: Uuid,
    pub release_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationArchiveRelease {
    pub application_id: Uuid,
    pub release_version: i64,
    pub release_digest: String,
}

impl ReplaceApplicationJsDependencySelectionInput {
    pub fn from_catalog_entry(
        actor_user_id: Uuid,
        workspace_id: Uuid,
        application_id: Uuid,
        entry: domain::JsDependencyRegistryEntry,
    ) -> Self {
        Self {
            actor_user_id,
            workspace_id,
            application_id,
            installation_id: entry.installation_id,
            provider_code: entry.provider_code,
            plugin_id: entry.plugin_id,
            plugin_version: entry.plugin_version,
            alias: entry.alias,
            package: entry.package,
            version: entry.version,
            target: entry.target,
            artifact_path: entry.artifact_path,
            artifact_hash: entry.integrity.clone(),
            integrity: entry.integrity,
            permissions: entry.permissions,
        }
    }
}

#[async_trait]
pub trait ApplicationRepository: Send + Sync {
    /// One target, one snapshot. Intersect the caller's filtered role codes with
    /// current bindings, keeping each operation policy paired with its own scope.
    async fn load_personal_key_access(
        &self,
        _user_id: Uuid,
        _workspace_id: Uuid,
        _role_codes: &[&str],
        _target: Uuid,
    ) -> anyhow::Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        std::collections::BTreeSet<Uuid>,
    )> {
        anyhow::bail!("personal key access not supported")
    }

    /// Read effective grants and workspace shares in one snapshot. A specific
    /// target keeps the key-authentication path independent of workspace size.
    async fn load_application_use_access(
        &self,
        actor: &domain::ActorContext,
        _target: Option<Uuid>,
    ) -> anyhow::Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        std::collections::BTreeSet<Uuid>,
    )> {
        Ok((
            self.load_role_application_access_policies_for_user(actor)
                .await?,
            Default::default(),
        ))
    }

    /// Commit the active application update and its audit record in one transaction.
    async fn set_application_sharing(
        &self,
        _workspace_id: Uuid,
        _id: Uuid,
        _shared: bool,
        _audit: &domain::AuditLogRecord,
    ) -> anyhow::Result<()> {
        anyhow::bail!("application sharing not supported")
    }

    async fn settle_application_archive_releases(
        &self,
        workspace_id: Uuid,
        digests: &[ApplicationArchiveReleaseDigest],
    ) -> anyhow::Result<Vec<ApplicationArchiveRelease>> {
        let _ = (workspace_id, digests);
        anyhow::bail!("settle_application_archive_releases not implemented")
    }

    async fn record_application_extension_source(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        extension_installation_id: Uuid,
        actor_user_id: Uuid,
    ) -> anyhow::Result<()>;

    async fn has_application_extension_source(
        &self,
        workspace_id: Uuid,
        extension_installation_id: Uuid,
    ) -> anyhow::Result<bool>;

    async fn load_actor_context_for_user(
        &self,
        actor_user_id: Uuid,
    ) -> anyhow::Result<domain::ActorContext>;
    /// Only effective roles, paired with their own application scopes in the same snapshot.
    async fn load_role_application_access_policies_for_user(
        &self,
        actor: &domain::ActorContext,
    ) -> anyhow::Result<Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>>;
    async fn list_applications(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
    ) -> anyhow::Result<Vec<domain::ApplicationRecord>>;
    async fn create_application(
        &self,
        input: &CreateApplicationInput,
    ) -> anyhow::Result<domain::ApplicationRecord>;
    async fn update_application(
        &self,
        input: &UpdateApplicationInput,
    ) -> anyhow::Result<domain::ApplicationRecord>;
    async fn set_scoped_application_deletion_paused(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        paused: bool,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
    ) -> anyhow::Result<(String, i64, i64)>;

    async fn delete_application(&self, input: &DeleteApplicationInput) -> anyhow::Result<()>;
    async fn get_application(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRecord>>;
    /// Application keys are scoped to a workspace and its tenant, not to the
    /// creator's current membership. Tenant-aware adapters must also check status.
    async fn get_application_for_api_key(
        &self,
        _tenant_id: Uuid,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> anyhow::Result<Option<domain::ApplicationRecord>> {
        self.get_application(workspace_id, application_id).await
    }
    async fn list_application_tags(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
    ) -> anyhow::Result<Vec<domain::ApplicationTagCatalogEntry>>;
    async fn create_application_tag(
        &self,
        input: &CreateApplicationTagInput,
    ) -> anyhow::Result<domain::ApplicationTagCatalogEntry>;
    async fn list_application_environment_variables(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> anyhow::Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let _ = (workspace_id, application_id);
        anyhow::bail!("list_application_environment_variables not implemented")
    }
    async fn replace_application_environment_variables(
        &self,
        input: &ReplaceApplicationEnvironmentVariablesInput,
    ) -> anyhow::Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let _ = input;
        anyhow::bail!("replace_application_environment_variables not implemented")
    }
    async fn append_audit_log(&self, event: &domain::AuditLogRecord) -> anyhow::Result<()>;
}

#[async_trait]
pub trait ApplicationManagementRepository: Send + Sync {
    async fn list_application_management(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
        query: &ApplicationManagementQuery,
    ) -> anyhow::Result<ApplicationManagementPage>;
}

#[async_trait]
pub trait ApplicationJsDependencySelectionRepository: Send + Sync {
    async fn list_application_js_dependency_selections(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> anyhow::Result<Vec<domain::ApplicationJsDependencySelection>>;

    async fn replace_application_js_dependency_selection(
        &self,
        input: &ReplaceApplicationJsDependencySelectionInput,
    ) -> anyhow::Result<domain::ApplicationJsDependencySelection>;
}
