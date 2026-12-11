mod deletion;
mod visibility;

use control_plane_contracts::ports::{
    ApplicationArchiveReleaseDigest, ApplicationRepository, CreateApplicationInput,
    DeleteApplicationInput,
};
use storage_durable_postgres::{run_migrations, PgControlPlaneStore};
use uuid::Uuid;

fn base_database_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase".into())
}

async fn isolated_database() -> postgres_test_support::PostgresTestSchema {
    postgres_test_support::PostgresTestSchema::create(&base_database_url())
        .await
        .unwrap()
}

async fn root_tenant_id(store: &PgControlPlaneStore) -> Uuid {
    sqlx::query_scalar("select id from tenants where code = 'root-tenant'")
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn seed_workspace(store: &PgControlPlaneStore, name: &str) -> Uuid {
    let workspace_id = Uuid::now_v7();
    sqlx::query(
        "insert into workspaces (id, tenant_id, name, created_by, updated_by) values ($1, $2, $3, null, null)",
    )
    .bind(workspace_id)
    .bind(root_tenant_id(store).await)
    .bind(name)
    .execute(store.pool())
    .await
    .unwrap();
    workspace_id
}

async fn seed_user(store: &PgControlPlaneStore, workspace_id: Uuid, account_prefix: &str) -> Uuid {
    let user_id = Uuid::now_v7();
    let account = format!("{account_prefix}-{}", user_id.simple());
    sqlx::query(
        r#"
        insert into users (
            id, account, email, phone, password_hash, name, nickname, avatar_url, introduction,
            default_display_role, email_login_enabled, phone_login_enabled, status, session_version,
            created_by, updated_by
        ) values (
            $1, $2, $3, null, 'hash', $4, $5, null, '', 'member', true, false, 'active', 1, null, null
        )
        "#,
    )
    .bind(user_id)
    .bind(&account)
    .bind(format!("{account}@example.com"))
    .bind(&account)
    .bind(&account)
    .execute(store.pool())
    .await
    .unwrap();

    sqlx::query(
        "insert into workspace_memberships (id, workspace_id, user_id, introduction) values ($1, $2, $3, '')",
    )
    .bind(Uuid::now_v7())
    .bind(workspace_id)
    .bind(user_id)
    .execute(store.pool())
    .await
    .unwrap();

    user_id
}

async fn seed_release_application(
    store: &PgControlPlaneStore,
    workspace_id: Uuid,
    actor_user_id: Uuid,
    name: &str,
) -> domain::ApplicationRecord {
    ApplicationRepository::create_application(
        store,
        &CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::AgentFlow,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: name.into(),
            description: String::new(),
            icon: None,
            icon_type: None,
            icon_background: None,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn ac_001_archive_release_settlement_is_idempotent_incrementing_and_batch_atomic() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = seed_workspace(&store, "Archive releases").await;
    let actor_user_id = seed_user(&store, workspace_id, "archive-release").await;
    let application =
        seed_release_application(&store, workspace_id, actor_user_id, "Versioned").await;

    let first = ApplicationRepository::settle_application_archive_releases(
        &store,
        workspace_id,
        &[ApplicationArchiveReleaseDigest {
            application_id: application.id,
            release_digest: "a".repeat(64),
        }],
    )
    .await
    .unwrap();
    assert_eq!(first[0].release_version, 1);

    let repeated = ApplicationRepository::settle_application_archive_releases(
        &store,
        workspace_id,
        &[ApplicationArchiveReleaseDigest {
            application_id: application.id,
            release_digest: "a".repeat(64),
        }],
    )
    .await
    .unwrap();
    assert_eq!(repeated[0].release_version, 1);

    let changed = ApplicationRepository::settle_application_archive_releases(
        &store,
        workspace_id,
        &[ApplicationArchiveReleaseDigest {
            application_id: application.id,
            release_digest: "b".repeat(64),
        }],
    )
    .await
    .unwrap();
    assert_eq!(changed[0].release_version, 2);

    let batch_error = ApplicationRepository::settle_application_archive_releases(
        &store,
        workspace_id,
        &[
            ApplicationArchiveReleaseDigest {
                application_id: application.id,
                release_digest: "c".repeat(64),
            },
            ApplicationArchiveReleaseDigest {
                application_id: Uuid::from_u128(u128::MAX),
                release_digest: "d".repeat(64),
            },
        ],
    )
    .await;
    assert!(batch_error.is_err());

    let persisted: (i64, Option<String>) =
        sqlx::query_as("select release_version, release_digest from applications where id = $1")
            .bind(application.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(persisted, (2, Some("b".repeat(64))));
}

#[tokio::test]
async fn ac_001_concurrent_identical_archive_release_settlement_increments_once() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = seed_workspace(&store, "Concurrent archive releases").await;
    let actor_user_id = seed_user(&store, workspace_id, "archive-concurrent").await;
    let application =
        seed_release_application(&store, workspace_id, actor_user_id, "Concurrent").await;
    let digest = [ApplicationArchiveReleaseDigest {
        application_id: application.id,
        release_digest: "e".repeat(64),
    }];

    let (left, right) = tokio::join!(
        ApplicationRepository::settle_application_archive_releases(&store, workspace_id, &digest),
        ApplicationRepository::settle_application_archive_releases(&store, workspace_id, &digest)
    );
    assert_eq!(left.unwrap()[0].release_version, 1);
    assert_eq!(right.unwrap()[0].release_version, 1);
}

#[tokio::test]
async fn list_applications_scopes_rows_by_workspace_and_owner() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = seed_workspace(&store, "Applications").await;
    let actor_user_id = seed_user(&store, workspace_id, "owner").await;
    let other_user_id = seed_user(&store, workspace_id, "other").await;

    let owned = <PgControlPlaneStore as ApplicationRepository>::create_application(
        &store,
        &CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::AgentFlow,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: "Owned App".into(),
            description: "owned".into(),
            icon: Some("RobotOutlined".into()),
            icon_type: Some("iconfont".into()),
            icon_background: Some("#E6F7F2".into()),
        },
    )
    .await
    .unwrap();

    <PgControlPlaneStore as ApplicationRepository>::create_application(
        &store,
        &CreateApplicationInput {
            workflow_trigger_config: None,
            actor_user_id: other_user_id,
            workspace_id,
            application_type: domain::ApplicationType::AgentFlow,
            workflow_trigger_type: None,
            name: "Foreign App".into(),
            description: "foreign".into(),
            icon: None,
            icon_type: None,
            icon_background: None,
        },
    )
    .await
    .unwrap();

    let own_only = <PgControlPlaneStore as ApplicationRepository>::list_applications(
        &store,
        workspace_id,
        actor_user_id,
        domain::ApplicationVisibilityPlan(
            [(
                domain::ApplicationKind::AgentFlow,
                domain::KindVisibilityPlan::Scoped {
                    unrestricted_own: true,
                    any_owner_ids: Default::default(),
                    own_only_ids: Default::default(),
                },
            )]
            .into(),
        ),
    )
    .await
    .unwrap();
    let all_rows = <PgControlPlaneStore as ApplicationRepository>::list_applications(
        &store,
        workspace_id,
        actor_user_id,
        domain::ApplicationVisibilityPlan::all(),
    )
    .await
    .unwrap();

    assert_eq!(own_only.len(), 1);
    assert_eq!(own_only[0].id, owned.id);
    assert_eq!(all_rows.len(), 2);
}

