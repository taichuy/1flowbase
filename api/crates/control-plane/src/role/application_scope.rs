use anyhow::Result;
use uuid::Uuid;

use super::RoleService;
use crate::{
    audit::audit_log,
    errors::ControlPlaneError,
    ports::{
        ReplaceRoleApplicationKindScopeRule, ReplaceRoleApplicationScopeInput,
        RoleApplicationScopeView, RoleConsolePolicyReader, RoleRepository,
    },
};

pub const ROLE_APPLICATION_SCOPE_APPLICATIONS_LIST: &str =
    "roles.application_scope.applications.list";
pub const ROLE_APPLICATION_SCOPE_VIEW: &str = "roles.application_scope.view";
pub const ROLE_APPLICATION_SCOPE_REPLACE: &str = "roles.application_scope.replace";

pub struct ReplaceRoleApplicationScopeCommand {
    pub actor_user_id: Uuid,
    pub role_code: String,
    pub locale: String,
    pub rules: Vec<ReplaceRoleApplicationKindScopeRule>,
}

impl<R: RoleRepository + RoleConsolePolicyReader> RoleService<R> {
    pub async fn list_role_application_scope_applications(
        &self,
        actor_user_id: Uuid,
        role_code: &str,
        query: &crate::ports::RoleApplicationScopePageQuery,
    ) -> Result<crate::ports::RoleApplicationScopeApplicationsPage> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        self.ensure_console_operation(&actor, ROLE_APPLICATION_SCOPE_VIEW)
            .await?;
        self.repository
            .list_role_application_scope_applications(actor.current_workspace_id, role_code, query)
            .await
    }

    pub async fn get_role_application_scope(
        &self,
        actor_user_id: Uuid,
        role_code: &str,
        locale: &str,
    ) -> Result<RoleApplicationScopeView> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        self.ensure_console_operation(&actor, ROLE_APPLICATION_SCOPE_VIEW)
            .await?;
        self.repository
            .get_role_application_scope(actor.current_workspace_id, role_code, locale)
            .await
    }

    pub async fn replace_role_application_scope(
        &self,
        command: ReplaceRoleApplicationScopeCommand,
    ) -> Result<RoleApplicationScopeView> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        self.ensure_console_operation(&actor, ROLE_APPLICATION_SCOPE_REPLACE)
            .await?;
        if command.role_code == "root" {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }
        // This target check is independent of the caller's role-list or scope-view grant.
        let target = self
            .repository
            .list_roles(actor.current_workspace_id)
            .await?
            .into_iter()
            .find(|role| role.code == command.role_code)
            .ok_or(ControlPlaneError::NotFound("role"))?;
        if !target.is_editable {
            return Err(ControlPlaneError::PermissionDenied("root_role_immutable").into());
        }
        // The repository rechecks editability under the write lock and returns the saved
        // snapshot. Do not perform a second, separately authorized scope read after writing.
        let view = self
            .repository
            .replace_role_application_scope(&ReplaceRoleApplicationScopeInput {
                actor_user_id: command.actor_user_id,
                workspace_id: actor.current_workspace_id,
                role_code: command.role_code,
                locale: command.locale,
                rules: command.rules,
            })
            .await?;
        self.invalidate_console_routes(actor.current_workspace_id)
            .await;
        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(command.actor_user_id),
                "role",
                None,
                "role.application_scope_replaced",
                serde_json::json!({
                    "code": view.role_code,
                    "rules": view.rules,
                }),
            ))
            .await?;
        Ok(view)
    }
}
