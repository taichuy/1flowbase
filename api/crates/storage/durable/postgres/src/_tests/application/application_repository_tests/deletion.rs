use super::*;
use std::time::Instant;

const RUNS: &str = "insert into flow_runs(id,application_id,scope_id,flow_id,flow_draft_id,compiled_plan_id,created_by,run_mode,status) select gen_random_uuid(),f.application_id,f.scope_id,f.id,d.id,p.id,f.created_by,'debug_flow_run',case when n=1 then 'running' else 'succeeded' end from flows f join flow_drafts d on d.flow_id=f.id join flow_compiled_plans p on p.flow_draft_id=d.id cross join generate_series(1,$2::int) n where f.application_id=$1";
const CONVERSATIONS: &str = "insert into application_conversations(id,scope_id,application_id,external_conversation_id) select gen_random_uuid(),scope_id,id,gen_random_uuid()::text from applications cross join generate_series(1,$2::int) where id=$1";
const IMPORTS: &str = "insert into application_run_log_tasks(id,application_id,scope_id,member_run_ids,run_mode,status,outcome,title,call_kind,started_at,created_at,updated_at,source_kind) select gen_random_uuid(),id,scope_id,'{}','imported','running','in_progress','Fixture','collected',now(),now(),now(),'imported' from applications cross join generate_series(1,$2::int) where id=$1";
const CONTENTS: &str = "insert into runtime_canonical_contents(id,scope_id,application_id,content_hash,content,byte_size) select gen_random_uuid(),scope_id,id,'sha256:'||encode(sha256(convert_to(n::text,'UTF8')),'hex'),to_jsonb(n),length(n::text) from applications cross join generate_series(1,$2::int) n where id=$1";
const MAPPING: &str = "insert into application_api_mappings(id,application_id,scope_id,mapping_config,extension_slug,created_by,updated_by) select gen_random_uuid(),id,scope_id,'{}','fixture-delete',created_by,updated_by from applications where id=$1";
const EXTENSION: &str = "insert into workflow_extension_triggers(id,application_id,scope_id,subpath,http_method,response_mode,created_by,updated_by) select gen_random_uuid(),id,scope_id,'fixture-delete','POST','sync',created_by,updated_by from applications where id=$1";

async fn seed_rows(store: &PgControlPlaneStore, statement: &'static str, app: Uuid, n: i32) {
    assert_eq!(
        sqlx::query(statement)
            .bind(app)
            .bind(n)
            .execute(store.pool())
            .await
            .unwrap()
            .rows_affected(),
        n as u64
    );
}

