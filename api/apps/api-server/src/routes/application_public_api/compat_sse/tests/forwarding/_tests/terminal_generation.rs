use super::*;
use crate::routes::application_public_api::stream_terminal_fallback::recover_failed_stream_start;
use control_plane::ports::{AppendTerminalIfMissingAndCloseOutcome, RuntimeEventSubscription};

fn waiting_run() -> NativeRunResult {
    let mut run = native_run();
    run.status = NativeRunStatus::Waiting;
    run.required_action = Some(NativeRequiredAction {
        action_type: "submit_tool_outputs".into(),
        payload: json!({
            "callback_task_id": Uuid::now_v7(),
            "callback_kind": "llm_tool_calls",
            "node_run_id": Uuid::now_v7(),
            "tool_calls": [{ "id": "call_old", "name": "lookup", "arguments": {} }]
        }),
    });
    run
}

async fn receive_remaining(
    subscription: &mut RuntimeEventSubscription,
) -> Vec<RuntimeEventEnvelope> {
    tokio::time::timeout(Duration::from_secs(1), async {
        let mut events = Vec::new();
        while let Some(event) = subscription.live_events.recv().await {
            events.push(event);
        }
        events
    })
    .await
    .expect("generation must deliver its events and close")
}

#[tokio::test]
async fn late_resume_success_and_error_cannot_close_reopened_generation() {
    for late_error in [false, true] {
        let stream = LocalRuntimeEventStream::new();
        let old_run = waiting_run();
        stream
            .open_run(old_run.id, RuntimeEventStreamPolicy::debug_default())
            .await
            .unwrap();
        let mut old = stream.subscribe(old_run.id, None).await.unwrap();
        // Native persistence wins first; the adapter has not returned yet.
        let old_terminal = terminal_runtime_event_from_native_run(&old_run).unwrap();
        let old_payload = RuntimeEventPayload {
            event_type: old_terminal.event_type,
            source: old_terminal.source,
            durability: old_terminal.durability,
            persist_required: old_terminal.persist_required,
            trace_visible: old_terminal.trace_visible,
            payload: old_terminal.payload,
        };
        stream
            .append_terminal_if_missing_and_close(old_run.id, old_payload.clone())
            .await
            .unwrap();
        let old_closure = *old.closure.borrow();
        stream
            .open_run(old_run.id, RuntimeEventStreamPolicy::debug_default())
            .await
            .unwrap();
        let mut next = stream.subscribe(old_run.id, None).await.unwrap();
        stream
            .append(old_run.id, debug_stream_events::flow_started(old_run.id))
            .await
            .unwrap();
        let before = stream.replay(old_run.id, None, usize::MAX).await.unwrap();

        if late_error {
            // Same capability and payload construction as the resume error branch.
            assert_eq!(
                old.terminal_writer
                    .append_terminal_if_missing_and_close(debug_stream_events::flow_failed(
                        old_run.id,
                        json!({ "message": "late error" })
                    ),)
                    .await
                    .unwrap(),
                AppendTerminalIfMissingAndCloseOutcome::ExistingTerminal
            );
        } else {
            append_compatible_resume_terminal_event(old.terminal_writer.as_ref(), &old_run).await;
        }
        assert_eq!(*old.closure.borrow(), old_closure);
        assert!(
            next.closure.borrow().is_none(),
            "late adapter must not close next round"
        );
        assert_eq!(
            stream.replay(old_run.id, None, usize::MAX).await.unwrap(),
            before
        );
        assert_eq!(
            old.terminal_writer
                .append_terminal_if_missing_and_close(old_payload)
                .await
                .unwrap(),
            AppendTerminalIfMissingAndCloseOutcome::ExistingTerminal
        );
        assert_eq!(
            receive_remaining(&mut old).await.len(),
            1,
            "old terminal is idempotent"
        );

        stream
            .append(
                old_run.id,
                debug_stream_events::answer_text_delta(
                    "assistant",
                    "next round text".into(),
                    0,
                    None,
                    None,
                    None,
                ),
            )
            .await
            .unwrap();
        let mut next_run = old_run.clone();
        next_run.status = NativeRunStatus::Succeeded;
        next_run.required_action = None;
        append_compatible_resume_terminal_event(next.terminal_writer.as_ref(), &next_run).await;
        let delivered = receive_remaining(&mut next).await;
        assert_eq!(
            delivered
                .iter()
                .map(|event| event.event_type.as_str())
                .collect::<Vec<_>>(),
            vec!["flow_started", "text_delta", "flow_finished"]
        );
        assert_eq!(delivered[1].text.as_deref(), Some("next round text"));
        assert_eq!(
            delivered
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(
            next.closure.borrow().unwrap().reason,
            RuntimeEventCloseReason::Finished
        );
    }
}

#[tokio::test]
async fn resume_terminal_fallback_closes_own_generation_without_native_consumer() {
    // Partial/idempotent callbacks can return a waiting result without native event publication.
    let stream = LocalRuntimeEventStream::new();
    let run = waiting_run();
    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let subscription = stream.subscribe(run.id, None).await.unwrap();
    let writer = subscription.terminal_writer.clone();
    drop(subscription);
    append_compatible_resume_terminal_event(writer.as_ref(), &run).await;
    append_compatible_resume_terminal_event(writer.as_ref(), &run).await;
    let closed = stream.subscribe(run.id, None).await.unwrap();
    assert_eq!(closed.replay.len(), 1);
    assert_eq!(closed.replay[0].event_type, "waiting_callback");
    assert_eq!(
        closed.replay[0].payload["callback_task_id"],
        run.required_action.as_ref().unwrap().payload["callback_task_id"]
    );
    assert_eq!(
        closed.closure.borrow().unwrap().reason,
        RuntimeEventCloseReason::WaitingCallback
    );
}

#[tokio::test]
async fn resume_error_fallback_closes_own_generation() {
    let stream = LocalRuntimeEventStream::new();
    let run = native_run();
    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let mut subscription = stream.subscribe(run.id, None).await.unwrap();
    assert_eq!(
        subscription
            .terminal_writer
            .append_terminal_if_missing_and_close(debug_stream_events::flow_failed(
                run.id,
                json!({ "message": "resume failed" })
            ),)
            .await
            .unwrap(),
        AppendTerminalIfMissingAndCloseOutcome::Appended
    );
    let events = receive_remaining(&mut subscription).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "flow_failed");
    assert_eq!(
        subscription.closure.borrow().unwrap().reason,
        RuntimeEventCloseReason::Failed
    );
}

