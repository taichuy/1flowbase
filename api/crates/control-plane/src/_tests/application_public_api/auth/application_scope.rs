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
            RoleApplicationScope::new(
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
            RoleApplicationScope::new(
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

#[tokio::test]
async fn workspace_sharing_only_expands_use_and_preserves_explicit_grants() {
    use control_plane::application::ApplicationService;
    let harness = ApplicationPublicApiTestHarness::new_with_console_policies(vec![]);
    let actor = actor_user_id();
    let app = harness.seed_application(other_user_id(), "shared");
    let repo = harness.repository();
    let service = ApplicationService::new(repo.clone());
    let keys = ApplicationApiKeyService::new(repo.clone());
    let grant = |ids, include_shared: bool| {
        harness.set_application_policies(vec![(
            application_console_policy(
                [
                    "get_application",
                    "create_application_api_key",
                    "patch_application",
                    "set_application_sharing",
                ]
                .into_iter()
                .map(|op| application_row_operation(op, ScopeAll))
                .collect(),
            ),
            RoleApplicationScope {
                rules: [(
                    domain::ApplicationKind::AgentFlow,
                    domain::RoleApplicationKindScope::Allowlist(ids),
                )]
                .into(),
                shared_kinds: include_shared
                    .then_some(domain::ApplicationKind::AgentFlow)
                    .into_iter()
                    .collect(),
            },
        )])
    };
    grant(Default::default(), false);
    assert!(service.get_application(actor, app.id).await.is_err());
    repo.set_shared_for_test(app.id, true);
    assert!(service.get_application(actor, app.id).await.is_err());
    grant(Default::default(), true);
    service.get_application(actor, app.id).await.unwrap();
    assert!(service
        .get_application_for_operation(
            actor,
            app.id,
            control_plane::application::ApplicationOperation::PatchApplication
        )
        .await
        .is_err());
    let created = keys
        .create_api_key(CreateApplicationApiKeyCommand {
            actor_user_id: actor,
            application_id: app.id,
            name: "shared key".into(),
            expires_at: None,
        })
        .await
        .unwrap();
    keys.authenticate_bearer_token(&created.token)
        .await
        .unwrap();
    grant(Default::default(), false);
    assert!(keys
        .authenticate_bearer_token(&created.token)
        .await
        .is_err());
    grant(Default::default(), true);
    keys.authenticate_bearer_token(&created.token)
        .await
        .unwrap();
    repo.set_shared_for_test(app.id, false);
    assert!(keys
        .authenticate_bearer_token(&created.token)
        .await
        .is_err());
    grant([app.id].into(), false);
    keys.authenticate_bearer_token(&created.token)
        .await
        .unwrap();
    assert!(service
        .set_application_sharing(actor, app.id, true)
        .await
        .is_err());
    harness.set_application_policies(vec![]);
    repo.set_shared_for_test(app.id, true);
    assert!(keys
        .authenticate_bearer_token(&created.token)
        .await
        .is_err());
}