pub(super) async fn seed_runs(
    store: &PgControlPlaneStore,
    workspace: Uuid,
    app: Uuid,
    user: Uuid,
    n: i32,
) -> Uuid {
    sqlx::query("with f as (insert into flows(id,application_id,scope_id,created_by,updated_by) values(gen_random_uuid(),$1,$2,$3,$3) returning id) insert into flow_drafts(id,flow_id,scope_id,schema_version,document,created_by,updated_by) select gen_random_uuid(),id,$2,'1','{}',$3,$3 from f").bind(app).bind(workspace).bind(user).execute(store.pool()).await.unwrap();
    sqlx::query("insert into flow_compiled_plans(id,flow_id,flow_draft_id,schema_version,document_updated_at,plan,scope_id,created_by,updated_by) select gen_random_uuid(),f.id,d.id,'1',now(),'{}',f.scope_id,f.created_by,f.updated_by from flows f join flow_drafts d on d.flow_id=f.id where f.application_id=$1").bind(app).execute(store.pool()).await.unwrap();
    seed_rows(store, RUNS, app, n).await;
    sqlx::query_scalar("select id from flow_runs where application_id=$1 limit 1")
        .bind(app)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

pub(super) async fn seed_dependencies(
    store: &PgControlPlaneStore,
    workspace: Uuid,
    app: Uuid,
    user: Uuid,
    run: Uuid,
) {
    sqlx::query("with c as (insert into assistant_conversations(conversation_id,scope_id,application_id,created_by,seed_legacy_flow_run_id) values(gen_random_uuid(),$1,$2,$3,$4) returning conversation_id) update flow_runs set assistant_conversation_id=c.conversation_id from c where id=$4").bind(workspace).bind(app).bind(user).bind(run).execute(store.pool()).await.unwrap();
    sqlx::query("insert into runtime_credit_ledger(id,transaction_id,workspace_id,user_id,application_id,flow_run_id,transaction_type,amount,credit_unit,reason,idempotency_key,status) values(gen_random_uuid(),gen_random_uuid(),$1,$2,$3,$4,'charge',1,'USD','history','deletion-fixture','settled')").bind(workspace).bind(user).bind(app).bind(run).execute(store.pool()).await.unwrap();
    for stmt in [MAPPING,EXTENSION,"insert into workflow_schedule_triggers(id,application_id,scope_id,enabled,cron,timezone,created_by,updated_by) select gen_random_uuid(),id,scope_id,true,'0 * * * *','UTC',created_by,updated_by from applications where id=$1"] {
        sqlx::query(stmt).bind(app).execute(store.pool()).await.unwrap();
    }
    seed_rows(store, CONVERSATIONS, app, 3).await;
    seed_rows(store, IMPORTS, app, 1).await;
}

async fn state(store: &PgControlPlaneStore, app: Uuid) -> Option<(String, i64, i64)> {
    sqlx::query_as("select lifecycle_state,deletion_total_units,deletion_completed_units from applications where id=$1").bind(app).fetch_optional(store.pool()).await.unwrap()
}

async fn assert_public_reads_and_binding_hidden(store: &PgControlPlaneStore, app: Uuid, run: Uuid) {
    use control_plane_contracts::{
        application_public_runtime::{
            ApplicationPublicConversationRepository, BindApplicationPublicConversationInput,
        },
        ports::OrchestrationRuntimeRepository,
    };
    assert!(
        OrchestrationRuntimeRepository::get_flow_run_metadata(store, app, run)
            .await
            .unwrap()
            .is_none()
    );
    let input = BindApplicationPublicConversationInput {
        application_id: app,
        api_key_id: Uuid::now_v7(),
        external_user: "frozen".into(),
        external_conversation_id: "late".into(),
    };
    let error = store
        .bind_application_public_conversation(&input)
        .await
        .unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<control_plane_contracts::ControlPlaneContractError>(),
            Some(control_plane_contracts::ControlPlaneContractError::NotFound("application"))
        ),
        "{error}"
    );
    assert!(!sqlx::query_scalar::<_,bool>("select exists(select from application_public_conversations where application_id=$1 and api_key_id=$2)").bind(app).bind(input.api_key_id).fetch_one(store.pool()).await.unwrap());
}