#[tokio::test]
async fn closed_generation_without_terminal_cannot_write_into_replacement() {
    let stream = LocalRuntimeEventStream::new();
    let run = native_run();
    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let old = stream.subscribe(run.id, None).await.unwrap();
    stream
        .close_run(run.id, RuntimeEventCloseReason::Failed)
        .await
        .unwrap();
    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let next = stream.subscribe(run.id, None).await.unwrap();
    assert!(old
        .terminal_writer
        .append_terminal_if_missing_and_close(debug_stream_events::flow_failed(
            run.id,
            json!({ "message": "late failure" })
        ),)
        .await
        .is_err());
    assert!(next.closure.borrow().is_none());
    assert!(stream
        .replay(run.id, None, usize::MAX)
        .await
        .unwrap()
        .is_empty());
    next.terminal_writer
        .append_terminal_if_missing_and_close(debug_stream_events::flow_finished(run.id, json!({})))
        .await
        .unwrap();
}

// Keep a real run so the persister can write its anchor, but use an application
// that cannot load it in either Start or durable winner recovery.
async fn missing_start() -> (Arc<ApiState>, Arc<LocalRuntimeEventStream>, NativeRunResult) {
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let mut run = native_run();
    seed_flow_run_for_compat_sse_test(&state, &run).await;
    run.application_id = Uuid::now_v7();
    (state, Arc::new(LocalRuntimeEventStream::new()), run)
}

async fn start_turn(
    state: &ApiState,
    stream: Arc<LocalRuntimeEventStream>,
    run: &NativeRunResult,
) -> CompatibleTypedTurnStream {
    let dependencies = delivery_proof::execution_dependencies(state, stream);
    let opened = open_compatible_turn_with_invoker(
        dependencies.clone(),
        run.clone(),
        CompatibleTurnAction::Start {
            transport_connection_scope: None,
            observation_context: None,
        },
        None,
        None,
        Arc::new(reservation_lifecycle::NoTools),
    )
    .await
    .unwrap();
    opened_compatible_typed_stream(dependencies, opened).unwrap()
}

fn assert_unverified_failure(event: &RuntimeEventEnvelope) {
    assert_eq!(event.event_type, "flow_failed");
    assert_eq!(event.durability, RuntimeEventDurability::Ephemeral);
    assert!(!event.persist_required);
    assert_eq!(
        event.payload,
        debug_stream_events::flow_failed(
            event.run_id,
            json!({
                "code": "runtime_terminal_unavailable",
                "message": "The stream ended without a verified run outcome",
                "details": {}
            })
        )
        .payload
    );
}

#[tokio::test]
async fn start_and_recovery_failure_end_typed_stream_without_persisting_a_terminal() {
    let (state, stream, run) = missing_start().await;
    let mut events = start_turn(&state, stream.clone(), &run)
        .await
        .into_events_for_test_support();
    tokio::time::timeout(Duration::from_secs(3), async {
        let (snapshot, event, receipt) = events
            .recv()
            .await
            .expect("failure projection")
            .into_parts();
        assert_eq!(snapshot.status, NativeRunStatus::Failed);
        assert_unverified_failure(&event);
        assert!(receipt.is_none());
        assert!(
            events.recv().await.is_none(),
            "execution and forwarding must both exit"
        );
    })
    .await
    .expect("double failure must not strand the stream or persister");

    let closed = stream.subscribe(run.id, None).await.unwrap();
    assert_eq!(
        closed.closure.borrow().unwrap().reason,
        RuntimeEventCloseReason::Failed
    );
    assert_eq!(closed.replay.len(), 1);
    assert_unverified_failure(&closed.replay[0]);
    let facts: Vec<String> = sqlx::query_scalar(
        "select event_type from runtime_events where flow_run_id=$1 order by sequence",
    )
    .bind(run.id)
    .fetch_all(state.store.pool())
    .await
    .unwrap();
    assert_eq!(facts, ["runtime_stream_opened"]);
    let stored = state
        .store
        .get_flow_run(native_run().application_id, run.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.status, domain::FlowRunStatus::WaitingCallback);
}

