use super::*;
use std::time::Duration;

#[tokio::test(start_paused = true)]
async fn idle_deadlines_and_coalesced_wake_permits_reset_to_base() {
    let mut delay = IdleBackoff::new(Duration::from_millis(250));
    for ms in [250, 500, 1000, 2000, 4000, 5000, 5000] {
        assert_eq!(delay.next_idle(), Duration::from_millis(ms));
    }
    delay.after_poll(true).await;
    assert_eq!(delay.next_idle(), Duration::from_millis(250));
    let wake = tokio::sync::Notify::new();
    tokio::join!(async { wake.notify_one() }, async { wake.notify_one() });
    let start = tokio::time::Instant::now();
    delay.wait(&wake).await;
    assert_eq!(start.elapsed(), Duration::ZERO);
    delay.wait(&wake).await;
    assert_eq!(start.elapsed(), Duration::from_millis(250));
    let mut short = IdleBackoff::new(Duration::from_millis(10));
    for _ in 0..10 {
        short.next_idle();
    }
    assert_eq!(short.next_idle(), Duration::from_millis(250));
}