pub(super) async fn assert_lifecycle(
    store: &PgControlPlaneStore,
    cmd: &DeleteApplicationInput,
    other: Uuid,
    run: Uuid,
) {
    let (w, a) = (cmd.workspace_id, cmd.application_id);
    assert_public_reads_and_binding_hidden(store, a, run).await;
    let total = 7; // 1 run + 1 import + 3 conversations + 2 contents.
    assert_eq!(state(store, a).await, Some(("deleting".into(), total, 0)));
    assert!(ApplicationRepository::get_application(store, w, a)
        .await
        .unwrap()
        .is_none());
    let visible = store
        .list_applications(
            w,
            cmd.actor_user_id,
            domain::ApplicationVisibilityPlan::all(),
        )
        .await
        .unwrap();
    assert_eq!(
        visible.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec![other]
    );
    assert!(ApplicationRepository::delete_application(store, cmd)
        .await
        .is_err());
    assert_eq!(
        sqlx::query_scalar::<_, String>("select status from flow_runs where id=$1")
            .bind(run)
            .fetch_one(store.pool())
            .await
            .unwrap(),
        "cancelled"
    );
    for table in [
        "workflow_schedule_triggers",
        "application_tag_bindings",
        "workflow_extension_triggers",
        "application_api_mappings",
    ] {
        assert!(
            !sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
                "select exists(select from {table} where application_id=$1)"
            )))
            .bind(a)
            .fetch_one(store.pool())
            .await
            .unwrap(),
            "{table}"
        );
    }
    for stmt in [MAPPING, EXTENSION] {
        sqlx::query(stmt)
            .bind(other)
            .execute(store.pool())
            .await
            .unwrap();
    }
    for stmt in [RUNS, IMPORTS, CONVERSATIONS, CONTENTS] {
        let err = sqlx::query(stmt)
            .bind(a)
            .bind(1i32)
            .execute(store.pool())
            .await
            .unwrap_err();
        assert_eq!(
            err.as_database_error().and_then(|e| e.code()).as_deref(),
            Some("23503"),
            "{err}"
        );
    }
    assert!(store
        .set_application_deletion_paused(Uuid::now_v7(), a, true)
        .await
        .is_err());
    assert!(store
        .set_application_deletion_paused(w, other, true)
        .await
        .is_err());
    // Stall an actual batch after it owns the application, then queue stop on
    // its row lock. Observe PostgreSQL's wait graph, not scheduling delays.
    let mut blocker = store.pool().begin().await.unwrap();
    let holder: i32 =
        sqlx::query_scalar("select pg_backend_pid() from flow_runs where id=$1 for update")
            .bind(run)
            .fetch_one(&mut *blocker)
            .await
            .unwrap();
    let sweeper = store.clone();
    let batch = tokio::spawn(async move { sweeper.sweep_application_deletion_batch(1).await });
    async fn waiter(store: &PgControlPlaneStore, holder: i32) -> i32 {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                if let Some(pid) = sqlx::query_scalar("select pid from pg_stat_activity where datname=current_database() and $1=any(pg_blocking_pids(pid))").bind(holder).fetch_optional(store.pool()).await.unwrap() { return pid; }
                tokio::task::yield_now().await;
            }
        }).await.expect("a competing transaction must wait on its predecessor")
    }
    let batch_pid = waiter(store, holder).await;
    let control = store.clone();
    let stop =
        tokio::spawn(async move { control.set_application_deletion_paused(w, a, true).await });
    waiter(store, batch_pid).await;
    blocker.commit().await.unwrap();
    assert!(batch.await.unwrap().unwrap());
    let (phase, units, mut done) = stop.await.unwrap().unwrap();
    assert_eq!((phase.as_str(), units), ("delete_paused", total));
    assert!(done > 0 && done < total);
    assert_eq!(
        store
            .set_application_deletion_paused(w, a, true)
            .await
            .unwrap(),
        (phase, total, done)
    );
    assert_public_reads_and_binding_hidden(store, a, run).await;
    use control_plane_contracts::ports::{
        ApplicationManagementQuery, ApplicationManagementRepository,
        ApplicationManagementSortDirection, ApplicationManagementSortField,
    };
    let management = store
        .list_application_management(
            w,
            cmd.actor_user_id,
            domain::ApplicationVisibilityPlan::all(),
            &ApplicationManagementQuery {
                filter: domain::ResourceFilterExpr::All(vec![]),
                sort_field: ApplicationManagementSortField::Name,
                sort_direction: ApplicationManagementSortDirection::Asc,
                page: 1,
                page_size: 2,
            },
        )
        .await
        .unwrap();
    let paused = management.items.iter().find(|i| i.id == a).unwrap();
    assert_eq!(
        (
            paused.lifecycle_state.as_str(),
            paused.deletion_total_units,
            paused.deletion_completed_units
        ),
        ("delete_paused", total, done)
    );
    assert!(!store.sweep_application_deletion_batch(1).await.unwrap());
    assert_eq!(
        state(store, a).await,
        Some(("delete_paused".into(), total, done))
    );
    assert!(ApplicationRepository::get_application(store, w, a)
        .await
        .unwrap()
        .is_none());
    for _ in 0..2 {
        assert_eq!(
            store
                .set_application_deletion_paused(w, a, false)
                .await
                .unwrap(),
            ("deleting".into(), total, done)
        );
    }
    for _ in 0..32 {
        if !store.sweep_application_deletion_batch(1).await.unwrap() {
            break;
        }
        if let Some((_, t, d)) = state(store, a).await {
            assert!(t == total && d >= done && d <= total);
            done = d;
        }
    }
    assert!(state(store, a).await.is_none());
    assert!(ApplicationRepository::get_application(store, w, other)
        .await
        .unwrap()
        .is_some());
    assert!(sqlx::query_scalar::<_,bool>("select exists(select from runtime_credit_ledger where idempotency_key='deletion-fixture' and amount=1 and status='settled' and flow_run_id=$1)").bind(run).fetch_one(store.pool()).await.unwrap());
}

