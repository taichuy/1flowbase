mod fixture;
mod migration;
mod per_kind;

use std::collections::BTreeSet;

use anyhow::Result;
use control_plane::{
    application::{
        ApplicationOperation as Op, ApplicationService, DeleteApplicationCommand,
        UpdateApplicationCommand,
    },
    application_public_api::api_keys::{
        ApplicationApiKeyService, CreateApplicationApiKeyCommand, ListApplicationApiKeysCommand,
        RevokeApplicationApiKeyCommand,
    },
    errors::ControlPlaneError,
    flow::{FlowService, SaveFlowDraftCommand},
    ports::{ApiKeyRepository, ApplicationRepository, RoleRepository},
};
use domain::{ConsoleOperationRowScope as Row, RoleApplicationScopeMode};
use fixture::Fixture;
use uuid::Uuid;

fn page_query(
    kind: domain::ApplicationKind,
) -> control_plane::ports::RoleApplicationScopePageQuery {
    control_plane::ports::RoleApplicationScopePageQuery {
        kind,
        q: None,
        include_shared: None,
        selected_only: None,
        page: None,
        page_size: None,
    }
}

fn key(user: Uuid, application_id: Uuid) -> CreateApplicationApiKeyCommand {
    CreateApplicationApiKeyCommand {
        actor_user_id: user,
        application_id,
        name: "scope test".into(),
        expires_at: None,
    }
}

fn denied<T>(result: Result<T>) {
    let Err(error) = result else {
        panic!("operation unexpectedly succeeded");
    };
    assert!(
        matches!(
            error.downcast_ref::<ControlPlaneError>(),
            Some(ControlPlaneError::PermissionDenied("permission_denied"))
        ),
        "expected a policy denial, got {error:#}"
    );
}

fn ids(applications: Vec<domain::ApplicationRecord>) -> BTreeSet<Uuid> {
    applications.into_iter().map(|app| app.id).collect()
}

fn key_ids(keys: Vec<domain::ApiKeyRecord>) -> Vec<Uuid> {
    keys.into_iter().map(|key| key.id).collect()
}

#[tokio::test]
async fn personal_key_rechecks_the_bound_pool_without_lending_after_revocation() -> Result<()> {
    let f = Fixture::new().await?;
    let app = f.application(f.root, "Target").await?;
    let create = [Op::CreateApplicationApiKey];
    f.role("issuer", &create, Row::ScopeAll, &[app]).await?;
    f.role("empty_scope", &create, Row::ScopeAll, &[]).await?;
    f.role("viewer", &[Op::GetApplication], Row::ScopeAll, &[app])
        .await?;
    f.bind(&["empty_scope", "issuer", "viewer"]).await?;
    let issuer = ApplicationApiKeyService::new(f.store.for_actor(f.actor("issuer").await?));
    let token = issuer.create_api_key(key(f.user, app)).await?.token;
    let keys = ApplicationApiKeyService::new(f.store.clone());
    keys.authenticate_bearer_token(&token).await?;

    // A currently bound issuer outside the filtered user pool must not contribute.
    let filtered = ["empty_scope", "viewer"];
    let (pairs, _) = f
        .store
        .load_personal_key_access(f.user, f.workspace, &filtered, app)
        .await?;
    assert_eq!(pairs.len(), 2);
    f.bind(&filtered).await?;
    // Conversely, a stale user pool cannot restore the removed issuer.
    let (pairs, _) = f
        .store
        .load_personal_key_access(f.user, f.workspace, &["issuer", "viewer", "viewer"], app)
        .await?;
    assert_eq!(pairs.len(), 1);
    assert_eq!(
        keys.authenticate_bearer_token(&token)
            .await
            .unwrap_err()
            .downcast_ref::<ControlPlaneError>(),
        Some(&ControlPlaneError::NotAuthenticated)
    );
    Ok(())
}