#[tokio::test]
async fn get_application_returns_section_hooks_with_null_runtime_targets() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = seed_workspace(&store, "Applications Detail").await;
    let actor_user_id = seed_user(&store, workspace_id, "detail").await;
    let created = <PgControlPlaneStore as ApplicationRepository>::create_application(
        &store,
        &CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::AgentFlow,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: "Detail App".into(),
            description: "detail".into(),
            icon: None,
            icon_type: None,
            icon_background: None,
        },
    )
    .await
    .unwrap();

    let detail = <PgControlPlaneStore as ApplicationRepository>::get_application(
        &store,
        workspace_id,
        created.id,
    )
    .await
    .unwrap()
    .unwrap();

    assert_eq!(
        detail.sections.api.invoke_routing_mode,
        "api_key_bound_application"
    );
    assert_eq!(
        detail.sections.api.invoke_path_template.as_deref(),
        Some("/api/agent/v1/runs")
    );
    assert_eq!(detail.sections.api.api_capability_status, "not_published");
    assert_eq!(detail.sections.api.credentials_status, "missing");
    assert_eq!(detail.sections.logs.status, "planned");
    assert_eq!(detail.sections.logs.runs_capability_status, "planned");
    assert_eq!(detail.sections.orchestration.current_draft_id, None);
}

