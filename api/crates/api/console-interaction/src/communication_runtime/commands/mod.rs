//! Independent durable command admission, builtin execution and Host response delivery.
use super::{active_binding, actor_for_binding, ApiState, ChannelWakes, Source, LEASE_SECONDS};
use anyhow::{ensure, Context, Result};
use control_plane::lifecycle_outbox_dispatcher::IdleBackoff;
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
    run_current(
        super::fixed_source(state),
        key,
        stop,
        &ChannelWakes::default(),
    )
    .await
}
pub(super) async fn run_current(
    source: Source,
    key: (Uuid, Uuid),
    stop: watch::Receiver<bool>,
    wakes: &ChannelWakes,
) {
    tokio::join!(
        admission::run_current(source.clone(), key, stop.clone(), wakes),
        effects::run_current(source.clone(), key, stop.clone(), wakes),
        delivery::run_current(source, key, stop, wakes),
    );
}

async fn wait(
    stop: &mut watch::Receiver<bool>,
    backoff: &mut IdleBackoff,
    wake: &tokio::sync::Notify,
) -> bool {
    if *stop.borrow() {
        return false;
    }
    tokio::select! {biased; _=stop.changed()=>false,_=backoff.wait(wake)=>true}
}
