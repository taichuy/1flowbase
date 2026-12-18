use super::super::billing::{
    BillingPricingCatalogSyncResponse as Summary, PricingSyncQuery, PricingSyncStatus, SyncAction,
    SyncPhase as Phase,
};
use super::*;
use crate::model_pricing_catalog::observe_pricing_downloads;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::sync::Notify;

// Keep only one page in memory and don't hold a DB connection while waiting on HTTP.
// The OS removes this private spool even when the worker is cancelled.
fn page_spool() -> std::io::Result<tokio::fs::File> {
    let path = std::env::temp_dir().join(format!("pricing-{}", Uuid::now_v7()));
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x04000000); // FILE_FLAG_DELETE_ON_CLOSE
    }
    let file = options.open(&path)?;
    #[cfg(not(windows))]
    std::fs::remove_file(path)?;
    Ok(tokio::fs::File::from_std(file))
}

type Owner = (Uuid, Uuid);
type PricingSyncJobs = BTreeMap<Uuid, (Owner, Arc<Job>)>;
#[derive(Default, Clone)]
pub(super) struct Registry(Arc<Mutex<PricingSyncJobs>>);
struct Job {
    status: Mutex<PricingSyncStatus>,
    cancel: Notify,
}
impl Job {
    fn new() -> Self {
        Self {
            status: Mutex::new(PricingSyncStatus {
                job_id: Uuid::now_v7(),
                phase: Phase::Index,
                completed_pages: 0,
                total_pages: 0,
                downloaded: 0,
                unchanged: 0,
                retry: None,
                error: None,
                summary: None,
            }),
            cancel: Notify::new(),
        }
    }
    fn status(&self) -> std::sync::MutexGuard<'_, PricingSyncStatus> {
        self.status.lock().expect("pricing job")
    }
    fn cancel(&self) {
        let mut s = self.status();
        if matches!(s.phase, Phase::Index | Phase::Downloading) {
            s.phase = Phase::Cancelling;
            self.cancel.notify_one();
        }
    }
    fn complete(&self, result: Result<Summary, ApiError>) {
        let mut s = self.status();
        if s.phase == Phase::Cancelling {
            s.phase = Phase::Cancelled;
            s.retry = None;
            return;
        }
        match result {
            Ok(summary) => {
                s.summary = Some(summary);
                s.phase = Phase::Completed;
                s.retry = None;
            }
            Err(error) => {
                s.error = Some(
                    if s.summary.is_some() {
                        "cache"
                    } else if error.0.is::<reqwest::Error>() {
                        "network"
                    } else if let Some(ControlPlaneError::Conflict(key)) =
                        error.0.downcast_ref::<ControlPlaneError>()
                    {
                        if key.contains("catalog") {
                            "invalid"
                        } else {
                            "conflict"
                        }
                    } else if error.0.is::<serde_json::Error>()
                        || matches!(
                            error.0.downcast_ref::<ControlPlaneError>(),
                            Some(ControlPlaneError::InvalidInput(_))
                        )
                    {
                        "invalid"
                    } else {
                        "internal"
                    }
                    .into(),
                );
                s.phase = Phase::Failed;
            }
        }
    }
}
impl BillingAdapter {
    pub(super) async fn sync_command(
        &self,
        workspace: Uuid,
        user: Uuid,
        query: PricingSyncQuery,
    ) -> Result<Value, ApiError> {
        let owner = (workspace, user);
        match (query.action, query.job_id) {
            (None, None) => Ok(serde_json::to_value(
                self.run_sync(owner, Arc::new(Job::new())).await?,
            )?),
            (Some(SyncAction::Start), None) => {
                let mut jobs = self.1 .0.lock().expect("pricing jobs");
                for (key, job) in jobs.values() {
                    if *key == owner {
                        let status = job.status();
                        if !matches!(
                            status.phase,
                            Phase::Completed | Phase::Cancelled | Phase::Failed
                        ) {
                            return Ok(serde_json::to_value(&*status)?);
                        }
                    }
                }
                let job = Arc::new(Job::new());
                let initial = job.status().clone();
                let id = initial.job_id;
                jobs.insert(id, (owner, job.clone()));
                let adapter = self.clone();
                let registry = Arc::downgrade(&self.1 .0);
                tokio::spawn(async move {
                    let worker = job.clone();
                    let result = tokio::spawn(async move { adapter.run_sync(owner, worker).await })
                        .await
                        .unwrap_or_else(|error| Err(error.into()));
                    job.complete(result);
                    // Keep a small terminal snapshot for clients reconnecting after a dropped poll.
                    tokio::time::sleep(Duration::from_secs(300)).await;
                    if let Some(jobs) = registry.upgrade() {
                        jobs.lock().expect("pricing jobs").remove(&id);
                    }
                });
                Ok(serde_json::to_value(initial)?)
            }
            (Some(action @ (SyncAction::Status | SyncAction::Cancel)), Some(id)) => {
                let jobs = self.1 .0.lock().expect("pricing jobs");
                let (_, job) = jobs
                    .get(&id)
                    .filter(|(key, _)| *key == owner)
                    .ok_or(ControlPlaneError::NotFound("pricing_sync_job"))?;
                if matches!(action, SyncAction::Cancel) {
                    job.cancel();
                }
                let snapshot = job.status().clone();
                Ok(serde_json::to_value(snapshot)?)
            }
            _ => Err(ControlPlaneError::InvalidInput("pricing_sync_query").into()),
        }
    }

