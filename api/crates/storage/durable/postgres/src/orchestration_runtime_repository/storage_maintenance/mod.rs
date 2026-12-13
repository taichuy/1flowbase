//! Explicit retained-data maintenance and reentry repair for physical sealing.
#[cfg(any(test, feature = "storage-maintenance"))]
use super::*;
#[cfg(any(test, feature = "storage-maintenance"))]
mod drain;
#[cfg(any(test, feature = "storage-maintenance"))]
mod historical;
pub(super) const RECLAIM_CONTENTS: &str = concat!(
    "delete from runtime_canonical_contents c where c.application_id=$1 and c.id=any($2) ",
    include_str!("without_content_owners.sql")
);

// Shared by the discovery query and the parent-row lock recheck.
#[cfg(any(test, feature = "storage-maintenance"))]
const IDLE_TERMINAL: &str = "f.status in ('succeeded','failed','cancelled','incomplete') and not exists (select 1 from flow_run_resume_claims l where l.flow_run_id=f.id and l.status='processing' and l.lease_expires_at>clock_timestamp())";

#[cfg(any(test, feature = "storage-maintenance"))]
#[derive(Debug, Default, serde::Serialize)]
pub struct RuntimeStorageCompactionReceipt {
    pub orphan_contents_removed: u64,
    pub checkpoints_removed: u64,
    pub inbox_payloads_removed: u64,
    pub merkle_fields: u64,
    pub requested_runs: usize,
    pub native_snapshot_events: u64,
    pub raw_archive_parts: u64,
    pub raw_archive_parts_sealed: u64,
    pub compact_directory_records: u64,
}

#[cfg(any(test, feature = "storage-maintenance"))]
impl PgControlPlaneStore {
    /// Compact only the caller's explicit run allowlist. Each immutable part/value
    /// is verified and committed independently; rerunning resumes retained data.
    /// batch_size bounds maintenance transactions, never accepted client content.
    pub async fn compact_retained_runtime_storage(
        &self,
        flow_run_ids: &[Uuid],
        batch_size: i64,
    ) -> Result<RuntimeStorageCompactionReceipt> {
        self.compact_retained_runtime_storage_with_progress(flow_run_ids, batch_size, |_| {})
            .await
    }

    /// Observe cumulative receipts after each run returns successfully.
    pub async fn compact_retained_runtime_storage_with_progress(
        &self,
        flow_run_ids: &[Uuid],
        batch_size: i64,
        mut progress: impl FnMut(&RuntimeStorageCompactionReceipt),
    ) -> Result<RuntimeStorageCompactionReceipt> {
        anyhow::ensure!(batch_size > 0, "maintenance batch size must be positive");
        let mut receipt = RuntimeStorageCompactionReceipt::default();
        for flow in flow_run_ids {
            self.compact_run_with_retry(*flow, batch_size, false, &mut receipt)
                .await?;
            progress(&receipt);
        }
        Ok(receipt)
    }

    pub async fn compact_terminal_runtime_storage(
        &self,
        application: Option<Uuid>,
        batch_size: i64,
    ) -> Result<RuntimeStorageCompactionReceipt> {
        self.compact_terminal_runtime_storage_with_progress(application, batch_size, |_| {})
            .await
    }

