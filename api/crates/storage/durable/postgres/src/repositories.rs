use anyhow::Result;
use control_plane_contracts::ports::LifecyclePublicationCatalog;
use control_plane_contracts::ports::{
    ApplicationRepository, AuthRepository, BootstrapRepository, CreateApplicationInput,
    CreateMemberInput, FlowRepository, LoginEntrySettingsRepository, MemberRepository,
    UpdateProfileInput, WorkspaceRepository,
};
use control_plane_contracts::ControlPlaneContractError as ControlPlaneError;
use domain::{
    ActorContext, ApplicationRecord, AuditLogRecord, FlowChangeKind, FlowEditorState,
    LoginEntryRecord, PermissionDefinition, RoleScopeKind, TenantRecord, UserRecord,
    WorkspaceRecord,
};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::mappers::role_mapper::StoredRoleRow;

// The adapter binds the cleanup owner once; stores and switch leases share its observer.
pub(crate) type PluginCleanup = crate::privacy_masking_repository::PrivacyMaskingCleanup;

pub(crate) trait PluginLifecycleCleanup {
    fn handles_revocation(&self, permission: &str) -> bool;
    async fn remove_in_tx(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        installation_ids: &[Uuid],
    ) -> Result<()>;
    async fn transfer_in_tx(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        current: Uuid,
        target: Uuid,
        snapshots: &[domain::PluginContributionAuthoritySnapshot],
    ) -> Result<()>;
    fn invalidate_after_commit(&self, installation_id: Uuid);
}

#[derive(Clone)]
pub struct PgControlPlaneStore {
    pool: PgPool,
    pub(crate) trace_misses: tokio::sync::broadcast::Sender<(Uuid, Uuid, i32)>,
    pub(crate) application_deletion_wake: std::sync::Arc<tokio::sync::Notify>,
    pub(crate) portable_template_transaction: bool,
    pub(crate) managed_operations:
        std::sync::Arc<dyn control_plane_contracts::ports::ManagedOperationLifetime>,
    actor_override: Option<ActorContext>,
    workflow_ancestor_ids: Option<Vec<Uuid>>,
    pub(crate) application_lifecycle_observer:
        Option<std::sync::Arc<dyn control_plane_contracts::ports::ApplicationLifecycleObserver>>,
    pub(crate) communication_lifecycle_observer:
        Option<std::sync::Arc<dyn control_plane_contracts::ports::CommunicationLifecycleObserver>>,
    pub(crate) lifecycle_observer:
        Option<std::sync::Arc<dyn control_plane_contracts::ports::LifecycleFactObserver>>,
    pub(crate) agent_log_privacy:
        Option<std::sync::Arc<dyn control_plane_contracts::ports::AgentLogPrivacy>>,
    pub(crate) plugin_cleanup: PluginCleanup,
    pub(crate) runtime_table_name_policy: crate::RuntimeTableNamePolicy,
    pub(crate) lifecycle_publication_catalog: std::sync::Arc<LifecyclePublicationCatalog>,
}

