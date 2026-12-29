use super::*;
use control_plane_contracts::ports::{
    ReplaceRoleApplicationScopeInput, RoleApplicationScopeApplicationsPage,
    RoleApplicationScopePageQuery, RoleApplicationScopeView,
};

#[async_trait]
impl RoleRepository for PgControlPlaneStore {
    async fn bootstrap_workspace_id(&self) -> Result<Uuid> {
        crate::workspace_repository::bootstrap_workspace_id(self.pool()).await
    }

    async fn load_actor_context_for_user(&self, actor_user_id: Uuid) -> Result<ActorContext> {
        if let Some(actor) = self.request_actor_for_user(actor_user_id)? {
            return Ok(actor);
        }
        let workspace_id = workspace_id_for_user(self.pool(), actor_user_id).await?;
        let tenant_id = tenant_id_for_workspace(self.pool(), workspace_id).await?;
        AuthRepository::load_actor_context(self, actor_user_id, tenant_id, workspace_id, None).await
    }

    async fn list_roles(&self, workspace_id: Uuid) -> Result<Vec<domain::RoleTemplate>> {
        let rows = sqlx::query(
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
              is_default_member_role,
              array(
                select pd.code
                from role_permissions rp
                join permission_definitions pd on pd.id = rp.permission_id
                where rp.role_id = roles.id
                order by pd.code asc
              ) as permission_codes
            from roles
            where scope_kind = 'workspace' and workspace_id = $1
            order by scope_kind asc, code asc
            "#,
        )
        .bind(workspace_id)
        .fetch_all(self.pool())
        .await?;

        let mut roles = Vec::with_capacity(rows.len());
        for row in rows {
            let permissions = row.try_get("permission_codes")?;
            let role = stored_role_from_row(row);
            roles.push(PgRoleMapper::to_role_template(role, permissions));
        }

        Ok(roles)
    }

    async fn get_workspace_console_settings_order(
        &self,
        workspace_id: Uuid,
    ) -> Result<WorkspaceConsoleSettingsOrder> {
        let revision = sqlx::query_scalar::<_, i64>(
            "select revision from workspace_console_settings_orders where workspace_id = $1",
        )
        .bind(workspace_id)
        .fetch_optional(self.pool())
        .await?
        .unwrap_or(0);
        let group_ids = sqlx::query_scalar::<_, String>(
            "select group_id from workspace_console_settings_order_items where workspace_id = $1 order by position asc, group_id asc",
        )
        .bind(workspace_id)
        .fetch_all(self.pool())
        .await?;
        Ok(WorkspaceConsoleSettingsOrder {
            revision,
            group_ids,
        })
    }