#[tokio::test]
async fn create_workflow_application_persists_trigger_type() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = seed_workspace(&store, "Workflow Trigger Type").await;
    let actor_user_id = seed_user(&store, workspace_id, "workflow-trigger").await;
    let created = <PgControlPlaneStore as ApplicationRepository>::create_application(
        &store,
        &CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::Workflow,
            workflow_trigger_type: Some(domain::WorkflowTriggerType::Schedule),
            workflow_trigger_config: None,
            name: "Scheduled Workflow".into(),
            description: "scheduled".into(),
            icon: None,
            icon_type: None,
            icon_background: None,
        },
    )
    .await
    .unwrap();

    let detail = <PgControlPlaneStore as ApplicationRepository>::get_application(
        &store,
        workspace_id,
        created.id,
    )
    .await
    .unwrap()
    .unwrap();

    assert_eq!(
        detail.workflow_trigger_type,
        Some(domain::WorkflowTriggerType::Schedule)
    );
}

#[tokio::test]
async fn delete_application_cascades_flow_runtime_and_tag_bindings() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = seed_workspace(&store, "Applications Delete").await;
    let actor_user_id = seed_user(&store, workspace_id, "delete").await;
    let created = <PgControlPlaneStore as ApplicationRepository>::create_application(
        &store,
        &CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::AgentFlow,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: "Delete App".into(),
            description: "delete".into(),
            icon: None,
            icon_type: None,
            icon_background: None,
        },
    )
    .await
    .unwrap();

    let tag_id = Uuid::now_v7();
    sqlx::query(
        r#"
        insert into application_tags (id, workspace_id, name, normalized_name, created_by, updated_by)
        values ($1, $2, '客服', '客服', $3, $3)
        "#,
    )
    .bind(tag_id)
    .bind(workspace_id)
    .bind(actor_user_id)
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        "insert into application_tag_bindings (id, scope_id, application_id, tag_id, created_by, updated_by) values ($1, (select scope_id from applications where id = $2), $2, $3, $4, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(created.id)
    .bind(tag_id)
    .bind(actor_user_id)
    .execute(store.pool())
    .await
    .unwrap();

    let run_id = deletion::seed_runs(&store, workspace_id, created.id, actor_user_id, 1).await;
    let other = seed_release_application(&store, workspace_id, actor_user_id, "Unaffected").await;
    deletion::seed_dependencies(&store, workspace_id, created.id, actor_user_id, run_id).await;

    let child = Uuid::now_v7();
    let parent = Uuid::now_v7();
    sqlx::query(
        "insert into runtime_canonical_contents (id, scope_id, application_id, content_hash, content, byte_size)
         values ($1,$3,$4,'sha256:' || repeat('1',64),'{}',2),
                ($2,$3,$4,'sha256:' || repeat('2',64),jsonb_build_object('r',$1::uuid),44)",
    )
    .bind(child).bind(parent).bind(workspace_id).bind(created.id)
    .execute(store.pool()).await.unwrap();
    sqlx::query("insert into runtime_canonical_content_edges values ($1,$2)")
        .bind(parent)
        .bind(child)
        .execute(store.pool())
        .await
        .unwrap();

    let command = DeleteApplicationInput {
        actor_user_id,
        workspace_id,
        application_id: created.id,
    };
    ApplicationRepository::delete_application(
        &store,
        &DeleteApplicationInput {
            workspace_id: Uuid::now_v7(),
            ..command
        },
    )
    .await
    .unwrap_err();
    let edge_exists = || {
        sqlx::query_scalar::<_, bool>(
        "select exists(select from runtime_canonical_content_edges where parent_content_id=$1 and child_content_id=$2)"
    ).bind(parent).bind(child).fetch_one(store.pool())
    };
    assert!(edge_exists().await.unwrap());

    ApplicationRepository::delete_application(&store, &command)
        .await
        .unwrap();

    deletion::assert_lifecycle(&store, &command, other.id, run_id).await;
    for table in [
        "application_tag_bindings",
        "runtime_canonical_content_edges",
        "runtime_canonical_contents",
        "flows",
        "flow_drafts",
        "flow_compiled_plans",
        "flow_runs",
    ] {
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "select count(*)::bigint from {table}"
        )))
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(count, 0, "{table} should be empty after application delete");
    }
}

