//! Reclaim frozen applications without retaining jobs or a database connection while idle.
use control_plane::{
    lifecycle_outbox_dispatcher::IdleBackoff,
    system_recovery::{SystemMaintenance, SystemWriteOwner},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use storage_durable_postgres::MainDurableStore;

fn next_batch_size(size: i64, elapsed: Duration) -> i64 {
    if elapsed < Duration::from_millis(75) {
        (size * 3 / 2).min(1000)
    } else if elapsed > Duration::from_millis(225) {
        (size / 2).max(16)
    } else {
        size
    }
}

pub fn spawn(store: MainDurableStore, maintenance: Arc<SystemMaintenance>) {
    tokio::spawn(async move {
        let shutdown = crate::shutdown_signal();
        tokio::pin!(shutdown);
        let mut backoff = IdleBackoff::new(Duration::from_millis(250));
        let mut worked = true;
        let mut size = 16;
        loop {
            tokio::select! {
                biased;
                _ = &mut shutdown => return,
                _ = store.application_deletion_notify().notified() => backoff.reset(),
                _ = backoff.after_poll(worked) => {},
            }
            worked = false;
            if let Ok(_permit) = maintenance.try_enter_write(SystemWriteOwner::ApplicationDeletion)
            {
                let start = Instant::now();
                match store.sweep_application_deletion_batch(size).await {
                    Ok(true) => {
                        worked = true;
                        size = next_batch_size(size, start.elapsed());
                    }
                    Ok(false) => {}
                    Err(error) => {
                        tracing::error!(?error, "application reclamation batch rolled back")
                    }
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "_tests/application_deletion.rs"]
mod tests;