    /// Observe cumulative receipts after each run returns successfully.
    pub async fn compact_terminal_runtime_storage_with_progress(
        &self,
        application: Option<Uuid>,
        batch_size: i64,
        mut progress: impl FnMut(&RuntimeStorageCompactionReceipt),
    ) -> Result<RuntimeStorageCompactionReceipt> {
        anyhow::ensure!(batch_size > 0, "maintenance batch size must be positive");
        let mut receipt = RuntimeStorageCompactionReceipt::default();
        let mut cursor = None::<Uuid>;
        let query = format!(
            "select f.id from flow_runs f where {IDLE_TERMINAL} and ($1::uuid is null or f.application_id=$1) and ($2::uuid is null or f.id>$2) order by f.id limit $3"
        );
        loop {
            let runs: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(query.as_str()))
                .bind(application)
                .bind(cursor)
                .bind(batch_size)
                .fetch_all(self.pool())
                .await?;
            if runs.is_empty() {
                break;
            }
            for run in runs {
                cursor = Some(run);
                self.compact_run_with_retry(run, batch_size, true, &mut receipt)
                    .await?;
                progress(&receipt);
            }
        }
        Ok(receipt)
    }

    async fn compact_run_with_retry(
        &self,
        run: Uuid,
        batch_size: i64,
        scan: bool,
        receipt: &mut RuntimeStorageCompactionReceipt,
    ) -> Result<()> {
        // PostgreSQL aborts the deadlock victim's transaction. Earlier committed
        // batches are safe to keep; reenter the same run using its normal filters.
        for backoff_ms in [200, 400, 800, 1600, 3200] {
            match self.compact_run(run, batch_size, scan, receipt).await {
                Err(ref error) if is_deadlock(error) => {
                    eprintln!(
                        "[压缩] PostgreSQL 死锁 (40P01)，{backoff_ms} ms 后重试当前运行 {run}"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
                }
                result => return result,
            }
        }
        self.compact_run(run, batch_size, scan, receipt).await
    }

    async fn compact_run(
        &self,
        run: Uuid,
        batch_size: i64,
        scan: bool,
        receipt: &mut RuntimeStorageCompactionReceipt,
    ) -> Result<()> {
        let flow = &run;
        let idle_run = scan.then_some(run);
        let eligible = self
            .compact_historical_fields(run, batch_size, receipt)
            .await?;
        if scan && !eligible {
            return Ok(());
        }
        let exists: bool = sqlx::query_scalar("select exists(select 1 from flow_runs where id=$1)")
            .bind(flow)
            .fetch_one(self.pool())
            .await?;
        anyhow::ensure!(exists, "maintenance run unavailable: {flow}");
        loop {
            let moved = self
                .compact_client_trajectory_directories_guarded(
                    std::slice::from_ref(flow),
                    batch_size,
                    idle_run,
                )
                .await?;
            receipt.compact_directory_records += moved;
            if moved == 0 {
                break;
            }
        }
        let mut cursor: Option<Uuid> = None;
        loop {
            let ids:Vec<Uuid>=sqlx::query_scalar("select id from runtime_events where flow_run_id=$1 and event_type='provider_semantic_step' and payload->>'source'='ai_native' and payload->>'kind'='model_call' and observation_body_manifest_id is null and ($2::uuid is null or id>$2) order by id limit $3")
                    .bind(flow).bind(cursor).bind(batch_size).fetch_all(self.pool()).await?;
            if ids.is_empty() {
                break;
            }
            cursor = ids.last().copied();
            for id in ids {
                receipt.native_snapshot_events += u64::from(
                    self.migrate_native_snapshot_event_guarded(id, *flow, idle_run)
                        .await?,
                );
            }
        }
        let mut after = None::<Uuid>;
        loop {
            let requests:Vec<Uuid>=sqlx::query_scalar("select h.request_id from client_trajectory_archive_heads h join client_trajectory_captures c on c.request_id=h.request_id and c.flow_run_id=h.flow_run_id where h.flow_run_id=$1 and ($2::uuid is null or h.request_id>$2) order by h.request_id limit $3")
                .bind(flow).bind(after).bind(batch_size).fetch_all(self.pool()).await?;
            if requests.is_empty() {
                break;
            }
            after = requests.last().copied();
            for request in requests {
                receipt.raw_archive_parts += self
                    .migrate_client_trajectory_archive_parts_guarded(*flow, request, idle_run)
                    .await?;
                receipt.raw_archive_parts_sealed += self
                    .seal_and_publish_client_archive_guarded(request, idle_run)
                    .await?;
            }
        }
        receipt.requested_runs += 1;
        Ok(())
    }
}

#[cfg(any(test, feature = "storage-maintenance"))]
fn is_deadlock(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref::<sqlx::Error>(), Some(sqlx::Error::Database(db)) if db.code().as_deref() == Some("40P01"))
}
