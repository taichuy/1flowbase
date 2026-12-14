use anyhow::{Context, Result};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{ControlPlaneError, DeleteApplicationInput, PgControlPlaneStore};

pub(super) async fn request(
    store: &PgControlPlaneStore,
    input: &DeleteApplicationInput,
) -> Result<()> {
    let app = input.application_id;
    let mut tx = store.pool().begin().await?;
    sqlx::query("select id from applications where id=$1 and workspace_id=$2 and lifecycle_state='active' for update")
        .bind(app).bind(input.workspace_id).fetch_optional(&mut *tx).await?
        .ok_or(ControlPlaneError::NotFound("application"))?;

    // Independent entry points are detached in one round trip. Count history in
    // the following statement, after any referential actions have completed.
    sqlx::query("with
        schedules as (delete from workflow_schedule_triggers where application_id=$1),
        events as (delete from workflow_event_triggers where application_id=$1),
        extensions as (delete from workflow_extension_triggers where application_id=$1),
        mappings as (delete from application_api_mappings where application_id=$1),
        publications as (update application_publication_versions set extension_slug=null
                         where application_id=$1 and extension_slug is not null),
        keys as (delete from api_keys where application_id=$1),
        tags as (delete from application_tag_bindings where application_id=$1),
        scopes as (delete from role_application_scope_items where application_id=$1)
        update flow_runs set status='cancelled', finished_at=now(), updated_at=now()
        where application_id=$1 and status in ('queued','running','waiting_callback','waiting_human','paused')")
        .bind(app).execute(&mut *tx).await?;
    let total: i64 = sqlx::query_scalar("select
        (select count(*) from flow_runs where application_id=$1) +
        (select count(*) from application_run_log_tasks where application_id=$1 and source_kind='imported') +
        (select count(*) from application_conversations where application_id=$1) +
        (select count(*) from runtime_canonical_contents where application_id=$1)")
        .bind(app).fetch_one(&mut *tx).await?;
    if total == 0 {
        // Uncounted snapshot manifests may exist without a run. Release their item
        // references before the application's item cascade (otherwise FK heap order matters).
        purge_context(&mut tx, app).await?;
        sqlx::query("delete from runtime_native_snapshot_manifests where application_id=$1")
            .bind(app)
            .execute(&mut *tx)
            .await?;
        sqlx::query("delete from applications where id=$1")
            .bind(app)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("update applications set lifecycle_state='deleting', api_enabled=false,
            deletion_requested_at=now(), deletion_total_units=$2, deletion_completed_units=0 where id=$1")
            .bind(app).bind(total).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    if total > 0 {
        store.application_deletion_wake.notify_one();
    }
    Ok(())
}

impl PgControlPlaneStore {
    pub async fn set_application_deletion_paused(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        paused: bool,
    ) -> Result<(String, i64, i64)> {
        // A single auto-committed UPDATE serializes against the sweeper's row lock.
        let state = if paused { "delete_paused" } else { "deleting" };
        let row = sqlx::query_as("update applications set lifecycle_state=$3 where id=$1 and workspace_id=$2
            and lifecycle_state in ('deleting','delete_paused') returning lifecycle_state,deletion_total_units,deletion_completed_units")
            .bind(application_id).bind(workspace_id).bind(state).fetch_optional(self.pool()).await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        if !paused {
            self.application_deletion_wake.notify_one();
        }
        Ok(row)
    }

    pub async fn sweep_application_deletion_batch(&self, batch_size: i64) -> Result<bool> {
        anyhow::ensure!(
            batch_size > 0,
            "application deletion batch must be nonempty"
        );
        let mut tx = self.pool().begin().await?;
        let Some(app) = sqlx::query_scalar::<_, Uuid>(
            "select id from applications where lifecycle_state='deleting'
            order by deletion_requested_at,id limit 1 for no key update skip locked",
        )
        .fetch_optional(&mut *tx)
        .await?
        else {
            return Ok(false);
        };
        async {
            let locked: bool = sqlx::query_scalar("select pg_try_advisory_xact_lock(hashtextextended('application-purge:' || $1::uuid::text,0))")
                .bind(app).fetch_one(&mut *tx).await?;
            if !locked { return Ok(false); }
            purge_context(&mut tx, app).await?;
            match sweep_layer(&mut tx, app, batch_size).await? {
                Some(0) => (), // auxiliary work is not in the progress denominator
                Some(n) => { sqlx::query("update applications set deletion_completed_units=least(deletion_total_units,deletion_completed_units+$2)
                    where id=$1 and lifecycle_state='deleting'").bind(app).bind(n).execute(&mut *tx).await?; }
                None => { sqlx::query("delete from applications where id=$1 and lifecycle_state='deleting'")
                    .bind(app).execute(&mut *tx).await?; }
            }
            tx.commit().await?;
            Ok::<_,anyhow::Error>(true)
        }.await.with_context(|| format!("application deletion batch application_id={app}"))
    }
}

async fn purge_context(tx: &mut Transaction<'_, Postgres>, app: Uuid) -> Result<()> {
    sqlx::query("select set_config('oneflowbase.purging_application_id',$1::uuid::text,true)")
        .bind(app)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// PostgreSQL has no DELETE LIMIT. TIDs are statement-local, never saved as a workset.
macro_rules! delete_owned_batch {
    ($table:literal, $condition:literal) => {
        concat!(
            "delete from ",
            $table,
            " where ctid = any(array(select ctid from ",
            $table,
            " where application_id=$1 ",
            $condition,
            " limit $2))"
        )
    };
}

async fn sweep_layer(
    tx: &mut Transaction<'_, Postgres>,
    app: Uuid,
    limit: i64,
) -> Result<Option<i64>> {
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "select id from flow_runs where application_id=$1 order by id limit $2 for update",
    )
    .bind(app)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?;
    if !runs.is_empty() {
        // Break only the seed links needed for this batch, not every conversation.
        sqlx::query("update assistant_conversations set seed_legacy_flow_run_id=null where application_id=$1 and seed_legacy_flow_run_id=any($2)")
            .bind(app).bind(&runs).execute(&mut **tx).await?;
        for sql in [
            "delete from runtime_invocation_context_bindings where flow_run_id=any($1)",
            "delete from flow_run_recovery_history where flow_run_id=any($1)",
            "delete from runtime_legacy_shadow_rows where flow_run_id=any($1)",
            "delete from runtime_context_projections where flow_run_id=any($1)",
        ] {
            sqlx::query(sql).bind(&runs).execute(&mut **tx).await?;
        }
        // A span parent may be in a different application. Serialize with FK
        // inserts before detaching surviving descendants of the batch.
        sqlx::query(
            "select id from runtime_spans where flow_run_id=any($1) order by id for update",
        )
        .bind(&runs)
        .execute(&mut **tx)
        .await?;
        sqlx::query("update runtime_spans set parent_span_id=null where not(flow_run_id=any($1)) and parent_span_id in
            (select id from runtime_spans where flow_run_id=any($1))").bind(&runs).execute(&mut **tx).await?;
        // Request logs have no run FK. Financial ledger rows intentionally retain run UUIDs.
        sqlx::query("delete from model_provider_request_logs where scope_id=(select scope_id from applications where id=$1) and (application_id=$1 or application_id is null) and flow_run_id=any($2)")
            .bind(app).bind(&runs).execute(&mut **tx).await?;
        let n = sqlx::query("delete from flow_runs where application_id=$1 and id=any($2)")
            .bind(app)
            .bind(&runs)
            .execute(&mut **tx)
            .await?
            .rows_affected();
        return Ok(Some(n as i64));
    }
    for (sql, counted) in [
        (delete_owned_batch!("application_run_log_tasks", "and source_kind='imported'"), true),
        (delete_owned_batch!("runtime_native_snapshot_manifests", ""), false),
        (delete_owned_batch!("runtime_native_snapshot_items", ""), false),
        (delete_owned_batch!("application_conversations", ""), true),
        (delete_owned_batch!("assistant_conversations", ""), false),
        (delete_owned_batch!("runtime_internal_compaction_heads", ""), false),
        (delete_owned_batch!("runtime_internal_compaction_contents", ""), false),
        ("delete from runtime_canonical_content_edges where ctid = any(array
            (select e.ctid from runtime_canonical_contents p join runtime_canonical_content_edges e on e.parent_content_id=p.id
             where p.application_id=$1 limit $2))", false),
        (delete_owned_batch!("runtime_canonical_contents", ""), true),
    ] {
        let n = sqlx::query(sql).bind(app).bind(limit).execute(&mut **tx).await?.rows_affected();
        if n != 0 {return Ok(Some(if counted { n as i64 } else { 0 }));}
    }
    Ok(None)
}
