//! Terminal work is discovered from durable rows; no in-process queue, and
//! no lost wakeup between publishing a directory and a late wire append.
use super::*;

// Separate sparse unpacked captures (including ones with no wire parts) from
// remaining parts. A crash can leave packed directories with unpublished parts.
// Legacy v0 has its own explicit migration and may still be a live SQL source.
const PENDING: &str = r#"
    select c.flow_run_id,c.request_id from client_trajectory_captures c
    where c.record_id is null and c.status in ('complete','incomplete') and not c.directory_packed
    union all
    select c.flow_run_id,c.request_id from (
        select distinct request_id from client_trajectory_archive_parts where codec_version in (1,2,3,5)
    ) p join client_trajectory_captures c using(request_id)
    join client_trajectory_archive_heads h using(request_id,flow_run_id)
    where c.record_id is null and c.status in ('complete','incomplete') and c.directory_packed
"#;

impl PgControlPlaneStore {
    /// One maintenance reader, keyset paged. Revalidate status and lease in
    /// every write transaction, not just at discovery. Late work is picked up
    /// by the next pass even when its UUID is below the current cursor.
    pub async fn pending_client_archives(
        &self,
        application: Option<Uuid>,
        after: Option<(Uuid, Uuid)>,
        batch: i64,
    ) -> Result<Vec<(Uuid, Uuid)>> {
        anyhow::ensure!(batch > 0, "positive archive batch required");
        let sql = format!("select q.flow_run_id,q.request_id from ({PENDING}) q join flow_runs f on f.id=q.flow_run_id
            where {IDLE_TERMINAL} and ($1::uuid is null or f.application_id=$1)
            and ($2::uuid is null or (q.flow_run_id,q.request_id)>($2,$3))
            order by q.flow_run_id,q.request_id limit $4");
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(application)
            .bind(after.map(|p| p.0))
            .bind(after.map(|p| p.1))
            .bind(batch)
            .fetch_all(self.pool())
            .await?)
    }

    /// Report eligible captures and staged wire bytes, not projected savings.
    pub async fn client_archive_backlog(
        &self,
        application: Option<Uuid>,
    ) -> Result<(i64, i64, Option<i64>)> {
        let sql=format!("select count(distinct q.request_id),coalesce(sum(octet_length(p.bytes)),0)::bigint,
            extract(epoch from current_timestamp-min(f.finished_at))::bigint
            from ({PENDING}) q join flow_runs f on f.id=q.flow_run_id
            left join client_trajectory_archive_parts p on p.request_id=q.request_id and p.codec_version in (1,2,3,5)
            where {IDLE_TERMINAL} and ($1::uuid is null or f.application_id=$1)");
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(application)
            .fetch_one(self.pool())
            .await?)
    }

    pub async fn drain_client_archive(&self, run: Uuid, request: Uuid) -> Result<u64> {
        self.seal_and_publish_client_archive_guarded(request, Some(run))
            .await
    }

    /// Explicit run selector only. Shared descendants keep the same identity,
    /// hash and edges. Never claim the same shared value twice on re-entry.
    pub async fn compact_idle_merkle_metadata(&self, run: Uuid, batch: i64) -> Result<u64> {
        anyhow::ensure!(batch > 0, "positive metadata batch required");
        let mut after = None::<Uuid>;
        let mut changed = 0;
        loop {
            let Some(mut tx) = self.retained_batch(Some(run)).await? else {
                break;
            };
            let (scope, app): (Uuid, Uuid) =
                sqlx::query_as("select scope_id,application_id from flow_runs where id=$1")
                    .bind(run)
                    .fetch_one(&mut *tx)
                    .await?;
            let ids:Vec<Uuid>=sqlx::query_scalar("select c.id from runtime_run_merkle_contents($1) r(id)
                 join runtime_canonical_contents c on c.id=r.id where c.scope_id=$2 and c.application_id=$3
                 and c.raw_json_payloads#>'{content,v}'='1'::jsonb and ($4::uuid is null or c.id>$4)
                 order by c.id limit $5")
                .bind(run).bind(scope).bind(app).bind(after).bind(batch).fetch_all(&mut *tx).await?;
            if ids.is_empty() {
                break;
            }
            after = ids.last().copied();
            for id in ids {
                changed += u64::from(
                    sqlx::query_scalar::<_, bool>(
                        "select runtime_recode_merkle_metadata($1,$2,$3)",
                    )
                    .bind(id)
                    .bind(scope)
                    .bind(app)
                    .fetch_one(&mut *tx)
                    .await?,
                );
            }
            tx.commit().await?;
        }
        Ok(changed)
    }
}
