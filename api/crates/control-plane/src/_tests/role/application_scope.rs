use super::{memory_actor_context, roles_policy, MemoryRoleRepository, RoleService, Uuid};
use crate::{errors::ControlPlaneError, role::ReplaceRoleApplicationScopeCommand};
use domain::{RoleApplicationScopeMode, RoleScopeKind, RoleTemplate};

fn target(code: &str, editable: bool) -> RoleTemplate {
    RoleTemplate {
        code: code.into(),
        name: code.into(),
        introduction: String::new(),
        scope_kind: RoleScopeKind::Workspace,
        is_builtin: !editable,
        is_editable: editable,
        auto_grant_new_permissions: false,
        is_default_member_role: false,
        permissions: vec![],
    }
}

fn replace(actor_user_id: Uuid, role_code: &str) -> ReplaceRoleApplicationScopeCommand {
    ReplaceRoleApplicationScopeCommand {
        actor_user_id,
        role_code: role_code.into(),
        locale: "en_US".into(),
        rules: vec![crate::ports::ReplaceRoleApplicationKindScopeRule {
            kind: domain::ApplicationKind::AgentFlow,
            mode: RoleApplicationScopeMode::Allowlist,
            include_shared: false,
            application_ids: vec![],
        }],
    }
}

fn assert_denied(error: anyhow::Error, expected: &str) {
    assert!(
        matches!(error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::PermissionDenied(reason)) if *reason == expected),
        "{error:#}"
    );
}

#[tokio::test]
async fn role_application_scope_read_and_replace_require_distinct_operations() {
    let repository = MemoryRoleRepository::default();
    let actor = memory_actor_context(
        false,
        &[access_control::SYSTEM_ROLES_SETTINGS_FEATURE_PERMISSION],
    );
    repository.set_actor_context(actor.clone()).await;
    repository.seed_role(target("reader", true)).await;
    let service = RoleService::new(repository.clone());

    let query = crate::ports::RoleApplicationScopePageQuery {
        kind: domain::ApplicationKind::AgentFlow,
        q: None,
        include_shared: None,
        selected_only: None,
        page: Some(0),
        page_size: Some(51),
    };
    let page = async || {
        service
            .list_role_application_scope_applications(actor.user_id, "reader", &query)
            .await
    };
    // Neither legacy feature access nor the existing console policy operations grant scope access.
    repository
        .set_actor_console_policies(vec![roles_policy(&[
            "roles.console_policy.view",
            "roles.console_policy.replace",
        ])])
        .await;
    assert_denied(
        service
            .get_role_application_scope(actor.user_id, "reader", "en_US")
            .await
            .unwrap_err(),
        "permission_denied",
    );
    assert_denied(
        service
            .replace_role_application_scope(replace(actor.user_id, "reader"))
            .await
            .unwrap_err(),
        "permission_denied",
    );

    assert_denied(page().await.unwrap_err(), "permission_denied");
    repository
        .set_actor_console_policies(vec![roles_policy(&["roles.application_scope.view"])])
        .await;
    service
        .get_role_application_scope(actor.user_id, "reader", "en_US")
        .await
        .unwrap();
    assert_denied(
        service
            .replace_role_application_scope(replace(actor.user_id, "reader"))
            .await
            .unwrap_err(),
        "permission_denied",
    );
    let result = page().await.unwrap();
    assert_eq!((result.page, result.page_size), (1, 50));
    assert!(repository.audit_events().is_empty());

    repository
        .set_actor_console_policies(vec![roles_policy(&["roles.application_scope.replace"])])
        .await;
    service
        .replace_role_application_scope(replace(actor.user_id, "reader"))
        .await
        .unwrap();
    assert_denied(
        service
            .get_role_application_scope(actor.user_id, "reader", "en_US")
            .await
            .unwrap_err(),
        "permission_denied",
    );
    assert_eq!(
        repository.audit_events(),
        ["role.application_scope_replaced"]
    );
}

#[tokio::test]
async fn role_application_scope_rejects_immutable_targets_even_for_root_actor() {
    // Root is protected by code independently of stored flags; every other non-editable
    // role is protected by its flag. The in-memory writer does not impose either guard.
    let repository = MemoryRoleRepository::default();
    repository.seed_role(target("root", true)).await;
    repository.seed_role(target("locked", false)).await;
    let service = RoleService::new(repository.clone());
    for role_code in ["root", "locked"] {
        assert_denied(
            service
                .replace_role_application_scope(replace(repository.root_user_id(), role_code))
                .await
                .unwrap_err(),
            "root_role_immutable",
        );
    }
    assert!(repository.audit_events().is_empty());
}
