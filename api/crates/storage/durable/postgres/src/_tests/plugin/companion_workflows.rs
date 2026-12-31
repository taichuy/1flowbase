use super::*;

async fn fixture() -> anyhow::Result<(PgControlPlaneStore, Uuid, Uuid, Uuid)> {
    let store = store().await;
    let user = actor(&store).await;
    let tenant = store.upsert_root_tenant().await?;
    let workspace = store
        .upsert_workspace(tenant.id, "settings-fixture")
        .await?
        .id;
    sqlx::query(r#"insert into extension_installations
        (id,category,organization,artifact_id,artifact_version,plugin_id,contract_version,
         protocol,display_name,source_kind,trust_level,verification_status,desired_state,
         signature_status,metadata_json,created_by)
        select gen_random_uuid(),'runtime-extensions','acme','demo',v,'demo@'||v,
          '1flowbase.extension-bus/v1','stdio_json_multiplex_v1','Demo','official_registry',
          'verified_official','valid',state,'verified',
          '{"managed_service":{"scope":"system","application_contributions":[{"code":"cleanup"}]}}',$1
        from (values ('1.0.0','active_requested'),('2.0.0','disabled')) x(v,state)"#)
        .bind(user).execute(store.pool()).await?;
    let app = Uuid::now_v7();
    let ordinary = Uuid::now_v7();
    for id in [app, ordinary] {
        sqlx::query("insert into applications(id,workspace_id,application_type,workflow_trigger_type,name,created_by,updated_by)
                    values ($1,$2,'workflow','schedule',$1::uuid::text,$3,$3)")
            .bind(id).bind(workspace).bind(user).execute(store.pool()).await?;
        sqlx::query("insert into workflow_schedule_triggers(id,application_id,scope_id,enabled,cron,timezone,created_by,updated_by)
                    values (gen_random_uuid(),$1,$2,true,'0 3 * * *','UTC',$3,$3)")
            .bind(id).bind(workspace).bind(user).execute(store.pool()).await?;
    }
    assert_eq!(store.companion_paths(ordinary).await?, None);
    assert!(
        !store
            .companion_known(workspace, "acme", "demo", "cleanup")
            .await?
    );
    assert!(store
        .register_companion(workspace, "acme", "demo", "cleanup", app, &[])
        .await
        .is_err());
    let paths = vec!["/api/console/managed-services/demo/batch".to_string()];
    store
        .register_companion(workspace, "acme", "demo", "cleanup", app, &paths)
        .await?;
    assert!(
        store
            .companion_known(workspace, "acme", "demo", "cleanup")
            .await?
    );
    assert_eq!(store.companion_paths(app).await?, Some(paths));
    Ok((store, workspace, app, ordinary))
}

#[tokio::test]
async fn ownership_follows_final_version_and_deletion_leaves_tombstone() -> anyhow::Result<()> {
    let (store, workspace, app, ordinary) = fixture().await?;
    let pool = store.pool();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "update extension_installations set desired_state='disabled' where artifact_id='demo'",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("update extension_installations set desired_state='active_requested' where artifact_id='demo' and artifact_version='2.0.0'").execute(&mut *tx).await?;
    tx.commit().await?;
    assert!(
        store
            .get_workflow_schedule_trigger(app)
            .await?
            .unwrap()
            .enabled
    );
    for change in [
        "update extension_installations set signature_status='missing' where artifact_id='demo'",
        "update extension_installations set verification_status='invalid' where artifact_id='demo'",
        "update extension_installations set metadata_json='{}' where artifact_id='demo'",
        "update extension_installations set desired_state='disabled' where artifact_id='demo'",
        "delete from extension_installations where artifact_id='demo'",
    ] {
        let mut tx = pool.begin().await?;
        sqlx::query(change).execute(&mut *tx).await?;
        sqlx::query("set constraints all immediate")
            .execute(&mut *tx)
            .await?;
        assert!(
            !sqlx::query_scalar::<_, bool>(
                "select enabled from workflow_schedule_triggers where application_id=$1"
            )
            .bind(app)
            .fetch_one(&mut *tx)
            .await?
        );
        tx.rollback().await?;
    }
    sqlx::query(
        "update extension_installations set desired_state='disabled' where artifact_id='demo'",
    )
    .execute(pool)
    .await?;
    assert_eq!(store.companion_paths(app).await?, Some(vec![]));
    assert!(sqlx::query(
        "update workflow_schedule_triggers set enabled=true where application_id=$1"
    )
    .bind(app)
    .execute(pool)
    .await
    .is_err());
    assert!(
        store
            .get_workflow_schedule_trigger(ordinary)
            .await?
            .unwrap()
            .enabled
    );
    sqlx::query("update extension_installations set desired_state='active_requested' where artifact_id='demo' and artifact_version='2.0.0'")
        .execute(pool).await?;
    assert!(
        !store
            .get_workflow_schedule_trigger(app)
            .await?
            .unwrap()
            .enabled
    );
    sqlx::query("delete from applications where id=$1")
        .bind(app)
        .execute(pool)
        .await?;
    assert!(
        store
            .companion_known(workspace, "acme", "demo", "cleanup")
            .await?
    );
    assert!(store
        .register_companion(
            workspace,
            "acme",
            "demo",
            "cleanup",
            ordinary,
            &["/x".into()]
        )
        .await
        .is_err());
    Ok(())
}

#[tokio::test]
async fn only_companion_schedules_exclude_in_flight_runs() -> anyhow::Result<()> {
    let (store, _, app, ordinary) = fixture().await?;
    let pool = store.pool();
    for sql in [
        "insert into flows(id,application_id,scope_id,created_by,updated_by) select id,id,scope_id,created_by,created_by from applications where id in ($1,$2)",
        "insert into flow_drafts(id,flow_id,scope_id,schema_version,document,created_by,updated_by) select id,id,scope_id,'v2','{}',created_by,created_by from flows where id in ($1,$2)",
        "insert into flow_compiled_plans(id,flow_id,flow_draft_id,schema_version,document_updated_at,plan,scope_id,created_by,updated_by) select id,id,id,'v2',now(),'{}',scope_id,created_by,created_by from flows where id in ($1,$2)",
    ] {
        sqlx::query(sql).bind(app).bind(ordinary).execute(pool).await?;
    }
    let insert = "insert into flow_runs(id,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by)
        select gen_random_uuid(),id,id,id,id,'workflow_schedule_run','queued',created_by from flows where id=$1";
    for id in [ordinary, ordinary, app] {
        sqlx::query(insert).bind(id).execute(pool).await?;
    }
    assert!(sqlx::query(insert).bind(app).execute(pool).await.is_err());
    for status in ["queued", "running", "succeeded"] {
        sqlx::query("update flow_runs set status=$2 where application_id=$1")
            .bind(app)
            .bind(status)
            .execute(pool)
            .await?;
        let listed = store.list_enabled_workflow_schedule_triggers().await?;
        assert!(listed.iter().any(|t| t.application_id == ordinary));
        assert_eq!(
            listed.iter().any(|t| t.application_id == app),
            status == "succeeded"
        );
    }
    Ok(())
}
