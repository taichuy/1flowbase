//! Independent durable command admission, builtin execution and Host response delivery.
use super::{active_binding, actor_for_binding, ApiState, Source, LEASE_SECONDS};
use anyhow::{ensure, Context, Result};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;
use uuid::Uuid;

test_support_item! { , []
mod admission;
}
test_support_item! { , []
mod delivery;
}
test_support_item! { , []
mod effects;
}
pub(super) mod event_replies;

const POLL_INTERVAL: Duration = Duration::from_millis(250);

#[cfg(any(test, feature = "test-support"))]
pub async fn run(state: Arc<ApiState>, key: (Uuid, Uuid), stop: watch::Receiver<bool>) {
    run_current(super::fixed_source(state), key, stop).await
}
pub(super) async fn run_current(source: Source, key: (Uuid, Uuid), stop: watch::Receiver<bool>) {
    tokio::join!(
        admission::run_current(source.clone(), key, stop.clone()),
        effects::run_current(source.clone(), key, stop.clone()),
        delivery::run_current(source, key, stop),
    );
}

async fn wait(stop: &mut watch::Receiver<bool>) -> bool {
    if *stop.borrow() {
        return false;
    }
    tokio::select! {
        _ = stop.changed() => false,
        _ = tokio::time::sleep(POLL_INTERVAL) => true,
    }
}
