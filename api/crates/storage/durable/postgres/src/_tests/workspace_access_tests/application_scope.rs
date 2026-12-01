use super::*;
use control_plane_contracts::{
    ports::{
        DeleteApplicationInput, ReplaceRoleApplicationScopeInput, ReplaceRoleConsolePolicyInput,
        RoleApplicationScopeItem,
    },
    ControlPlaneContractError as Error,
};
use domain::{RoleApplicationScope, RoleApplicationScopeMode as Mode};

async fn schedule_app(
    store: &PgControlPlaneStore,
    workspace: Uuid,
    user: Uuid,
    name: &str,
) -> Uuid {
    sqlx::query_scalar(
        "insert into applications (id, workspace_id, application_type, workflow_trigger_type, name, description, created_by) \
         values ($1, $2, 'workflow', 'schedule', $3, 'scheduled report', $4) returning id",
    )
    .bind(Uuid::now_v7()).bind(workspace).bind(name).bind(user)
    .fetch_one(store.pool()).await.unwrap()
}

#[tokio::test]
async fn role_application_scope_validates_before_replace_and_never_widens_on_deletion() {
    let schema = isolated_database().await;
    let pool = schema.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let tenant = root_tenant_id(&store).await;
    let workspace = insert_workspace(&store, tenant, "Scope A").await;
    let other = insert_workspace(&store, tenant, "Scope B").await;
    let user = Uuid::now_v7();
    insert_user(&store, user, "scope-owner", "reporter").await;
    insert_membership(&store, workspace, user).await;
    let role = insert_workspace_role(&store, workspace, "reporter").await;
    let inactive = insert_workspace_role(&store, workspace, "inactive").await;
    bind_role(&store, user, role).await;
    bind_role(&store, user, inactive).await;
    let app = schedule_app(&store, workspace, user, "Report").await;
    let other_app = schedule_app(&store, other, user, "Foreign report").await;
    let input = |mode, ids| ReplaceRoleApplicationScopeInput {
        actor_user_id: user,
        workspace_id: workspace,
        role_code: "reporter".into(),
        mode,
        application_ids: ids,
    };

    // An unknown role is not an unrestricted role. The same role code in a
    // different workspace is an independent policy owner.
    let missing = store
        .get_role_application_scope(other, "reporter")
        .await
        .unwrap_err();
    assert_eq!(
        missing.downcast_ref::<Error>(),
        Some(&Error::NotFound("role"))
    );
    let missing = store
        .replace_role_application_scope(&ReplaceRoleApplicationScopeInput {
            workspace_id: other,
            ..input(Mode::Allowlist, vec![other_app])
        })
        .await
        .unwrap_err();
    assert_eq!(
        missing.downcast_ref::<Error>(),
        Some(&Error::NotFound("role"))
    );
    sqlx::query("update roles set is_editable=false where id=$1")
        .bind(inactive)
        .execute(store.pool())
        .await
        .unwrap();
    for code in ["root", "inactive"] {
        let err = store
            .replace_role_application_scope(&ReplaceRoleApplicationScopeInput {
                role_code: code.into(),
                ..input(Mode::Allowlist, vec![app])
            })
            .await
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<Error>(),
            Some(&Error::PermissionDenied("root_role_immutable"))
        );
    }
    insert_workspace_role(&store, other, "reporter").await;
    let initial = store
        .get_role_application_scope(workspace, "reporter")
        .await
        .unwrap();
    assert_eq!(initial.mode, Mode::Unrestricted);
    assert!(initial.application_ids.is_empty() && initial.applications.is_empty());

    let policy = store
        .replace_role_console_policy(&ReplaceRoleConsolePolicyInput {
            actor_user_id: user,
            workspace_id: workspace,
            role_code: "reporter".into(),
            groups: vec![domain::RoleConsoleGroupPolicy::full(
                domain::ConsolePolicyGroup::other("reports").unwrap(),
            )],
        })
        .await
        .unwrap();
    let actor = domain::ActorContext::scoped(user, workspace, "reporter", []);
    assert_eq!(
        store
            .load_role_application_access_policies_for_user(&actor)
            .await
            .unwrap(),
        vec![(policy.clone(), RoleApplicationScope::Unrestricted)]
    );
    assert_eq!(policy.role_id(), role);

    // Both first-time writers return their own committed selection, never the
    // union of the two sets or a post-commit reread of the next writer's result.
    let alt = schedule_app(&store, workspace, user, "Alternate").await;
    let first = input(Mode::Allowlist, vec![app, app]);
    let second = input(Mode::Allowlist, vec![alt]);
    let (left, right) = tokio::join!(
        store.replace_role_application_scope(&first),
        store.replace_role_application_scope(&second),
    );
    let left = left.unwrap();
    let right = right.unwrap();
    assert_eq!(left.application_ids, vec![app]);
    assert_eq!(right.application_ids, vec![alt]);
    let final_view = store
        .get_role_application_scope(workspace, "reporter")
        .await
        .unwrap();
    assert!(final_view == left || final_view == right);

    let selected = store
        .replace_role_application_scope(&input(Mode::Allowlist, vec![app, app]))
        .await
        .unwrap();
    assert_eq!(selected.role_code, "reporter");
    assert_eq!(selected.mode, Mode::Allowlist);
    assert_eq!(selected.application_ids, vec![app]);
    assert_eq!(
        selected.applications,
        vec![RoleApplicationScopeItem {
            id: app,
            name: "Report".into(),
            description: "scheduled report".into(),
            application_type: domain::ApplicationType::Workflow,
            workflow_trigger_type: Some(domain::WorkflowTriggerType::Schedule),
        }]
    );
    for mode in [Mode::Allowlist, Mode::Unrestricted] {
        for invalid in [other_app, Uuid::now_v7()] {
            let err = store
                .replace_role_application_scope(&input(mode, vec![app, invalid, app]))
                .await
                .unwrap_err();
            assert_eq!(
                err.downcast_ref::<Error>(),
                Some(&Error::InvalidInput("application_ids"))
            );
            assert_eq!(
                store
                    .get_role_application_scope(workspace, "reporter")
                    .await
                    .unwrap(),
                selected
            );
        }
    }
    assert_eq!(
        store
            .get_role_application_scope(other, "reporter")
            .await
            .unwrap(),
        initial
    );
    assert_eq!(
        store
            .load_role_application_access_policies_for_user(&actor)
            .await
            .unwrap(),
        vec![(
            policy.clone(),
            RoleApplicationScope::Allowlist([app].into())
        )]
    );

    let reset = store
        .replace_role_application_scope(&input(Mode::Unrestricted, vec![app, app]))
        .await
        .unwrap();
    assert_eq!(reset, initial);
    store
        .replace_role_application_scope(&input(Mode::Allowlist, vec![app]))
        .await
        .unwrap();
    store
        .delete_application(&DeleteApplicationInput {
            actor_user_id: user,
            workspace_id: workspace,
            application_id: app,
        })
        .await
        .unwrap();
    let after_delete = store
        .get_role_application_scope(workspace, "reporter")
        .await
        .unwrap();
    assert_eq!(after_delete.mode, Mode::Allowlist);
    assert!(after_delete.application_ids.is_empty() && after_delete.applications.is_empty());
    assert_eq!(
        store
            .load_role_application_access_policies_for_user(&actor)
            .await
            .unwrap(),
        vec![(policy, RoleApplicationScope::Allowlist(Default::default()))]
    );

    sqlx::query("delete from user_role_bindings where user_id=$1 and role_id=$2")
        .bind(user)
        .bind(role)
        .execute(store.pool())
        .await
        .unwrap();
    assert!(store
        .load_role_application_access_policies_for_user(&actor)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn paired_role_reader_never_combines_a_revoked_role_with_a_later_scope() {
    use std::time::Duration;
    let schema = isolated_database().await;
    let pool = schema.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope = insert_workspace(&store, root_tenant_id(&store).await, "Snapshot").await;
    let user = Uuid::now_v7();
    insert_user(&store, user, "snapshot", "selected").await;
    insert_membership(&store, scope, user).await;
    let role = insert_workspace_role(&store, scope, "selected").await;
    bind_role(&store, user, role).await;
    store
        .replace_role_application_scope(&ReplaceRoleApplicationScopeInput {
            actor_user_id: user,
            workspace_id: scope,
            role_code: "selected".into(),
            mode: Mode::Allowlist,
            application_ids: vec![],
        })
        .await
        .unwrap();
    let actor = domain::ActorContext::scoped(user, scope, "selected", []);
    let before = store
        .load_role_application_access_policies_for_user(&actor)
        .await
        .unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].0.role_id(), role);
    assert_eq!(
        before[0].1,
        RoleApplicationScope::Allowlist(Default::default())
    );

    // Block the console-grants read after role selection. Release it together
    // with a revocation and a scope reset: (bound, unrestricted) never existed.
    let mut writer = store.pool().begin().await.unwrap();
    sqlx::query("lock table role_console_group_policies in access exclusive mode")
        .execute(&mut *writer)
        .await
        .unwrap();
    let blocker: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *writer)
        .await
        .unwrap();
    let revoke = async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "select exists(select 1 from pg_stat_activity \
                     where $1 = any(pg_blocking_pids(pid)) and wait_event_type = 'Lock')",
                )
                .bind(blocker)
                .fetch_one(store.pool())
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("policy reader must reach the controlled lock wait");
        sqlx::query("delete from user_role_bindings where user_id=$1 and role_id=$2")
            .bind(user)
            .bind(role)
            .execute(&mut *writer)
            .await
            .unwrap();
        sqlx::query("delete from role_application_scopes where role_id=$1")
            .bind(role)
            .execute(&mut *writer)
            .await
            .unwrap();
        writer.commit().await.unwrap();
    };
    let (during, ()) = tokio::join!(
        store.load_role_application_access_policies_for_user(&actor),
        revoke
    );
    let during = during.unwrap();
    assert!(
        during == before || during.is_empty(),
        "inconsistent policy snapshot: {during:?}"
    );
    assert!(store
        .load_role_application_access_policies_for_user(&actor)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn role_application_scope_schema_supports_natural_key_upserts_without_audit_fields() {
    let schema = isolated_database().await;
    let pool = schema.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    for (table, expected) in [
        ("role_application_scopes", "PRIMARY KEY (role_id)"),
        (
            "role_application_scope_items",
            "PRIMARY KEY (role_id, application_id)",
        ),
    ] {
        let pk: String = sqlx::query_scalar(
            "select pg_get_constraintdef(oid) from pg_constraint where conrelid=to_regclass($1) and contype='p'",
        ).bind(table).fetch_one(store.pool()).await.unwrap();
        assert_eq!(pk, expected);
    }
    let tenant = root_tenant_id(&store).await;
    let scope = insert_workspace(&store, tenant, "Natural keys").await;
    let foreign = insert_workspace(&store, tenant, "Other role owner").await;
    let user = Uuid::now_v7();
    insert_user(&store, user, "natural-key-user", "reader").await;
    let role = insert_workspace_role(&store, scope, "reader").await;
    let valid = schedule_app(&store, scope, user, "Local").await;
    let other = schedule_app(&store, foreign, user, "Foreign").await;
    for mode in ["unrestricted", "allowlist"] {
        let audit: (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
            "insert into role_application_scopes(role_id,mode) values ($1,$2) \
             on conflict(role_id) do update set mode=excluded.mode returning created_by,updated_by",
        )
        .bind(role)
        .bind(mode)
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(audit, (None, None));
    }
    for (id, inserted) in [(valid, 1), (valid, 0), (other, 1)] {
        let result = sqlx::query(
            "insert into role_application_scope_items(role_id,application_id) values ($1,$2) \
             on conflict(role_id,application_id) do nothing",
        )
        .bind(role)
        .bind(id)
        .execute(store.pool())
        .await
        .unwrap();
        assert_eq!(result.rows_affected(), inserted);
    }
    // Even a direct SQL client that bypasses replace validation cannot project
    // the other workspace's application into either read path.
    let view = store
        .get_role_application_scope(scope, "reader")
        .await
        .unwrap();
    assert_eq!(view.application_ids, vec![valid]);
    assert_eq!(
        crate::role_repository::role_application_scope_by_id(store.pool(), scope, role)
            .await
            .unwrap(),
        RoleApplicationScope::Allowlist([valid].into())
    );
    sqlx::query("delete from roles where id=$1")
        .bind(role)
        .execute(store.pool())
        .await
        .unwrap();
    let (headers, items): (i64, i64) = sqlx::query_as(
        "select (select count(*) from role_application_scopes where role_id=$1), \
                (select count(*) from role_application_scope_items where role_id=$1)",
    )
    .bind(role)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!((headers, items), (0, 0));
}
