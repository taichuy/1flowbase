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
        include_shared: false,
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
async fn sharing_and_audit_commit_together_or_not_at_all() -> Result<()> {
    let f = Fixture::new().await?;
    let id = f.application(f.root, "Sharing").await?;
    let pool = f.store.pool();
    let service = ApplicationService::new(f.store.clone());
    service.set_application_sharing(f.root, id, true).await?;
    let state = || {
        sqlx::query_as::<_, (bool, i64)>("select shared, (select count(*) from audit_logs where target_id=$1 and event_code='application.sharing_changed') from applications where id=$1")
            .bind(id).fetch_one(pool)
    };
    assert_eq!(state().await?, (true, 1));
    let audit_id: Uuid = sqlx::query_scalar(
        "select id from audit_logs where workspace_id=$1 and scope_id=$1 and actor_user_id=$2
         and target_type='application' and target_id=$3 and event_code='application.sharing_changed'
         and payload=$4 and created_by=$2 and updated_by=$2",
    )
    .bind(f.workspace)
    .bind(f.root)
    .bind(id)
    .bind(serde_json::json!({"shared": true}))
    .fetch_one(pool)
    .await?;

    // A genuine unique violation at the second write must roll back the first.
    let mut audit = control_plane::audit::audit_log(
        Some(f.workspace),
        Some(f.root),
        "application",
        Some(id),
        "application.sharing_changed",
        serde_json::json!({"shared": false}),
    );
    audit.id = audit_id;
    let error = f
        .store
        .set_application_sharing(f.workspace, id, false, &audit)
        .await
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref::<sqlx::Error>(), Some(sqlx::Error::Database(db)) if db.is_unique_violation()),
        "{error:#}"
    );
    assert_eq!(state().await?, (true, 1));

    sqlx::query("update applications set lifecycle_state='deleting', deletion_requested_at=now(), api_enabled=false where id=$1").bind(id).execute(pool).await?;
    audit.id = Uuid::now_v7();
    let error = f
        .store
        .set_application_sharing(f.workspace, id, false, &audit)
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<ControlPlaneError>(),
        Some(&ControlPlaneError::NotFound("application"))
    );
    assert_eq!(state().await?, (true, 1));
    Ok(())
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
    // The active slug is not present in the application name or description.
    sqlx::query("update applications set name = 'Published integration' where id = $1")
        .bind(app)
        .execute(f.store.pool())
        .await?;
    let mut by_slug = page_query(K::WorkflowExtension);
    by_slug.q = Some("  SCOPE-REP ".into());
    assert_eq!(
        f.store
            .list_role_application_scope_applications(f.workspace, "invoker", &by_slug)
            .await?
            .items[0]
            .id,
        app
    );
    let actor = f.actor("invoker").await?;
    let service = WorkflowExtensionRunService::new(f.store.for_actor(actor.clone()));
    for (selected, granted) in [(unrelated, false), (app, true)] {
        f.store
            .replace_role_application_scope(&replace(
                &f,
                "invoker",
                vec![rule(K::WorkflowExtension, Mode::Allowlist, &[selected])],
            ))
            .await?;
        let view = f
            .store
            .list_role_application_scope_applications(
                f.workspace,
                "invoker",
                &page_query(K::WorkflowExtension),
            )
            .await?;
        let active = view.items.iter().find(|a| a.id == app).unwrap();
        assert!(active.api_enabled);
        assert_eq!(active.extension_method.as_deref(), Some("GET"));
        assert_eq!(active.extension_slug.as_deref(), Some("scope-report"));
        let inactive = view.items.iter().find(|a| a.id == unrelated).unwrap();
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
    assert!(f
        .store
        .list_role_application_scope_applications(f.workspace, "invoker", &by_slug)
        .await?
        .items
        .is_empty());
    let withdrawn = f
        .store
        .list_role_application_scope_applications(
            f.workspace,
            "invoker",
            &page_query(K::WorkflowExtension),
        )
        .await?;
    let item = withdrawn.items.iter().find(|a| a.id == app).unwrap();
    assert_eq!(
        (&item.extension_method, &item.extension_slug),
        (&None, &None),
        "an inactive publication is not a callable mapping"
    );
    Ok(())
}