#[tokio::test]
async fn delete_application_without_history_finishes_in_request() {
    let store = PgControlPlaneStore::new(isolated_database().await.connect().await.unwrap());
    run_migrations(store.pool()).await.unwrap();
    let workspace_id = seed_workspace(&store, "Empty delete").await;
    let actor_user_id = seed_user(&store, workspace_id, "empty").await;
    let application_id = seed_release_application(&store, workspace_id, actor_user_id, "Empty")
        .await
        .id;
    store
        .delete_application(&DeleteApplicationInput {
            workspace_id,
            application_id,
            actor_user_id,
        })
        .await
        .unwrap();
    assert!(state(&store, application_id).await.is_none());
    assert!(!store.sweep_application_deletion_batch(16).await.unwrap());
}

#[tokio::test]
#[ignore = "large dedicated PostgreSQL fixture: run explicitly with --ignored --nocapture"]
async fn delete_application_scale_448k_background_messages() {
    let store = PgControlPlaneStore::new(isolated_database().await.connect().await.unwrap());
    run_migrations(store.pool()).await.unwrap();
    let w = seed_workspace(&store, "Scale delete").await;
    let u = seed_user(&store, w, "scale").await;
    let a = seed_release_application(&store, w, u, "Target").await.id;
    let bg = seed_release_application(&store, w, u, "Background")
        .await
        .id;
    seed_runs(&store, w, a, u, 1322).await;
    seed_rows(&store, CONVERSATIONS, a, 1439).await;
    seed_rows(&store, CONTENTS, a, 2339).await;
    // Build a chain of parent/child references without relying on heap ordering.
    let edges=sqlx::query("with nodes as (select id,lead(id) over(order by id) child from runtime_canonical_contents where application_id=$1) insert into runtime_canonical_content_edges(parent_content_id,child_content_id) select id,child from nodes where child is not null order by id limit 2240").bind(a).execute(store.pool()).await.unwrap();
    assert_eq!(edges.rows_affected(), 2240);
    let bg_run = seed_runs(&store, w, bg, u, 1).await;
    seed_rows(&store, CONVERSATIONS, bg, 1).await;
    let messages=sqlx::query("insert into application_run_conversation_message_items(id,scope_id,application_id,flow_run_id,log_conversation_id,display_sequence,source_kind,role,content,can_open_detail,is_current,status,started_at) select gen_random_uuid(),c.scope_id,c.application_id,$2,c.id,n,'current_run','user','background',false,true,'succeeded',now() from application_conversations c cross join generate_series(1,448000) n where c.application_id=$1").bind(bg).bind(bg_run).execute(store.pool()).await.unwrap();
    assert_eq!(messages.rows_affected(), 448000);
    for table in [
        "flow_runs",
        "application_conversations",
        "runtime_canonical_contents",
        "runtime_canonical_content_edges",
        "application_run_conversation_message_items",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!("analyze {table}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    let start = Instant::now();
    store
        .delete_application(&DeleteApplicationInput {
            actor_user_id: u,
            workspace_id: w,
            application_id: a,
        })
        .await
        .unwrap();
    let logical = start.elapsed();
    eprintln!("logical_delete_us={}", logical.as_micros());
    assert_eq!(state(&store, a).await, Some(("deleting".into(), 5100, 0)));
    let start = Instant::now();
    let mut batches = 0;
    let mut b = 16;
    while state(&store, a).await.is_some() {
        let t = Instant::now();
        assert!(store.sweep_application_deletion_batch(b).await.unwrap());
        let elapsed = t.elapsed();
        batches += 1;
        eprintln!(
            "batch={batches} rows_limit={b} elapsed_us={}",
            elapsed.as_micros()
        );
        if elapsed < std::time::Duration::from_millis(75) {
            b = (b * 3 / 2).min(1000);
        } else if elapsed > std::time::Duration::from_millis(225) {
            b = (b / 2).max(16);
        }
        assert!(batches <= 7400, "sweeper did not converge");
    }
    eprintln!(
        "sweep_batches={batches} sweep_total_us={}",
        start.elapsed().as_micros()
    );
    assert_eq!(sqlx::query_scalar::<_,i64>("select count(*) from application_run_conversation_message_items where application_id=$1 and flow_run_id=$2").bind(bg).bind(bg_run).fetch_one(store.pool()).await.unwrap(),448000);
    assert!(
        logical < std::time::Duration::from_millis(50),
        "logical delete: {logical:?}"
    );
}