#[tokio::test]
async fn key_only_role_can_issue_only_on_a_without_other_operations() -> Result<()> {
    let f = Fixture::new().await?;
    let a = f.application(f.root, "A").await?;
    let b = f.application(f.user, "B owned by the caller").await?;
    f.role(
        "key_issuer",
        &[Op::CreateApplicationApiKey],
        Row::ScopeAll,
        &[b],
    )
    .await?;
    f.bind(&["key_issuer"]).await?;
    let store = f.store.for_actor(f.actor("key_issuer").await?);
    let applications = ApplicationService::new(store.clone());
    let flows = FlowService::new(store.clone());
    let keys = ApplicationApiKeyService::new(store);
    let list = |application_id| {
        keys.list_api_keys(ListApplicationApiKeysCommand {
            actor_user_id: f.user,
            application_id,
        })
    };
    let revoke = |application_id, api_key_id| {
        keys.revoke_api_key(RevokeApplicationApiKeyCommand {
            actor_user_id: f.user,
            application_id,
            api_key_id,
        })
    };

    // Seed a revocable B key as this member, then exclude B. Ownership is not the denial.
    let b_key = keys.create_api_key(key(f.user, b)).await?.api_key.id;
    f.allow_only("key_issuer", &[a]).await?;
    let issued = keys.create_api_key(key(f.user, a)).await?.api_key;
    assert_eq!(issued.application_id, Some(a));
    assert_eq!(issued.creator_user_id, f.user);
    denied(keys.create_api_key(key(f.user, b)).await);
    denied(list(a).await);
    denied(revoke(a, issued.id).await);
    denied(applications.list_applications(f.user).await);
    // The durable key list is creator-scoped. Inspect the member's keys, not root's.
    assert_eq!(
        key_ids(f.store.list_application_api_keys(a, f.user).await?),
        [issued.id]
    );
    f.grant_rows(
        "key_issuer",
        &[
            Op::ListApplicationApiKeys,
            Op::CreateApplicationApiKey,
            Op::RevokeApplicationApiKey,
            Op::ListApplications,
        ],
        Row::ScopeAll,
    )
    .await?;
    assert_eq!(
        ids(applications.list_applications(f.user).await?),
        BTreeSet::from([a])
    );
    assert_eq!(key_ids(list(a).await?), [issued.id]);
    revoke(a, issued.id).await?;
    assert!(list(a).await?.is_empty());
    let replacement = keys.create_api_key(key(f.user, a)).await?.api_key;
    assert_eq!(key_ids(list(a).await?), [replacement.id]);

    denied(list(b).await);
    denied(keys.create_api_key(key(f.user, b)).await);
    denied(revoke(b, b_key).await);
    assert_eq!(
        key_ids(f.store.list_application_api_keys(b, f.user).await?),
        [b_key]
    );

    let root_flows = FlowService::new(f.store.clone());
    let original = root_flows
        .get_or_create_editor_state(f.root, a)
        .await?
        .draft
        .document;
    let mut edit = original.clone();
    edit["meta"]["name"] = "Disallowed draft edit".into();
    denied(flows.get_or_create_editor_state(f.user, a).await);
    denied(
        flows
            .save_draft(SaveFlowDraftCommand {
                actor_user_id: f.user,
                application_id: a,
                document: edit,
                change_kind: domain::FlowChangeKind::Logical,
                summary: "Disallowed draft edit".into(),
            })
            .await,
    );
    denied(
        applications
            .update_application(UpdateApplicationCommand {
                actor_user_id: f.user,
                application_id: a,
                name: "Disallowed rename".into(),
                description: String::new(),
                tag_ids: vec![],
                icon: None,
                icon_type: None,
                icon_background: None,
            })
            .await,
    );
    assert_eq!(
        root_flows
            .get_or_create_editor_state(f.root, a)
            .await?
            .draft
            .document,
        original
    );
    assert_eq!(
        f.store.get_application(f.workspace, a).await?.unwrap().name,
        "A"
    );
    Ok(())
}