#[tokio::test]
async fn scope_picker_pages_filter_before_paging_and_distinguish_missing_roles() -> Result<()> {
    let f = Fixture::new().await?;
    let a = f.application(f.root, "Alpha").await?;
    let b = f.application(f.root, "Beta").await?;
    let c = f.application(f.root, "Gamma").await?;
    create(&f, K::AgentLogs, f.root, "Other kind").await?;
    f.role("picker", &[Op::ListApplications], Row::ScopeAll, &[b])
        .await?;
    sqlx::query("update applications set updated_at = '2026-01-01' where workspace_id = $1")
        .bind(f.workspace)
        .execute(f.store.pool())
        .await?;
    sqlx::query("update applications set updated_at = '2026-02-01', description = 'Unique_100% description' where id = $1").bind(c).execute(f.store.pool()).await?;
    let read = async |q: &control_plane::ports::RoleApplicationScopePageQuery| {
        f.store
            .list_role_application_scope_applications(f.workspace, "picker", q)
            .await
    };
    let mut q = page_query(K::AgentFlow);
    q.page = Some(0);
    q.page_size = Some(2);
    let page = read(&q).await?;
    assert_eq!((page.page, page.page_size, page.has_more), (1, 2, true));
    assert_eq!(page.items.iter().map(|i| i.id).collect::<Vec<_>>(), [c, a]);
    assert!(page.items.iter().all(|i| !i.selected));
    q.page = Some(2);
    let last = read(&q).await?;
    assert!(!last.has_more);
    assert_eq!(last.items.len(), 1);
    assert_eq!(last.items[0].id, b);
    assert!(last.items[0].selected);
    q.page = Some(u32::MAX);
    q.page_size = Some(u32::MAX);
    let empty = read(&q).await?;
    assert_eq!(empty.page_size, 50);
    assert!(!empty.has_more && empty.items.is_empty());
    q.page = None;
    q.page_size = Some(0);
    q.selected_only = Some(true);
    let selected = read(&q).await?;
    assert_eq!(selected.page_size, 1);
    assert!(!selected.has_more && selected.items.len() == 1 && selected.items[0].id == b);
    // Shared-only C, explicit + shared B, and private A. One row per ID before paging.
    let service = ApplicationService::new(f.store.clone());
    for id in [b, c] {
        service.set_application_sharing(f.root, id, true).await?;
    }
    q.include_shared = Some(true);
    let first = read(&q).await?;
    assert!(first.has_more && first.items.len() == 1);
    assert_eq!(
        (
            first.items[0].id,
            first.items[0].selected,
            first.items[0].shared
        ),
        (c, false, true)
    );
    q.page = Some(2);
    let second = read(&q).await?;
    assert!(!second.has_more && second.items.len() == 1);
    assert_eq!(
        (
            second.items[0].id,
            second.items[0].selected,
            second.items[0].shared
        ),
        (b, true, true)
    );
    q.page = None;
    q.q = Some("gamma".into());
    assert_eq!(read(&q).await?.items[0].id, c);
    q.include_shared = Some(false);
    assert!(read(&q).await?.items.is_empty());
    q.selected_only = None;
    for (search, expected) in [("  LPh  ", a), ("  e_100%  ", c), ("CRIPT", c)] {
        q.q = Some(search.into());
        let page = read(&q).await?;
        assert!(!page.has_more);
        assert_eq!(
            page.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            [expected]
        );
    }
    q.selected_only = Some(true);
    q.q = Some("  ".into());
    let view = f
        .store
        .replace_role_application_scope(&replace(
            &f,
            "picker",
            vec![rule(K::AgentFlow, Mode::Unrestricted, &[b])],
        ))
        .await?;
    assert_eq!(
        view.kind_tree
            .iter()
            .map(|node| node.label)
            .collect::<Vec<_>>(),
        [
            "LLM Gateway",
            "Scheduled Task",
            "Event Trigger",
            "API Extension",
            "Log Collection"
        ]
    );
    assert!(view.kind_tree.iter().all(|node| node.children.is_empty()));
    assert!(view.rules[0].application_ids.is_empty());
    assert!(read(&q).await?.items.is_empty());
    let missing = f
        .store
        .list_role_application_scope_applications(f.workspace, "no-such-role", &q)
        .await
        .unwrap_err();
    assert_eq!(
        missing.downcast_ref::<ControlPlaneError>(),
        Some(&ControlPlaneError::NotFound("role"))
    );
    Ok(())
}