    async fn run_sync(&self, (workspace, user): Owner, job: Arc<Job>) -> Result<Summary, ApiError> {
        let observer = job.clone();
        let prepare =
            observe_pricing_downloads(move |event| observer.status().retry = Some(event), async {
                let (catalog, request) = self.open_pricing_catalog(workspace).await?;
                let staged: Result<_, ApiError> = async {
                    let installed = if catalog.native_only() {
                        self.0.store.installed_pricing_targets().await?
                    } else {
                        Default::default()
                    };
                    let (pages, unchanged) = catalog.sync_pages(&installed).await?;
                    {
                        let mut s = job.status();
                        if s.phase == Phase::Cancelling {
                            return Err(ControlPlaneError::Conflict("pricing_cancelled").into());
                        }
                        s.phase = Phase::Downloading;
                        s.total_pages = pages.len();
                        s.unchanged = unchanged;
                        s.retry = None;
                    }
                    let mut spool = page_spool()?;
                    for batch in pages.chunks(4) {
                        let mut requests = batch
                            .iter()
                            .map(|page| catalog.read_sync_page(page))
                            .collect::<futures_util::stream::FuturesUnordered<_>>();
                        use futures_util::StreamExt;
                        while let Some(page) = requests.next().await {
                            let rules = page?
                                .into_iter()
                                .map(|body| body_to_rule(body, user, None))
                                .collect::<Result<Vec<_>, _>>()?;
                            let mut encoded = serde_json::to_vec(&rules)?;
                            encoded.push(b'\n');
                            spool.write_all(&encoded).await?;
                            let mut s = job.status();
                            s.completed_pages += 1;
                            s.downloaded += rules.len();
                        }
                        job.status().retry = None;
                    }
                    spool.rewind().await?;
                    Ok((spool, unchanged, catalog.native_only()))
                }
                .await;
                request.finish(staged).await
            });
        let (spool, unchanged, native_only) = tokio::select! {
            biased;
            _=job.cancel.notified()=>return Err(ControlPlaneError::Conflict("pricing_cancelled").into()),
            result=prepare=>result?,
        };
        // Cancellation and the irreversible commit transition share one lock.
        {
            let mut s = job.status();
            if s.phase == Phase::Cancelling {
                return Err(ControlPlaneError::Conflict("pricing_cancelled").into());
            }
            s.phase = Phase::Committing;
        }
        let mut session = if native_only {
            self.0.store.begin_missing_pricing_sync().await?
        } else {
            self.0.store.begin_official_pricing_sync().await?
        };
        let mut pages = BufReader::new(spool).lines();
        while let Some(page) = pages.next_line().await? {
            let rules: Vec<PricingRule> = serde_json::from_str(&page)?;
            session.stage(&rules).await?;
        }
        let merged = session.finish().await?;
        let summary = Summary {
            inserted: merged.inserted,
            updated: merged.updated,
            unchanged: merged.unchanged + unchanged,
            retired: merged.retired,
        };
        job.status().summary = Some(summary.clone());
        self.0
            .cache_store
            .clear_cache_domain("model-pricing")
            .await?;
        Ok(summary)
    }
}
