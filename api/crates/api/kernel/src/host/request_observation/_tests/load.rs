use super::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    time::Instant,
};
struct Counter;
thread_local! {static COUNT:Cell<Option<usize>>=const{Cell::new(None)};}
#[global_allocator]
static ALLOC: Counter = Counter;
// Test binary only. Forward the exact layout to System, and count only this test thread.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.with(|c| {
            if let Some(n) = c.get() {
                c.set(Some(n + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[test]
fn disabled_gate_no_allocations() {
    let (send, _rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    COUNT.set(Some(0));
    for _ in 0..100_000 {
        assert!(std::hint::black_box(&observer).policy().is_none());
    }
    let count = COUNT.take();
    assert_eq!(count, Some(0));
    println!("disabled probes=100000 allocations=0");
}
#[tokio::test]
async fn thousand_per_second_microbatch() {
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    observer.shared.replace(Policy::compile(
        json!({"enabled":true,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let drain = tokio::spawn(async move {
        let mut sizes = vec![];
        let mut batch = vec![];
        while rx.recv_many(&mut batch).await > 0 {
            sizes.push(batch.len());
            batch.clear();
        }
        sizes
    });
    let mut elapsed = Vec::new();
    let mut tick = tokio::time::interval(Duration::from_millis(1));
    let start = Instant::now();
    for _ in 0..1000 {
        tick.tick().await;
        let now = Instant::now();
        ModelCall::begin_observed(&observer, "sample", "tool", &Value::Null, None)
            .unwrap()
            .finish(None, false);
        elapsed.push(now.elapsed());
    }
    let seconds = start.elapsed();
    elapsed.sort();
    assert_eq!(observer.shared.lost.load(Ordering::Relaxed), 0);
    drop(observer);
    let sizes = drain.await.unwrap();
    assert_eq!(sizes.iter().sum::<usize>(), 1000);
    assert!(sizes.len() < 1000);
    println!(
        "1000 model spans time={seconds:?} batches={} submit p99={:?} lost=0",
        sizes.len(),
        elapsed[989]
    );
}