#[tokio::test]
async fn workflow_trigger_type_migration_normalizes_and_rejects_manual() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool.clone());
    let workspace_id = seed_workspace(&store, "Workflow Trigger Constraint").await;
    let actor_user_id = seed_user(&store, workspace_id, "workflow-trigger-constraint").await;
    let created = <PgControlPlaneStore as ApplicationRepository>::create_application(
        &store,
        &CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::Workflow,
            workflow_trigger_type: Some(domain::WorkflowTriggerType::Extension),
            workflow_trigger_config: None,
            name: "Extension Workflow".into(),
            description: "extension".into(),
            icon: None,
            icon_type: None,
            icon_background: None,
        },
    )
    .await
    .unwrap();

    let error =
        sqlx::query("update applications set workflow_trigger_type = 'manual' where id = $1")
            .bind(created.id)
            .execute(&pool)
            .await
            .unwrap_err();

    assert!(error
        .to_string()
        .contains("applications_workflow_trigger_type_check"));
}

#[tokio::test]
async fn application_delete_closure_has_indexed_foreign_key_probes() {
    let schema = isolated_database().await;
    let pool = schema.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    // All FK equality columns must lead the index (in any order); INCLUDE
    // columns and predicates on unrelated columns cannot cover these probes.
    let missing: Vec<String> = sqlx::query_scalar(
        r#"
with recursive reachable(rel) as (
    select 'applications'::regclass::oid
    union
    select fk.conrelid from pg_constraint fk join reachable r on fk.confrelid = r.rel
    where fk.contype = 'f' and fk.confdeltype = 'c'
)
select fk.conrelid::regclass::text || '.' || fk.conname from pg_constraint fk
join reachable r on r.rel = fk.confrelid
where fk.contype = 'f' and fk.confdeltype in ('c','n','r','a')
and not exists (
    select 1 from pg_index i join pg_class ix on ix.oid = i.indexrelid
    join pg_am am on am.oid = ix.relam
    where i.indrelid = fk.conrelid and i.indisvalid and i.indisready and i.indislive
      and am.amname in ('btree','hash') and i.indnkeyatts >= cardinality(fk.conkey)
      and i.indkey[0:cardinality(fk.conkey)-1] @> fk.conkey
      and (i.indpred is null or exists (
          select 1 from pg_attribute a where a.attrelid = fk.conrelid and a.attnum = any(fk.conkey)
            and pg_get_expr(i.indpred,i.indrelid) = format('(%I IS NOT NULL)',a.attname)
      ))
)
order by 1
"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        missing.is_empty(),
        "unindexed application deletion FKs: {missing:?}"
    );
}
