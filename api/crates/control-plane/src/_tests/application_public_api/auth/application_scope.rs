use super::*;
use control_plane::flow::{FlowService, SaveFlowDraftCommand};
use domain::{ConsoleOperationRowScope::ScopeAll, RoleApplicationScope};

#[tokio::test]
async fn key_and_orchestration_services_never_combine_two_roles_grants() {
    let harness = ApplicationPublicApiTestHarness::new_with_console_policies(vec![]);
    let actor = actor_user_id();
    let a = harness.seed_application(other_user_id(), "editor app");
    let b = harness.seed_application(other_user_id(), "key app");
    harness.set_application_policies(vec![
        (
            application_console_policy(vec![application_row_operation("save_draft", ScopeAll)]),
            RoleApplicationScope(
                [(
                    domain::ApplicationKind::AgentFlow,
                    domain::RoleApplicationKindScope::Allowlist([a.id].into()),
                )]
                .into(),
            ),
        ),
        (
            application_console_policy(vec![application_row_operation(
                "create_application_api_key",
                ScopeAll,
            )]),
            RoleApplicationScope(
                [(
                    domain::ApplicationKind::AgentFlow,
                    domain::RoleApplicationKindScope::Allowlist([b.id].into()),
                )]
                .into(),
            ),
        ),
    ]);
    let repo = harness.repository();
    let flow = FlowService::new(repo.clone());
    let keys = ApplicationApiKeyService::new(repo.clone());
    let document = FlowRepository::get_or_create_editor_state(&repo, a.workspace_id, a.id, actor)
        .await
        .unwrap()
        .draft
        .document;
    let save = |app| SaveFlowDraftCommand {
        actor_user_id: actor,
        application_id: app,
        document: document.clone(),
        change_kind: domain::FlowChangeKind::Logical,
        summary: "edit".into(),
    };
    let key = |app| CreateApplicationApiKeyCommand {
        actor_user_id: actor,
        application_id: app,
        name: "key".to_owned(),
        expires_at: None,
    };
    flow.save_draft(save(a.id)).await.unwrap();
    keys.create_api_key(key(b.id)).await.unwrap();
    for error in [
        flow.save_draft(save(b.id)).await.unwrap_err(),
        keys.create_api_key(key(a.id)).await.unwrap_err(),
        flow.get_or_create_editor_state(actor, a.id)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(
            error.downcast_ref::<ControlPlaneError>(),
            Some(&ControlPlaneError::PermissionDenied("permission_denied"))
        );
    }
}