#[tokio::test]
async fn draft_and_key_roles_cannot_lend_each_other_an_operation_or_application() -> Result<()> {
    let f = Fixture::new().await?;
    let a = f.application(f.root, "Draft target").await?;
    let b = f.application(f.root, "Key target").await?;
    f.role("draft_writer", &[Op::SaveDraft], Row::ScopeAll, &[a])
        .await?;
    f.role(
        "key_issuer",
        &[Op::CreateApplicationApiKey],
        Row::ScopeAll,
        &[b],
    )
    .await?;
    f.bind(&["draft_writer", "key_issuer"]).await?;

    let mut doc_a = f
        .store
        .get_or_create_editor_state(f.workspace, a, f.root)
        .await?
        .draft
        .document;
    let doc_b = f
        .store
        .get_or_create_editor_state(f.workspace, b, f.root)
        .await?
        .draft
        .document;
    doc_a["meta"]["name"] = "Allowed draft edit".into();
    let mut attempted_b = doc_b.clone();
    attempted_b["meta"]["name"] = "Forbidden draft edit".into();
    let draft = |application_id, document| SaveFlowDraftCommand {
        actor_user_id: f.user,
        application_id,
        document,
        change_kind: domain::FlowChangeKind::Logical,
        summary: "scope test".into(),
    };
    let writer = f.store.for_actor(f.actor("draft_writer").await?);
    let flows = FlowService::new(writer.clone());
    assert_eq!(
        flows
            .save_draft(draft(a, doc_a.clone()))
            .await?
            .draft
            .document,
        doc_a
    );
    denied(flows.save_draft(draft(b, attempted_b.clone())).await);
    denied(
        ApplicationApiKeyService::new(writer)
            .create_api_key(key(f.user, b))
            .await,
    );

    let issuer = f.store.for_actor(f.actor("key_issuer").await?);
    let keys = ApplicationApiKeyService::new(issuer.clone());
    assert_eq!(
        keys.create_api_key(key(f.user, b))
            .await?
            .api_key
            .application_id,
        Some(b)
    );
    denied(keys.create_api_key(key(f.user, a)).await);
    denied(
        FlowService::new(issuer)
            .save_draft(draft(b, attempted_b))
            .await,
    );
    assert_eq!(
        f.store
            .get_or_create_editor_state(f.workspace, b, f.root)
            .await?
            .draft
            .document,
        doc_b
    );
    // Even when both pairs are evaluated together, each operation remains on its own app.
    for (op, expected) in [(Op::SaveDraft, a), (Op::CreateApplicationApiKey, b)] {
        let plan = f
            .combined_row_plan(&["draft_writer", "key_issuer"], op)
            .await?;
        assert_eq!(
            ids(f.store.list_applications(f.workspace, f.user, plan).await?),
            BTreeSet::from([expected]),
            "{op:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn deleting_the_last_selected_app_keeps_existing_and_new_apps_denied() -> Result<()> {
    let f = Fixture::new().await?;
    let a = f.application(f.root, "Selected").await?;
    let b = f.application(f.user, "Already existed").await?;
    f.role(
        "key_issuer",
        &[Op::CreateApplicationApiKey, Op::ListApplications],
        Row::ScopeAll,
        &[a],
    )
    .await?;
    f.bind(&["key_issuer"]).await?;
    let store = f.store.for_actor(f.actor("key_issuer").await?);
    let applications = ApplicationService::new(store.clone());
    assert_eq!(
        ids(applications.list_applications(f.user).await?),
        BTreeSet::from([a])
    );
    ApplicationService::new(f.store.clone())
        .delete_application(DeleteApplicationCommand {
            actor_user_id: f.root,
            application_id: a,
        })
        .await?;
    let c = f.application(f.root, "Created after deletion").await?;

    let scope = f
        .store
        .get_role_application_scope(f.workspace, "key_issuer", "en_US")
        .await?;
    assert_eq!(scope.rules[0].mode, RoleApplicationScopeMode::Allowlist);
    assert!(scope.rules[0].application_ids.is_empty());
    assert_eq!(
        f.store
            .list_role_application_scope_applications(
                f.workspace,
                "key_issuer",
                &page_query(domain::ApplicationKind::AgentFlow)
            )
            .await?
            .items
            .iter()
            .map(|a| a.id)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([b, c])
    );
    assert!(applications.list_applications(f.user).await?.is_empty());
    let keys = ApplicationApiKeyService::new(store);
    denied(keys.create_api_key(key(f.user, b)).await);
    denied(keys.create_api_key(key(f.user, c)).await);
    let Err(missing) = keys.create_api_key(key(f.user, a)).await else {
        panic!("deleted application still exists");
    };
    assert!(
        matches!(
            missing.downcast_ref::<ControlPlaneError>(),
            Some(ControlPlaneError::NotFound("application"))
        ),
        "{missing:#}"
    );
    Ok(())
}

#[tokio::test]
async fn mixed_own_and_scope_all_sql_matches_role_local_point_decisions() -> Result<()> {
    let f = Fixture::new().await?;
    let own = f.application(f.user, "Own and selected").await?;
    let own_outside = f.application(f.user, "Own but not selected").await?;
    let wrong_owner = f.application(f.root, "Selected by Own only").await?;
    let any_owner = f.application(f.root, "Selected by ScopeAll").await?;
    let outside = f.application(f.root, "Not selected").await?;
    f.role(
        "own_lister",
        &[Op::ListApplications],
        Row::Own,
        &[own, wrong_owner],
    )
    .await?;
    f.role(
        "all_lister",
        &[Op::ListApplications],
        Row::ScopeAll,
        &[any_owner],
    )
    .await?;
    f.bind(&["own_lister", "all_lister"]).await?;

    let mut point_ids = BTreeSet::new();
    for (role, allowed) in [("own_lister", own), ("all_lister", any_owner)] {
        let actor = f.actor(role).await?;
        let service = ApplicationService::new(f.store.for_actor(actor));
        assert_eq!(
            ids(service.list_applications(f.user).await?),
            BTreeSet::from([allowed])
        );
        for id in [own, own_outside, wrong_owner, any_owner, outside] {
            let point = service
                .get_application_for_operation(f.user, id, Op::ListApplications)
                .await;
            if id == allowed {
                assert_eq!(point?.id, id);
                point_ids.insert(id);
            } else {
                denied(point);
            }
        }
    }
    let plan = f
        .combined_row_plan(&["own_lister", "all_lister"], Op::ListApplications)
        .await?;
    let candidates = ApplicationService::new(f.store.clone())
        .list_applications(f.root)
        .await?;
    let mixed_point_ids: BTreeSet<_> = candidates
        .iter()
        .filter(|row| plan.allows_application(f.user, row.id, row.created_by, row.kind().unwrap()))
        .map(|row| row.id)
        .collect();
    let listed = ids(f.store.list_applications(f.workspace, f.user, plan).await?);
    assert_eq!(listed, BTreeSet::from([own, any_owner]));
    assert_eq!(listed, point_ids, "union of the two real service reads");
    assert_eq!(
        listed, mixed_point_ids,
        "point predicate of the same mixed plan"
    );
    Ok(())
}
