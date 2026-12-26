use anyhow::Result;
use control_plane::{
    application::ApplicationOperation,
    ports::{
        ApplicationRepository, CreateApplicationInput, CreateMemberInput, CreateWorkspaceRoleInput,
        MemberRepository, ReplaceRoleApplicationScopeInput, ReplaceRoleConsolePolicyInput,
        RoleRepository,
    },
};
use domain::{
    ActorContext, ApplicationType, ConsoleOperationId, ConsoleOperationPolicy,
    ConsoleOperationRowScope, ConsolePolicyGroup, RoleApplicationScopeMode, RoleConsoleGroupPolicy,
};
use storage_durable_postgres::PgControlPlaneStore;
use uuid::Uuid;

#[path = "../../support/mod.rs"]
mod support;

pub(super) struct Fixture {
    pub store: PgControlPlaneStore,
    pub workspace: Uuid,
    pub root: Uuid,
    pub user: Uuid,
    tenant: Uuid,
}

impl Fixture {
    pub async fn new() -> Result<Self> {
        let (store, workspace, root) = support::seed_store().await;
        let user = store
            .create_member_with_default_role(&CreateMemberInput {
                actor_user_id: root.id,
                workspace_id: workspace.id,
                account: "scope_member".into(),
                email: "scope_member@example.com".into(),
                phone: None,
                password_hash: "unused-in-service-tests".into(),
                name: "Scope member".into(),
                nickname: "Scope member".into(),
                introduction: String::new(),
                email_login_enabled: true,
                phone_login_enabled: false,
            })
            .await?;
        Ok(Self {
            store,
            workspace: workspace.id,
            tenant: workspace.tenant_id,
            root: root.id,
            user: user.id,
        })
    }

    pub async fn application(&self, owner: Uuid, name: &str) -> Result<Uuid> {
        Ok(self
            .store
            .create_application(&CreateApplicationInput {
                actor_user_id: owner,
                workspace_id: self.workspace,
                application_type: ApplicationType::AgentFlow,
                workflow_trigger_type: None,
                workflow_trigger_config: None,
                name: name.into(),
                description: String::new(),
                icon: None,
                icon_type: None,
                icon_background: None,
            })
            .await?
            .id)
    }

    pub async fn role(
        &self,
        code: &str,
        operations: &[ApplicationOperation],
        row: ConsoleOperationRowScope,
        allowlist: &[Uuid],
    ) -> Result<()> {
        self.store
            .create_team_role(&CreateWorkspaceRoleInput {
                actor_user_id: self.root,
                workspace_id: self.workspace,
                code: code.into(),
                name: code.into(),
                introduction: String::new(),
                auto_grant_new_permissions: false,
                is_default_member_role: false,
            })
            .await?;
        self.grant_rows(code, operations, row).await?;
        self.allow_only(code, allowlist).await
    }

    pub async fn allow_only(&self, code: &str, allowlist: &[Uuid]) -> Result<()> {
        self.store
            .replace_role_application_scope(&ReplaceRoleApplicationScopeInput {
                actor_user_id: self.root,
                workspace_id: self.workspace,
                role_code: code.into(),
                locale: "en_US".into(),
                rules: vec![control_plane::ports::ReplaceRoleApplicationKindScopeRule {
                    kind: domain::ApplicationKind::AgentFlow,
                    mode: RoleApplicationScopeMode::Allowlist,
                    include_shared: false,
                    application_ids: allowlist.to_vec(),
                }],
            })
            .await?;
        Ok(())
    }

    pub async fn grant_rows(
        &self,
        code: &str,
        operations: &[ApplicationOperation],
        row: ConsoleOperationRowScope,
    ) -> Result<()> {
        let operations = operations
            .iter()
            .map(|op| {
                let id = ConsoleOperationId::try_from(op.operation_id()).unwrap();
                if op.is_row() {
                    ConsoleOperationPolicy::row(id, row)
                } else {
                    ConsoleOperationPolicy::simple(id, row != ConsoleOperationRowScope::Disabled)
                }
            })
            .collect();
        self.store
            .replace_role_console_policy(&ReplaceRoleConsolePolicyInput {
                actor_user_id: self.root,
                workspace_id: self.workspace,
                role_code: code.into(),
                groups: vec![RoleConsoleGroupPolicy::custom(
                    ConsolePolicyGroup::settings_feature("system.applications")?,
                    operations,
                )],
            })
            .await?;
        Ok(())
    }

    pub async fn bind(&self, roles: &[&str]) -> Result<()> {
        self.store
            .replace_member_roles(
                self.root,
                self.workspace,
                self.user,
                &roles.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
            .await
    }

    // The store resolves only the selected role of a real principal. To exercise the
    // mixed SQL plan without inventing a multi-role session, compose those durable pairs.
    pub async fn combined_row_plan(
        &self,
        roles: &[&str],
        op: ApplicationOperation,
    ) -> Result<domain::ApplicationVisibilityPlan> {
        let mut pairs = Vec::new();
        for role in roles {
            let actor = self.actor(role).await?;
            let effective = self
                .store
                .load_role_application_access_policies_for_user(&actor)
                .await?;
            assert_eq!(effective.len(), 1, "active role {role}");
            pairs.extend(effective);
        }
        Ok(domain::evaluate_application_row_access_plan(
            &pairs,
            &ConsolePolicyGroup::settings_feature("system.applications")?,
            &ConsoleOperationId::try_from(op.operation_id())?,
        ))
    }

    pub async fn actor(&self, role: &str) -> Result<ActorContext> {
        let actor = self
            .store
            .load_actor_context(self.user, self.tenant, self.workspace, Some(role))
            .await?;
        assert!(!actor.is_root);
        assert_eq!(actor.effective_display_role, role);
        Ok(actor)
    }
}
