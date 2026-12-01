use super::*;
use control_plane::{
    application_public_api::{
        mapping::WorkflowExtensionHttpMethod,
        publications::{
            ApplicationPublicationService, PublishApplicationCommand, UnpublishApplicationCommand,
        },
        workflow_extension::{WorkflowExtensionRunError, WorkflowExtensionRunService},
    },
    ports::{
        ApplicationApiMappingRepository, CreateApplicationInput, CreateWorkflowTriggerConfig,
        ReplaceRoleApplicationKindScopeRule as Rule, ReplaceRoleApplicationScopeInput,
    },
};
use domain::{ApplicationKind as K, RoleApplicationScopeMode as Mode};

async fn create(f: &Fixture, kind: K, owner: Uuid, name: &str) -> Result<Uuid> {
    Ok(f.store
        .create_application(&CreateApplicationInput {
            actor_user_id: owner,
            workspace_id: f.workspace,
            application_type: kind.application_type(),
            workflow_trigger_type: kind.workflow_trigger_type(),
            workflow_trigger_config: (kind == K::WorkflowExtension).then(|| {
                CreateWorkflowTriggerConfig::Extension {
                    subpath: name.into(),
                    http_method: "GET".into(),
                    response_mode: "async".into(),
                }
            }),
            name: name.into(),
            description: String::new(),
            icon: None,
            icon_type: None,
            icon_background: None,
        })
        .await?
        .id)
}
fn rule(kind: K, mode: Mode, ids: &[Uuid]) -> Rule {
    Rule {
        kind,
        mode,
        application_ids: ids.to_vec(),
    }
}
fn replace(f: &Fixture, role: &str, rules: Vec<Rule>) -> ReplaceRoleApplicationScopeInput {
    ReplaceRoleApplicationScopeInput {
        actor_user_id: f.root,
        workspace_id: f.workspace,
        role_code: role.into(),
        locale: "en_US".into(),
        rules,
    }
}

#[tokio::test]
async fn lists_and_point_reads_agree_for_mixed_kinds_and_own_union_allowlist() -> Result<()> {
    let f = Fixture::new().await?;
    let all = create(&f, K::AgentFlow, f.root, "all").await?;
    let own = create(&f, K::WorkflowExtension, f.user, "owned").await?;
    let selected = create(&f, K::WorkflowExtension, f.root, "selected").await?;
    let outside = create(&f, K::WorkflowExtension, f.root, "unselected").await?;
    let no_logs = create(&f, K::AgentLogs, f.user, "logs").await?;
    f.role("per_kind", &[Op::ListApplications], Row::ScopeAll, &[])
        .await?;
    f.bind(&["per_kind"]).await?;
    let saved = f
        .store
        .replace_role_application_scope(&replace(
            &f,
            "per_kind",
            vec![
                rule(K::WorkflowExtension, Mode::OwnPlusAllowlist, &[selected]),
                rule(K::AgentLogs, Mode::Allowlist, &[]),
            ],
        ))
        .await?;
    for mode in [Mode::Unrestricted, Mode::OwnPlusAllowlist, Mode::Allowlist] {
        let err = f
            .store
            .replace_role_application_scope(&replace(
                &f,
                "per_kind",
                vec![rule(K::AgentFlow, mode, &[outside])],
            ))
            .await
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<ControlPlaneError>(),
            Some(&ControlPlaneError::InvalidInput("application_ids"))
        );
    }
    assert_eq!(
        f.store
            .get_role_application_scope(f.workspace, "per_kind", "en_US")
            .await?,
        saved
    );
    let service = ApplicationService::new(f.store.for_actor(f.actor("per_kind").await?));
    let listed = ids(service.list_applications(f.user).await?);
    assert_eq!(listed, BTreeSet::from([all, own, selected]));
    for id in [all, own, selected, outside, no_logs] {
        let point = service
            .get_application_for_operation(f.user, id, Op::ListApplications)
            .await;
        if listed.contains(&id) {
            assert_eq!(point?.id, id);
        } else {
            denied(point);
        }
    }
    Ok(())
}

#[tokio::test]
async fn published_extension_invoke_uses_direct_acl_and_active_mapping() -> Result<()> {
    let f = Fixture::new().await?;
    let app = create(&f, K::WorkflowExtension, f.root, "scope-report").await?;
    let unrelated = create(&f, K::WorkflowExtension, f.root, "unpublished").await?;
    let document = f
        .store
        .get_or_create_editor_state(f.workspace, app, f.root)
        .await?
        .draft
        .document;
    FlowService::new(f.store.clone())
        .save_draft(SaveFlowDraftCommand {
            actor_user_id: f.root,
            application_id: app,
            document,
            change_kind: domain::FlowChangeKind::Logical,
            summary: "Extension fixture".into(),
        })
        .await?;
    let mut mapping = f
        .store
        .get_application_api_mapping(app)
        .await?
        .unwrap()
        .mapping;
    mapping.extension.as_mut().unwrap().invoke_role_codes = vec!["invoker".into()];
    ApplicationPublicationService::new(f.store.clone())
        .publish_active_version(PublishApplicationCommand {
            actor_user_id: f.root,
            application_id: app,
            mapping,
            api_enabled: true,
        })
        .await?;
    f.role(
        "invoker",
        &[Op::InvokeWorkflowExtension],
        Row::ScopeAll,
        &[],
    )
    .await?;
    f.bind(&["invoker"]).await?;
    let actor = f.actor("invoker").await?;
    let service = WorkflowExtensionRunService::new(f.store.for_actor(actor.clone()));
    for (selected, granted) in [(unrelated, false), (app, true)] {
        let view = f
            .store
            .replace_role_application_scope(&replace(
                &f,
                "invoker",
                vec![rule(K::WorkflowExtension, Mode::Allowlist, &[selected])],
            ))
            .await?;
        let active = view.applications.iter().find(|a| a.id == app).unwrap();
        assert!(active.api_enabled);
        assert_eq!(active.extension_method.as_deref(), Some("GET"));
        assert_eq!(active.extension_slug.as_deref(), Some("scope-report"));
        let inactive = view
            .applications
            .iter()
            .find(|a| a.id == unrelated)
            .unwrap();
        assert_eq!(
            (&inactive.extension_method, &inactive.extension_slug),
            (&None, &None)
        );
        let result = service
            .authorize_operation(&actor, WorkflowExtensionHttpMethod::Get, "scope-report")
            .await;
        if granted {
            assert_eq!(result?.operation().application_id, app);
        } else {
            assert!(matches!(result, Err(WorkflowExtensionRunError::Forbidden)));
        }
    }
    ApplicationPublicationService::new(f.store.clone())
        .unpublish(UnpublishApplicationCommand {
            actor_user_id: f.root,
            application_id: app,
        })
        .await?;
    let withdrawn = f
        .store
        .get_role_application_scope(f.workspace, "invoker", "en_US")
        .await?;
    let item = withdrawn.applications.iter().find(|a| a.id == app).unwrap();
    assert_eq!(
        (&item.extension_method, &item.extension_slug),
        (&None, &None),
        "an inactive publication is not a callable mapping"
    );
    Ok(())
}
