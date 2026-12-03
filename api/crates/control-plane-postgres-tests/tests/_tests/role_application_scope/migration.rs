use anyhow::Result;
use domain::ApplicationKind;
use sqlx::migrate::Migrator;
use std::{borrow::Cow, collections::BTreeMap};
use uuid::Uuid;

#[tokio::test]
async fn forward_migration_partitions_flat_grants_and_retains_every_empty_header() -> Result<()> {
    let pool = crate::isolated_database().await.connect().await?;
    Migrator {
        migrations: Cow::Owned(
            sqlx::migrate!("../storage/durable/postgres/migrations")
                .iter()
                .filter(|m| m.version <= 20261201010000)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await?;
    let workspace = Uuid::now_v7();
    let tenant = postgres_test_support::insert_historical_root_tenant(&pool).await?;
    postgres_test_support::insert_historical_workspace(
        &pool,
        workspace,
        tenant,
        "Per-kind migration",
    )
    .await?;
    let owner = Uuid::now_v7();
    sqlx::query("insert into users(id,account,email,password_hash,name,nickname,status) values ($1,'owner','owner@example.com','unused','Owner','Owner','active')").bind(owner).execute(&pool).await?;
    let [flat, empty, unrestricted] = [(); 3].map(|_| Uuid::now_v7());
    for (id, code, mode) in [
        (flat, "flat", "allowlist"),
        (empty, "empty", "allowlist"),
        (unrestricted, "open", "unrestricted"),
    ] {
        sqlx::query("insert into roles(id,scope_id,scope_kind,workspace_id,code,name) values ($1,$2,'workspace',$2,$3,$3)").bind(id).bind(workspace).bind(code).execute(&pool).await?;
        sqlx::query(
            "insert into role_application_scopes(role_id,mode,created_by) values ($1,$2,$3)",
        )
        .bind(id)
        .bind(mode)
        .bind(owner)
        .execute(&pool)
        .await?;
    }
    let mut expected = BTreeMap::new();
    for kind in ApplicationKind::ALL {
        // No event selected, even though there is an event in the workspace.
        let app = Uuid::now_v7();
        sqlx::query("insert into applications(id, workspace_id, application_type, workflow_trigger_type, name, description, created_by) values($1,$2,$3,$4,$5,'',$6)").bind(app).bind(workspace).bind(kind.application_type().as_str()).bind(kind.workflow_trigger_type().map(|t|t.as_str())).bind(kind.as_str()).bind(owner).execute(&pool).await?;
        if kind != ApplicationKind::WorkflowEvent {
            sqlx::query("insert into role_application_scope_items(role_id,application_id,created_by) values ($1,$2,$3)").bind(flat).bind(app).bind(owner).execute(&pool).await?;
            expected.insert(kind.as_str().to_owned(), app);
        }
    }
    storage_durable_postgres::run_migrations(&pool).await?;
    for role in [flat, empty] {
        let headers: Vec<(String, String, Uuid)> = sqlx::query_as(
            "select application_kind,mode,created_by from role_application_scopes where role_id=$1",
        )
        .bind(role)
        .fetch_all(&pool)
        .await?;
        assert_eq!(headers.len(), 5);
        for kind in ApplicationKind::ALL {
            assert!(headers.contains(&(kind.as_str().into(), "allowlist".into(), owner)));
        }
    }
    let items:Vec<(String,Uuid)>=sqlx::query_as("select application_kind,application_id from role_application_scope_items where role_id=$1 and created_by=$2").bind(flat).bind(owner).fetch_all(&pool).await?;
    assert_eq!(items.into_iter().collect::<BTreeMap<_, _>>(), expected);
    let open: i64 =
        sqlx::query_scalar("select count(*) from role_application_scopes where role_id=$1")
            .bind(unrestricted)
            .fetch_one(&pool)
            .await?;
    assert_eq!(open, 0);
    Ok(())
}
