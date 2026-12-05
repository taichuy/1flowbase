use super::*;

#[test]
fn supervisor_scan_resets_after_activity_and_caps_idle_delay() {
    let mut backoff = IdleBackoff::new(RETRY_DELAY);
    let delays = [false, false, false, false, true, false]
        .map(|changed| scan_delay(&mut backoff, changed).as_secs());
    assert_eq!(delays, [2, 4, 5, 5, 2, 4]);
}

#[tokio::test]
async fn committed_inputs_wake_both_idle_execution_lanes_independently() {
    let wakes = ChannelWakes::default();
    wakes.inputs_committed(); // Receive can commit before either lane starts waiting.
    for lane in [&wakes.turns, wakes.execution.as_ref()] {
        let mut backoff = IdleBackoff::new(RETRY_DELAY);
        assert_eq!(backoff.next_idle(), RETRY_DELAY);
        assert_eq!(backoff.next_idle(), RETRY_DELAY * 2);
        tokio::time::timeout(RETRY_DELAY / 2, backoff.wait(lane))
            .await
            .expect("each lane must retain its own permit");
        assert_eq!(backoff.next_idle(), RETRY_DELAY);
    }
}