impl PgControlPlaneStore {
    pub fn application_deletion_notify(&self) -> &tokio::sync::Notify {
        &self.application_deletion_wake
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub fn new(pool: PgPool) -> Self {
        Self {
            // Only wake hints, not jobs. A later status poll repeats a missed hint.
            trace_misses: tokio::sync::broadcast::channel(
                pool.options().get_max_connections() as usize
            )
            .0,
            pool,
            application_deletion_wake: Default::default(),
            portable_template_transaction: false,
            managed_operations: std::sync::Arc::new(
                crate::managed_operation_lifetime::ManagedOperationOwner::default(),
            ),
            actor_override: None,
            workflow_ancestor_ids: None,
            lifecycle_observer: None,
            application_lifecycle_observer: None,
            communication_lifecycle_observer: None,
            agent_log_privacy: None,
            plugin_cleanup: PluginCleanup::default(),
            runtime_table_name_policy: crate::RuntimeTableNamePolicy::default(),
            lifecycle_publication_catalog: std::sync::Arc::new(
                LifecyclePublicationCatalog::default(),
            ),
        }
    }

    pub fn with_workflow_ancestor_ids(mut self, workflow_ancestor_ids: Vec<Uuid>) -> Self {
        self.workflow_ancestor_ids = Some(workflow_ancestor_ids);
        self
    }

    /// Trusted execution context; explicit store ancestry survives spawned owner tasks.
    pub fn workflow_ancestor_ids(&self) -> Vec<Uuid> {
        self.workflow_ancestor_ids
            .clone()
            .unwrap_or_else(control_plane_contracts::ports::lifecycle_workflow_ancestor_ids)
    }

    pub(crate) fn lifecycle_observation_context(
        &self,
        scope: domain::event_center::EventSourceScope,
        producer_id: impl Into<String>,
    ) -> control_plane_contracts::ports::LifecycleObservationContext {
        let mut context = control_plane_contracts::ports::LifecycleObservationContext::trusted(
            scope,
            producer_id,
        );
        context.workflow_ancestor_ids = self.workflow_ancestor_ids();
        context
    }

    pub fn with_application_lifecycle_observer(
        mut self,
        observer: std::sync::Arc<dyn control_plane_contracts::ports::ApplicationLifecycleObserver>,
    ) -> Self {
        self.application_lifecycle_observer = Some(observer);
        self
    }
    pub fn with_communication_lifecycle_observer(
        mut self,
        observer: std::sync::Arc<
            dyn control_plane_contracts::ports::CommunicationLifecycleObserver,
        >,
    ) -> Self {
        self.communication_lifecycle_observer = Some(observer);
        self
    }

    pub fn with_lifecycle_observer(
        mut self,
        observer: std::sync::Arc<dyn control_plane_contracts::ports::LifecycleFactObserver>,
    ) -> Self {
        self.lifecycle_observer = Some(observer);
        self
    }

    pub fn with_agent_log_privacy(
        mut self,
        privacy: std::sync::Arc<dyn control_plane_contracts::ports::AgentLogPrivacy>,
    ) -> Self {
        self.agent_log_privacy = Some(privacy);
        self
    }

    pub fn with_privacy_masking_invalidation_observer(
        mut self,
        observer: std::sync::Arc<
            dyn control_plane_contracts::ports::PrivacyMaskingInvalidationObserver,
        >,
    ) -> Self {
        self.plugin_cleanup = PluginCleanup::new(observer);
        self
    }

    pub(crate) fn observe_lifecycle_commit(
        &self,
        input: &control_plane_contracts::ports::RecordLifecycleFactInput,
    ) {
        if let Some(observer) = &self.lifecycle_observer {
            observer.published(input);
        }
    }

    pub fn with_lifecycle_publication_catalog(
        mut self,
        catalog: LifecyclePublicationCatalog,
    ) -> Self {
        self.lifecycle_publication_catalog = std::sync::Arc::new(catalog);
        self
    }

    pub fn with_runtime_table_name_policy(
        mut self,
        runtime_table_name_policy: crate::RuntimeTableNamePolicy,
    ) -> Self {
        self.runtime_table_name_policy = runtime_table_name_policy;
        self
    }

    pub fn for_actor(&self, actor: ActorContext) -> Self {
        Self {
            pool: self.pool.clone(),
            trace_misses: self.trace_misses.clone(),
            application_deletion_wake: self.application_deletion_wake.clone(),
            portable_template_transaction: self.portable_template_transaction,
            managed_operations: self.managed_operations.clone(),
            actor_override: Some(actor),
            workflow_ancestor_ids: self.workflow_ancestor_ids.clone(),
            lifecycle_observer: self.lifecycle_observer.clone(),
            application_lifecycle_observer: self.application_lifecycle_observer.clone(),
            communication_lifecycle_observer: self.communication_lifecycle_observer.clone(),
            agent_log_privacy: self.agent_log_privacy.clone(),
            plugin_cleanup: self.plugin_cleanup.clone(),
            runtime_table_name_policy: self.runtime_table_name_policy.clone(),
            lifecycle_publication_catalog: std::sync::Arc::clone(
                &self.lifecycle_publication_catalog,
            ),
        }
    }

    pub(crate) fn actor_override(
        &self,
        user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
        role_code: Option<&str>,
    ) -> Result<Option<ActorContext>> {
        let Some(actor) = &self.actor_override else {
            return Ok(None);
        };
        if actor.user_id != user_id
            || actor.tenant_id != tenant_id
            || actor.current_workspace_id != workspace_id
            || role_code.is_some_and(|role_code| actor.effective_display_role != role_code)
        {
            return Err(ControlPlaneError::PermissionDenied("workspace_access_denied").into());
        }
        Ok(Some(actor.clone()))
    }

    pub(crate) fn request_actor_for_user(&self, user_id: Uuid) -> Result<Option<ActorContext>> {
        let Some(actor) = &self.actor_override else {
            return Ok(None);
        };
        if actor.user_id != user_id {
            return Err(ControlPlaneError::PermissionDenied("workspace_access_denied").into());
        }
        Ok(Some(actor.clone()))
    }

    /// A separate finite gate for composition-owned candidates and retirement in this process.
    pub fn new_managed_operation_lifetime(
        &self,
    ) -> std::sync::Arc<dyn control_plane_contracts::ports::ManagedOperationLifetime> {
        std::sync::Arc::new(crate::managed_operation_lifetime::ManagedOperationOwner::default())
    }

    pub fn managed_operation_lifetime(
        &self,
    ) -> std::sync::Arc<dyn control_plane_contracts::ports::ManagedOperationLifetime> {
        self.managed_operations.clone()
    }

    pub(crate) fn with_portable_template_pool(&self, pool: PgPool) -> Self {
        let mut scoped = self.clone();
        scoped.pool = pool;
        scoped.portable_template_transaction = true;
        scoped
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn upsert_login_entry(&self, authenticator: &LoginEntryRecord) -> Result<()> {
        BootstrapRepository::upsert_login_entry(self, authenticator).await
    }

    pub async fn update_login_entry(&self, authenticator: &LoginEntryRecord) -> Result<()> {
        sqlx::query(
            r#"
            update login_entries
            set title = $2,
                enabled = $3,
                public_ui_block = $4,
                options = $5,
                updated_at = now()
            where id = $1
            "#,
        )
        .bind(authenticator.id)
        .bind(&authenticator.title)
        .bind(authenticator.enabled)
        .bind(&authenticator.public_ui_block)
        .bind(&authenticator.options)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn create_login_entry(&self, login_entry: &LoginEntryRecord) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let connection_auth_type: String = sqlx::query_scalar(
            r#"
            insert into authentication_connections (id, auth_type, is_builtin, config)
            values ($1, $2, $3, '{}'::jsonb)
            on conflict (id) do update set id = authentication_connections.id
            returning auth_type
            "#,
        )
        .bind(login_entry.connection_id)
        .bind(&login_entry.auth_type)
        .bind(login_entry.connection_id == domain::PASSWORD_LOCAL_CONNECTION_ID)
        .fetch_one(&mut *tx)
        .await?;
        if connection_auth_type != login_entry.auth_type {
            return Err(ControlPlaneError::Conflict("authentication_connection_type").into());
        }
        sqlx::query(
            r#"
            insert into login_entries (
                id, connection_id, title, enabled, is_builtin, sort_order, public_ui_block, options
            )
            values ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
        )
        .bind(login_entry.id)
        .bind(login_entry.connection_id)
        .bind(&login_entry.title)
        .bind(login_entry.enabled)
        .bind(login_entry.is_builtin)
        .bind(login_entry.sort_order)
        .bind(&login_entry.public_ui_block)
        .bind(&login_entry.options)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(())
    }

    pub async fn delete_login_entry(&self, id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let login_entry = sqlx::query(
            r#"
            select is_builtin
            from login_entries
            where id = $1
            for update
            "#,
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(login_entry) = login_entry else {
            return Err(ControlPlaneError::NotFound("login_entry").into());
        };
        if login_entry.get::<bool, _>("is_builtin") {
            return Err(ControlPlaneError::InvalidInput("builtin_login_entry").into());
        }

        sqlx::query("delete from login_entries where id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        Ok(())
    }

    pub async fn update_login_entry_order(&self, ids: &[Uuid]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for (index, id) in ids.iter().enumerate() {
            sqlx::query(
                r#"
                update login_entries
                set sort_order = $2,
                    updated_at = now()
                where id = $1
                "#,
            )
            .bind(id)
            .bind((index as i32) * 10)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;

        Ok(())
    }

    pub async fn upsert_permission_catalog(
        &self,
        permissions: &[PermissionDefinition],
    ) -> Result<()> {
        BootstrapRepository::upsert_permission_catalog(self, permissions).await
    }

    pub async fn upsert_root_tenant(&self) -> Result<TenantRecord> {
        BootstrapRepository::upsert_root_tenant(self).await
    }

    pub async fn upsert_workspace(
        &self,
        tenant_id: Uuid,
        workspace_name: &str,
    ) -> Result<WorkspaceRecord> {
        BootstrapRepository::upsert_workspace(self, tenant_id, workspace_name).await
    }

    pub async fn upsert_builtin_roles(
        &self,
        workspace_id: Uuid,
        templates: &[domain::RoleTemplate],
    ) -> Result<()> {
        BootstrapRepository::upsert_builtin_roles(self, workspace_id, templates).await
    }

    pub async fn upsert_root_user(
        &self,
        workspace_id: Uuid,
        account: &str,
        email: &str,
        password_hash: &str,
        name: &str,
        nickname: &str,
    ) -> Result<UserRecord> {
        BootstrapRepository::upsert_root_user(
            self,
            workspace_id,
            account,
            email,
            password_hash,
            name,
            nickname,
        )
        .await
    }

    pub async fn find_login_entry(&self, id: Uuid) -> Result<Option<LoginEntryRecord>> {
        AuthRepository::find_login_entry(self, id).await
    }

    pub async fn list_login_entries(&self) -> Result<Vec<LoginEntryRecord>> {
        AuthRepository::list_login_entries(self).await
    }

    pub async fn find_user_for_password_login(
        &self,
        connection_id: Uuid,
        identifier: &str,
    ) -> Result<Option<UserRecord>> {
        AuthRepository::find_user_for_password_login(self, connection_id, identifier).await
    }

    pub async fn find_user_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>> {
        AuthRepository::find_user_by_id(self, user_id).await
    }

    pub async fn load_actor_context(
        &self,
        user_id: Uuid,
        tenant_id: Uuid,
        workspace_id: Uuid,
        display_role: Option<&str>,
    ) -> Result<ActorContext> {
        AuthRepository::load_actor_context(self, user_id, tenant_id, workspace_id, display_role)
            .await
    }

    pub async fn update_password_hash(
        &self,
        user_id: Uuid,
        password_hash: &str,
        actor_id: Uuid,
    ) -> Result<i64> {
        AuthRepository::update_password_hash(self, user_id, password_hash, actor_id).await
    }

    pub async fn update_profile(&self, input: &UpdateProfileInput) -> Result<UserRecord> {
        AuthRepository::update_profile(self, input).await
    }

    pub async fn update_user_meta(
        &self,
        input: &control_plane_contracts::ports::UpdateUserMetaInput,
    ) -> Result<UserRecord> {
        AuthRepository::update_user_meta(self, input).await
    }

    pub async fn bump_session_version(&self, user_id: Uuid, actor_id: Uuid) -> Result<i64> {
        AuthRepository::bump_session_version(self, user_id, actor_id).await
    }

    pub async fn list_permissions(&self) -> Result<Vec<PermissionDefinition>> {
        AuthRepository::list_permissions(self).await
    }

    pub async fn append_audit_log(&self, event: &AuditLogRecord) -> Result<()> {
        AuthRepository::append_audit_log(self, event).await
    }

    pub async fn get_workspace(&self, workspace_id: Uuid) -> Result<Option<WorkspaceRecord>> {
        WorkspaceRepository::get_workspace(self, workspace_id).await
    }

    pub async fn update_workspace(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
        name: &str,
        logo_url: Option<&str>,
        introduction: &str,
    ) -> Result<WorkspaceRecord> {
        WorkspaceRepository::update_workspace(
            self,
            actor_user_id,
            workspace_id,
            name,
            logo_url,
            introduction,
        )
        .await
    }

    pub async fn create_member_with_default_role(
        &self,
        input: &CreateMemberInput,
    ) -> Result<UserRecord> {
        MemberRepository::create_member_with_default_role(self, input).await
    }

    pub async fn create_application(
        &self,
        input: &CreateApplicationInput,
    ) -> Result<ApplicationRecord> {
        ApplicationRepository::create_application(self, input).await
    }

    pub async fn get_or_create_editor_state(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        actor_user_id: Uuid,
    ) -> Result<FlowEditorState> {
        FlowRepository::get_or_create_editor_state(
            self,
            workspace_id,
            application_id,
            actor_user_id,
        )
        .await
    }

    pub async fn save_flow_draft(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        actor_user_id: Uuid,
        document: serde_json::Value,
        change_kind: FlowChangeKind,
        summary: &str,
    ) -> Result<FlowEditorState> {
        FlowRepository::save_draft(
            self,
            workspace_id,
            application_id,
            actor_user_id,
            document,
            change_kind,
            summary,
        )
        .await
    }

    pub async fn restore_flow_version(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        actor_user_id: Uuid,
        version_id: Uuid,
    ) -> Result<FlowEditorState> {
        FlowRepository::restore_version(
            self,
            workspace_id,
            application_id,
            actor_user_id,
            version_id,
        )
        .await
    }
}

#[async_trait::async_trait]
impl LoginEntrySettingsRepository for PgControlPlaneStore {
    async fn create_login_entry(&self, authenticator: &LoginEntryRecord) -> Result<()> {
        PgControlPlaneStore::create_login_entry(self, authenticator).await
    }

    async fn update_login_entry(&self, authenticator: &LoginEntryRecord) -> Result<()> {
        PgControlPlaneStore::update_login_entry(self, authenticator).await
    }

    async fn delete_login_entry(&self, id: Uuid) -> Result<()> {
        PgControlPlaneStore::delete_login_entry(self, id).await
    }

    async fn update_login_entry_order(&self, ids: &[Uuid]) -> Result<()> {
        PgControlPlaneStore::update_login_entry_order(self, ids).await
    }
}

pub(crate) fn decode_role_scope_kind(value: &str) -> RoleScopeKind {
    match value {
        "app" | "system" => RoleScopeKind::System,
        _ => RoleScopeKind::Workspace,
    }
}

pub(crate) const ROOT_TENANT_ID: &str = "00000000-0000-0000-0000-000000000001";
pub(crate) const ROOT_TENANT_CODE: &str = "root-tenant";
pub(crate) const ROOT_TENANT_NAME: &str = "Root Tenant";

pub(crate) async fn primary_workspace_id(pool: &PgPool) -> Result<Uuid> {
    sqlx::query_scalar("select id from workspaces order by created_at asc limit 1")
        .fetch_optional(pool)
        .await?
        .ok_or(control_plane_contracts::ControlPlaneContractError::NotFound("workspace").into())
}

pub(crate) async fn tenant_id_for_workspace(pool: &PgPool, workspace_id: Uuid) -> Result<Uuid> {
    sqlx::query_scalar("select tenant_id from workspaces where id = $1")
        .bind(workspace_id)
        .fetch_optional(pool)
        .await?
        .ok_or(control_plane_contracts::ControlPlaneContractError::NotFound("tenant").into())
}

pub(crate) async fn workspace_id_for_user(pool: &PgPool, user_id: Uuid) -> Result<Uuid> {
    Ok(default_scope_for_user(pool, user_id).await?.workspace_id)
}

pub(crate) async fn default_scope_for_user(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<domain::ScopeContext> {
    if let Some((tenant_id, workspace_id)) = sqlx::query_as(
        r#"
        select w.tenant_id, wm.workspace_id
        from workspace_memberships wm
        join workspaces w on w.id = wm.workspace_id
        join tenants t on t.id = w.tenant_id
        where wm.user_id = $1 and wm.status = 'active' and t.status = 'active' and w.status = 'active'
        order by wm.created_at asc, wm.id asc
        limit 1
        "#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    {
        return Ok(domain::ScopeContext {
            tenant_id,
            workspace_id,
        });
    }
    if !is_root_user(pool, user_id).await? {
        return Err(ControlPlaneError::PermissionDenied("no_accessible_workspace").into());
    }
    let workspace_id = primary_workspace_id(pool).await?;
    Ok(domain::ScopeContext {
        tenant_id: tenant_id_for_workspace(pool, workspace_id).await?,
        workspace_id,
    })
}

pub(crate) async fn is_root_user<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    user_id: Uuid,
) -> Result<bool> {
    sqlx::query_scalar(
        r#"
        select exists(
          select 1
          from user_role_bindings urb
          join roles r on r.id = urb.role_id
          where urb.user_id = $1
            and r.scope_kind = 'system'
            and r.code = 'root'
        )
        "#,
    )
    .bind(user_id)
    .fetch_one(executor)
    .await
    .map_err(Into::into)
}

pub(crate) fn stored_role_from_row(row: sqlx::postgres::PgRow) -> StoredRoleRow {
    let scope_kind: String = row.get("scope_kind");

    StoredRoleRow {
        id: row.get("id"),
        code: row.get("code"),
        name: row.get("name"),
        introduction: row.get("introduction"),
        scope_kind: decode_role_scope_kind(&scope_kind),
        is_builtin: row.get("is_builtin"),
        is_editable: row.get("is_editable"),
        auto_grant_new_permissions: row.get("auto_grant_new_permissions"),
        is_default_member_role: row.get("is_default_member_role"),
    }
}

pub(crate) async fn find_role_by_code(
    pool: &PgPool,
    workspace_id: Uuid,
    role_code: &str,
) -> Result<Option<StoredRoleRow>> {
    let row = sqlx::query(
        r#"
        select
          id,
          code,
          name,
          introduction,
          scope_kind,
          is_builtin,
          is_editable,
          auto_grant_new_permissions,
          is_default_member_role
        from roles
        where (scope_kind = 'system' and code = $1)
           or (scope_kind = 'workspace' and workspace_id = $2 and code = $1)
        order by scope_kind asc
        limit 1
        "#,
    )
    .bind(role_code)
    .bind(workspace_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(stored_role_from_row))
}

pub(crate) async fn permission_codes_for_role(pool: &PgPool, role_id: Uuid) -> Result<Vec<String>> {
    sqlx::query_scalar(
        r#"
        select pd.code
        from role_permissions rp
        join permission_definitions pd on pd.id = rp.permission_id
        where rp.role_id = $1
        order by pd.code asc
        "#,
    )
    .bind(role_id)
    .fetch_all(pool)
    .await
    .map_err(Into::into)
}