    async fn replace_workspace_console_settings_order(
        &self,
        input: &ReplaceWorkspaceConsoleSettingsOrderInput,
    ) -> Result<WorkspaceConsoleSettingsOrder> {
        let normalized = input
            .group_ids
            .iter()
            .map(|group_id| group_id.trim())
            .filter(|group_id| !group_id.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if normalized.iter().collect::<BTreeSet<_>>().len() != normalized.len() {
            return Err(ControlPlaneError::InvalidInput("console_settings_order_duplicate").into());
        }

        let mut tx = self.pool().begin().await?;
        sqlx::query(
            r#"
            insert into workspace_console_settings_orders (workspace_id, revision, updated_by)
            values ($1, 0, $2)
            on conflict (workspace_id) do nothing
            "#,
        )
        .bind(input.workspace_id)
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;
        let current_revision: i64 = sqlx::query_scalar(
            "select revision from workspace_console_settings_orders where workspace_id = $1 for update",
        )
        .bind(input.workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        if current_revision != input.expected_revision {
            return Err(ControlPlaneError::Conflict("console_settings_order_revision").into());
        }

        sqlx::query("delete from workspace_console_settings_order_items where workspace_id = $1")
            .bind(input.workspace_id)
            .execute(&mut *tx)
            .await?;
        for (position, group_id) in normalized.iter().enumerate() {
            sqlx::query(
                "insert into workspace_console_settings_order_items (workspace_id, group_id, position) values ($1, $2, $3)",
            )
            .bind(input.workspace_id)
            .bind(group_id)
            .bind(position as i32)
            .execute(&mut *tx)
            .await?;
        }
        let revision = current_revision + 1;
        sqlx::query(
            "update workspace_console_settings_orders set revision = $2, updated_by = $3, updated_at = now() where workspace_id = $1",
        )
        .bind(input.workspace_id)
        .bind(revision)
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        Ok(WorkspaceConsoleSettingsOrder {
            revision,
            group_ids: normalized,
        })
    }

    async fn create_team_role(&self, input: &CreateWorkspaceRoleInput) -> Result<()> {
        if find_role_by_code(self.pool(), input.workspace_id, &input.code)
            .await?
            .is_some()
        {
            return Err(ControlPlaneError::Conflict("role_code").into());
        }

        let mut tx = self.pool().begin().await?;
        if input.is_default_member_role {
            sqlx::query(
                "update roles set is_default_member_role = false where scope_kind = 'workspace' and workspace_id = $1",
            )
            .bind(input.workspace_id)
            .execute(&mut *tx)
            .await?;
        }

        let role_id = Uuid::now_v7();
        sqlx::query(
            r#"
            insert into roles (
                id, scope_id, scope_kind, workspace_id, code, name, introduction, is_builtin, is_editable,
                auto_grant_new_permissions, is_default_member_role, created_by, updated_by
            )
            values ($1, $2, 'workspace', $2, $3, $4, $5, false, true, $6, $7, $8, $8)
            "#,
        )
        .bind(role_id)
        .bind(input.workspace_id)
        .bind(&input.code)
        .bind(&input.name)
        .bind(&input.introduction)
        .bind(input.auto_grant_new_permissions)
        .bind(input.is_default_member_role)
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;
        insert_default_role_data_policy(&mut tx, role_id).await?;

        tx.commit().await?;
        Ok(())
    }

    async fn update_team_role(&self, input: &UpdateWorkspaceRoleInput) -> Result<()> {
        let role = find_role_by_code(self.pool(), input.workspace_id, &input.role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;
        if role.code == "root"
            || !role.is_editable
            || matches!(role.scope_kind, RoleScopeKind::System)
        {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }
        if matches!(input.is_default_member_role, Some(false)) && role.is_default_member_role {
            return Err(ControlPlaneError::InvalidInput("default_member_role_required").into());
        }

        let mut tx = self.pool().begin().await?;
        if matches!(input.is_default_member_role, Some(true)) {
            sqlx::query(
                "update roles set is_default_member_role = false where scope_kind = 'workspace' and workspace_id = $1 and id <> $2",
            )
            .bind(input.workspace_id)
            .bind(role.id)
            .execute(&mut *tx)
            .await?;
        }

        let result = sqlx::query(
            r#"
            update roles
            set name = $2,
                introduction = $3,
                auto_grant_new_permissions = coalesce($4, auto_grant_new_permissions),
                is_default_member_role = coalesce($5, is_default_member_role),
                updated_by = $6,
                updated_at = now()
            where id = $1
            "#,
        )
        .bind(role.id)
        .bind(&input.name)
        .bind(&input.introduction)
        .bind(input.auto_grant_new_permissions)
        .bind(input.is_default_member_role)
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;

        if result.rows_affected() == 0 {
            return Err(ControlPlaneError::NotFound("role").into());
        }

        tx.commit().await?;
        Ok(())
    }

    async fn delete_team_role(
        &self,
        _actor_user_id: Uuid,
        workspace_id: Uuid,
        role_code: &str,
    ) -> Result<()> {
        let role = find_role_by_code(self.pool(), workspace_id, role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;
        if role.code == "root" || matches!(role.scope_kind, RoleScopeKind::System) {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }
        if role.is_default_member_role {
            return Err(ControlPlaneError::InvalidInput("default_member_role_required").into());
        }

        let in_use: bool = sqlx::query_scalar(
            "select exists (select 1 from user_role_bindings where role_id = $1)
                 or exists (select 1 from department_role_bindings where role_id = $1)",
        )
        .bind(role.id)
        .fetch_one(self.pool())
        .await?;
        if in_use {
            return Err(ControlPlaneError::Conflict("role_in_use").into());
        }

        sqlx::query("delete from roles where id = $1")
            .bind(role.id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    async fn replace_role_permissions(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
        role_code: &str,
        permission_codes: &[String],
    ) -> Result<()> {
        let role = find_role_by_code(self.pool(), workspace_id, role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;
        if role.code == "root" || !role.is_editable {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }

        let normalized_codes = permission_codes
            .iter()
            .map(|code| code.trim())
            .filter(|code| !code.is_empty())
            .map(str::to_string)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut permission_ids = Vec::with_capacity(normalized_codes.len());
        for permission_code in &normalized_codes {
            let permission_id: Uuid =
                sqlx::query_scalar("select id from permission_definitions where code = $1")
                    .bind(permission_code)
                    .fetch_optional(self.pool())
                    .await?
                    .ok_or(ControlPlaneError::InvalidInput("permission_code"))?;
            permission_ids.push(permission_id);
        }

        let mut tx = self.pool().begin().await?;
        sqlx::query("delete from role_permissions where role_id = $1")
            .bind(role.id)
            .execute(&mut *tx)
            .await?;

        for permission_id in permission_ids {
            sqlx::query(
                r#"
                insert into role_permissions (id, role_id, permission_id, scope_id, created_by, updated_by)
                select $1, roles.id, $3, roles.scope_id, $4, $4
                from roles
                where roles.id = $2
                on conflict (role_id, permission_id) do nothing
                "#,
            )
            .bind(Uuid::now_v7())
            .bind(role.id)
            .bind(permission_id)
            .bind(actor_user_id)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(())
    }

    async fn list_role_permissions(
        &self,
        workspace_id: Uuid,
        role_code: &str,
    ) -> Result<Vec<String>> {
        let role = find_role_by_code(self.pool(), workspace_id, role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;

        permission_codes_for_role(self.pool(), role.id).await
    }

    async fn get_role_console_policy(
        &self,
        workspace_id: Uuid,
        role_code: &str,
    ) -> Result<domain::RoleConsolePolicy> {
        let role = find_role_by_code(self.pool(), workspace_id, role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;
        role_console_policy_by_id(self.pool(), role.id).await
    }

    async fn replace_role_console_policy(
        &self,
        input: &ReplaceRoleConsolePolicyInput,
    ) -> Result<domain::RoleConsolePolicy> {
        let role = find_role_by_code(self.pool(), input.workspace_id, &input.role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;
        if role.code == "root" || !role.is_editable {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }

        let mut tx = self.pool().begin().await?;
        replace_role_console_policy_rows(&mut tx, role.id, input.actor_user_id, &input.groups)
            .await?;
        tx.commit().await?;

        self.get_role_console_policy(input.workspace_id, &input.role_code)
            .await
    }

    async fn list_role_application_scope_applications(
        &self,
        workspace_id: Uuid,
        role_code: &str,
        query: &RoleApplicationScopePageQuery,
    ) -> anyhow::Result<RoleApplicationScopeApplicationsPage> {
        application_scope::list_applications(self.pool(), workspace_id, role_code, query).await
    }
    async fn get_role_application_scope(
        &self,
        workspace_id: Uuid,
        role_code: &str,
        locale: &str,
    ) -> Result<RoleApplicationScopeView> {
        application_scope::read_view(self.pool(), workspace_id, role_code, locale).await
    }

    async fn replace_role_application_scope(
        &self,
        input: &ReplaceRoleApplicationScopeInput,
    ) -> Result<RoleApplicationScopeView> {
        application_scope::replace(self.pool(), input).await
    }

    async fn get_role_data_policy(
        &self,
        workspace_id: Uuid,
        role_code: &str,
    ) -> Result<control_plane_contracts::ports::RoleDataPolicyView> {
        let role = find_role_by_code(self.pool(), workspace_id, role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;

        let row = sqlx::query(
            r#"
            select
              id, role_id, can_view, can_create, can_update, can_delete,
              default_view_scope, default_update_scope, default_delete_scope,
              created_at, updated_at
            from role_data_policies
            where role_id = $1
            "#,
        )
        .bind(role.id)
        .fetch_optional(self.pool())
        .await?
        .ok_or(ControlPlaneError::NotFound("role_data_policy"))?;

        let default_policy = domain::RoleDataPolicyRecord {
            id: row.get("id"),
            role_id: row.get("role_id"),
            role_code: role.code.clone(),
            can_view: row.get("can_view"),
            can_create: row.get("can_create"),
            can_update: row.get("can_update"),
            can_delete: row.get("can_delete"),
            default_view_scope: data_policy_scope_from_db(row.get("default_view_scope")),
            default_update_scope: data_policy_scope_from_db(row.get("default_update_scope")),
            default_delete_scope: data_policy_scope_from_db(row.get("default_delete_scope")),
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        };

        let rows = sqlx::query(
            r#"
            select
              id, role_id, data_model_id, can_create_override, view_scope_override, update_scope_override,
              delete_scope_override, created_at, updated_at
            from role_data_model_policies
            where role_id = $1
            order by data_model_id asc
            "#,
        )
        .bind(role.id)
        .fetch_all(self.pool())
        .await?;
        let model_policies = rows
            .into_iter()
            .map(|row| domain::RoleDataModelPolicyRecord {
                id: row.get("id"),
                role_id: row.get("role_id"),
                data_model_id: row.get("data_model_id"),
                can_create_override: row.get("can_create_override"),
                view_scope_override: optional_data_policy_scope_from_db(
                    row.get("view_scope_override"),
                ),
                update_scope_override: optional_data_policy_scope_from_db(
                    row.get("update_scope_override"),
                ),
                delete_scope_override: optional_data_policy_scope_from_db(
                    row.get("delete_scope_override"),
                ),
                created_at: row.get("created_at"),
                updated_at: row.get("updated_at"),
            })
            .collect();

        Ok(control_plane_contracts::ports::RoleDataPolicyView {
            role_code: role.code,
            default_policy,
            model_policies,
        })
    }

    async fn replace_role_data_policy(
        &self,
        input: &ReplaceRoleDataPolicyInput,
    ) -> Result<control_plane_contracts::ports::RoleDataPolicyView> {
        let role = find_role_by_code(self.pool(), input.workspace_id, &input.role_code)
            .await?
            .ok_or(ControlPlaneError::NotFound("role"))?;
        if role.code == "root" || !role.is_editable {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }

        let mut tx = self.pool().begin().await?;
        sqlx::query(
            r#"
            insert into role_data_policies (
                id, role_id, can_view, can_create, can_update, can_delete,
                default_view_scope, default_update_scope, default_delete_scope, created_by, updated_by
            )
            values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)
            on conflict (role_id) do update set
                can_view = excluded.can_view,
                can_create = excluded.can_create,
                can_update = excluded.can_update,
                can_delete = excluded.can_delete,
                default_view_scope = excluded.default_view_scope,
                default_update_scope = excluded.default_update_scope,
                default_delete_scope = excluded.default_delete_scope,
                updated_by = excluded.updated_by,
                updated_at = now()
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(role.id)
        .bind(input.default_policy.can_view)
        .bind(input.default_policy.can_create)
        .bind(input.default_policy.can_update)
        .bind(input.default_policy.can_delete)
        .bind(input.default_policy.default_view_scope.as_str())
        .bind(input.default_policy.default_update_scope.as_str())
        .bind(input.default_policy.default_delete_scope.as_str())
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query("delete from role_data_model_policies where role_id = $1")
            .bind(role.id)
            .execute(&mut *tx)
            .await?;
        for model_policy in &input.model_policies {
            sqlx::query(
                r#"
                insert into role_data_model_policies (
                    id, role_id, data_model_id, can_create_override, view_scope_override,
                    update_scope_override, delete_scope_override, created_by, updated_by
                )
                values ($1, $2, $3, $4, $5, $6, $7, $8, $8)
                "#,
            )
            .bind(Uuid::now_v7())
            .bind(role.id)
            .bind(model_policy.data_model_id)
            .bind(model_policy.can_create_override)
            .bind(model_policy.view_scope_override.map(|scope| scope.as_str()))
            .bind(
                model_policy
                    .update_scope_override
                    .map(|scope| scope.as_str()),
            )
            .bind(
                model_policy
                    .delete_scope_override
                    .map(|scope| scope.as_str()),
            )
            .bind(input.actor_user_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;

        self.get_role_data_policy(input.workspace_id, &input.role_code)
            .await
    }

    async fn append_audit_log(&self, event: &AuditLogRecord) -> Result<()> {
        AuthRepository::append_audit_log(self, event).await
    }
}
