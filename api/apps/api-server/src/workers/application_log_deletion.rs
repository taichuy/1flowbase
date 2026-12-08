//! Persistent log-deletion execution, independent from HTTP response delivery.
use control_plane::{agent_logs::AgentLogsService, system_recovery::SystemWriteOwner};
use std::{sync::Arc, time::Duration};
use storage_durable_postgres::MainDurableStore;

pub fn spawn(
    store: MainDurableStore,
    maintenance: Arc<control_plane::system_recovery::SystemMaintenance>,
) {
    tokio::spawn(async move {
        let shutdown = crate::shutdown_signal();
        tokio::pin!(shutdown);
        let mut backoff = control_plane::lifecycle_outbox_dispatcher::IdleBackoff::new(
            Duration::from_millis(250),
        );
        let mut worked = true;
        loop {
            tokio::select! {
                biased;
                _ = &mut shutdown => return,
                _ = backoff.after_poll(worked) => {},
            }
            worked = false;
            if let Ok(_permit) =
                maintenance.try_enter_write(SystemWriteOwner::ApplicationLogDeletion)
            {
                match AgentLogsService::new(store.clone())
                    .advance_next_deletion()
                    .await
                {
                    Ok(advanced) => worked = advanced,
                    Err(error) => tracing::warn!(
                        ?error,
                        "application log deletion batch failed; durable status retained"
                    ),
                }
            }
        }
    });
}
