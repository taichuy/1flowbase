use super::*;
use ProviderRequestLogWorkerOutcome::*;
#[test]
fn provider_request_logs_only_empty_polls_back_off() {
    let mut backoff = control_plane::lifecycle_outbox_dispatcher::IdleBackoff::new(IDLE_SLEEP);
    for (outcome, delay) in [
        (NoTask, Some(IDLE_SLEEP)),
        (NoTask, Some(IDLE_SLEEP * 2)),
        (
            Processed {
                claimed: 1,
                persisted: 0,
                discarded: 1,
            },
            None,
        ),
        (NoTask, Some(IDLE_SLEEP)),
        (QueueUnavailable, Some(IDLE_SLEEP)),
        (NoTask, Some(IDLE_SLEEP)),
        (PausedForMaintenance, Some(IDLE_SLEEP)),
    ] {
        assert_eq!(poll_delay(&mut backoff, Ok(outcome)), delay);
    }
}
