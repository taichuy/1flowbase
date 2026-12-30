use super::super::test_support::support::native_run;
use super::*;

#[tokio::test]
async fn unverified_terminal_projects_one_error_without_changing_the_run() {
    let run = native_run();
    let upstream = json!({"code":"vendor_limit", "message":"busy", "extra":[null, 1]});
    let failed = RuntimeEventEnvelope::new(
        run.id,
        7,
        debug_stream_events::flow_failed(
            run.id,
            json!({
                "provider_details":{"upstream_error":upstream, "internal":"not public"}
            }),
        ),
    );
    let mut cancelled = failed.clone();
    cancelled.event_type = "flow_cancelled".into();
    let replay = RuntimeEventEnvelope::new(
        run.id,
        7,
        debug_stream_events::flow_failed(run.id, json!({"details":{"upstream_error":upstream}})),
    );
    for event in [None, Some(&cancelled), Some(&failed), Some(&replay)] {
        let input = terminal_projection_failure(&run, 7, event);
        assert_eq!(input.envelope.event_type, "flow_failed");
        assert_eq!(input.envelope.sequence, 8);
        assert!(input.delivery.is_none());
        let mut mapper = OpenAiResponseStreamMapper::new("fixture".into(), None);
        let events = mapper.runtime_event_to_sse(&input.run_snapshot, input.envelope);
        assert_eq!(events.len(), 1);
        let bytes = axum::body::to_bytes(
            test_projected_events_response(events).into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        let frame: Value = serde_json::from_str(
            body.lines()
                .find_map(|line| line.strip_prefix("data: "))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(frame["type"], "response.failed");
        let error = &frame["response"]["error"];
        if event.is_some_and(|e| e.event_type == "flow_failed") {
            assert_eq!(error, &upstream);
        } else {
            assert_eq!(error["code"], "runtime_terminal_unavailable");
        }
        assert!(!body.contains("not public"));
    }
    assert_eq!(run.status, NativeRunStatus::Running);
    assert!(run.error.is_none());
}