#[tokio::test]
async fn native_start_and_recovery_failure_emit_one_safe_public_failure_before_eof() {
    let (state, stream, run) = missing_start().await;
    let dependencies = delivery_proof::execution_dependencies(&state, stream.clone());
    let mut events = native::start_native_run_event_channel_with_dependencies(
        dependencies.native,
        Arc::new(reservation_lifecycle::NoTools),
        run.clone(),
        IncludeWorkflowEvents::Public,
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        let failure = events.recv().await.expect("public failure before EOF");
        assert!(events.recv().await.is_none(), "only one terminal");
        let body = sse_body(vec![failure]).await;
        assert_eq!(body.matches("event: run.failed").count(), 1, "{body}");
        let data = body
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .unwrap();
        let payload: Value = serde_json::from_str(data).unwrap();
        assert_eq!(payload["run_id"], json!(run.id));
        assert_eq!(payload["status"], "failed");
        assert_eq!(
            payload["error"],
            json!({
                "code":"runtime_terminal_unavailable",
                "message":"The stream ended without a verified run outcome",
                "details":{}
            })
        );
        assert!(payload.get("answer").is_none());
        assert!(payload.get("usage").is_none());
    })
    .await
    .expect("native Start must close the subscriber on double failure");
    let closed = stream.subscribe(run.id, None).await.unwrap();
    assert_eq!(
        closed.closure.borrow().unwrap().reason,
        RuntimeEventCloseReason::Failed
    );
    assert_eq!(closed.replay.len(), 1);
    assert_unverified_failure(&closed.replay[0]);
}

#[tokio::test]
async fn failed_start_preserves_live_terminal_and_cannot_close_next_generation() {
    let (state, stream, run) = missing_start().await;
    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let mut old = stream.subscribe(run.id, None).await.unwrap();
    let real = stream
        .append(run.id, debug_stream_events::flow_cancelled(run.id))
        .await
        .unwrap();
    let mut events = start_turn(&state, stream.clone(), &run)
        .await
        .into_events_for_test_support();
    tokio::time::timeout(Duration::from_secs(3), async {
        while events.recv().await.is_some() {}
    })
    .await
    .expect("producer must close even when the terminal is already present");
    assert_eq!(receive_remaining(&mut old).await, [real]);
    assert_eq!(
        old.closure.borrow().unwrap().reason,
        RuntimeEventCloseReason::Cancelled
    );

    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let next = stream.subscribe(run.id, None).await.unwrap();
    let dependencies = delivery_proof::execution_dependencies(&state, stream.clone());
    let terminal = native::native_run_terminal_dependencies(&dependencies.native);
    tokio::time::timeout(
        Duration::from_secs(3),
        recover_failed_stream_start(&terminal, &run, old.terminal_writer.as_ref()),
    )
    .await
    .expect("late recovery must exit");
    assert!(next.closure.borrow().is_none());
    assert!(stream
        .replay(run.id, None, usize::MAX)
        .await
        .unwrap()
        .is_empty());
    next.terminal_writer
        .close_generation(RuntimeEventCloseReason::Expired)
        .await
        .unwrap();
}

#[tokio::test]
async fn failed_start_projects_existing_durable_winner_without_a_second_write() {
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let run = native_run();
    seed_flow_run_for_compat_sse_test(&state, &run).await;
    state.store.update_flow_run(&UpdateFlowRunInput {
        flow_run_id: run.id,
        status: domain::FlowRunStatus::Succeeded,
        output_payload: json!({"answer": "durable winner", "__canonical_answer_presentation": true}),
        error_payload: None,
        finished_at: Some(time::OffsetDateTime::now_utc()),
    }).await.unwrap();
    let stream = &state.runtime_event_stream;
    stream
        .open_run(run.id, RuntimeEventStreamPolicy::debug_default())
        .await
        .unwrap();
    let mut subscription = stream.subscribe(run.id, None).await.unwrap();
    let terminal = delivery_proof::terminal_dependencies(&state);
    tokio::time::timeout(
        Duration::from_secs(3),
        recover_failed_stream_start(&terminal, &run, subscription.terminal_writer.as_ref()),
    )
    .await
    .expect("recovery must finish even when the durable winner predates the stream");
    let events = receive_remaining(&mut subscription).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "flow_finished");
    assert_eq!(events[0].payload["output"]["answer"], "durable winner");
    assert!(!events[0].persist_required);
    assert_eq!(events[0].durability, RuntimeEventDurability::Ephemeral);
    assert_eq!(
        subscription.closure.borrow().unwrap().reason,
        RuntimeEventCloseReason::Finished
    );
    assert!(state
        .store
        .list_runtime_events(run.id, 0)
        .await
        .unwrap()
        .is_empty());
}
