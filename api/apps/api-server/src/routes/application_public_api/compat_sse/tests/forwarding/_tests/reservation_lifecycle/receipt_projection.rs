use super::*;

async fn complete_original_callback(
    state: &ApiState,
    run: &NativeRunResult,
    full_command: &ResumePublishedCallbackCommand,
) {
    let callback = callback_task_id_from_resume_command(full_command);
    let checkpoint:Uuid=sqlx::query_scalar("select c.id from flow_run_checkpoints c join flow_run_recovery_history h on h.flow_run_id=c.flow_run_id and c.locator_payload->>'context_version_id'=h.context_version_id::text where h.flow_run_id=$1 and h.idempotency_key=$2")
        .bind(run.id).bind(format!("waiting_callback:{callback}")).fetch_one(state.store.pool()).await.unwrap();
    let scope_id: Uuid = sqlx::query_scalar("select scope_id from flow_runs where id=$1")
        .bind(run.id)
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let results = full_command.response_payload["tool_results"]
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .map(control_plane::ports::ToolCallbackResultInput::from_payload)
        .collect::<anyhow::Result<Vec<_>>>()
        .unwrap();
    let completed = state
        .store
        .commit_tool_callback_results(&control_plane::ports::CommitToolCallbackResultsInput {
            chat_tool_policy: None,
            anthropic_continuation: None,
            responses_continuation: None,
            scope_id,
            application_id: run.application_id,
            flow_run_id: run.id,
            checkpoint_id: checkpoint,
            callback_task_id: callback,
            results,
        })
        .await
        .unwrap();
    assert_eq!(
        completed.callback_task.status,
        domain::CallbackTaskStatus::Completed
    );
    assert!(completed.claim.is_some());
}

#[tokio::test]
async fn pending_native_receipt_freezes_a_after_real_successor_b_commits() {
    let (state, dependencies, run, actor, full, service, stream, _app) =
        fixture_with_tool_count("open", 2).await;
    let callback = callback_task_id_from_resume_command(&full);
    let opened = open_partial(
        dependencies.clone(),
        run.clone(),
        actor,
        partial_native_command(full.clone()),
        service,
        stream.clone(),
    )
    .await;
    let frozen = opened
        .initial_run_for_test_support()
        .required_action
        .clone();
    complete_original_callback(&state, &run, &full).await;
    let next =
        delivery_proof::commit_wait(&state, &run, &[committed_delivery_payload("successor-b")])
            .await;
    assert_ne!(next.callback_task.as_ref().unwrap().id, callback);
    let before = delivery_rows(&state, run.id).await;
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut terminal = delivery_proof::terminal_dependencies(&state);
    terminal.set_delivery_read_attempts_for_test_support(Some(attempts.clone()));
    let projected =
        project_opened_compatible_turn(terminal, opened, native_receipt_consumer()).unwrap();
    assert_eq!(
        projected.initial_run_for_test_support().required_action,
        frozen
    );
    let events = collect_native_waiting(projected, callback).await;
    assert_eq!(events[0].payload["callback_task_id"], json!(callback));
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(
        delivery_rows(&state, run.id).await,
        before,
        "projection must not read/reclaim successor B"
    );
}

#[tokio::test]
async fn blocking_native_partial_receipt_and_duplicate_do_not_execute_or_settle_delivery() {
    let (state, mut dependencies, run, actor, command, service, stream, _app) =
        fixture_with_tool_count("open", 2).await;
    dependencies.native.runtime_invoker_factory = Arc::new(NoToolsFactory);
    let command = partial_native_command(command);
    let callback = callback_task_id_from_resume_command(&command);
    let before = delivery_rows(&state, run.id).await;
    let generation = stream
        .local
        .terminal_writer(run.id)
        .await
        .unwrap()
        .generation_id();
    for _ in 0..2 {
        let acquired = service
            .reserve_native_callback_reservation_for_actor(actor.clone(), &command)
            .await
            .unwrap();
        let mut reservation = CompatibleCallbackReservation::new(acquired, service.clone());
        reservation
            .capture_previous_generation(stream.as_ref(), run.id)
            .await;
        let result = execute_compatible_resume_for_actor(
            dependencies.clone(),
            actor.clone(),
            command.clone(),
            Some(reservation),
            native_receipt_consumer(),
        )
        .await
        .unwrap();
        assert_eq!(result.status, NativeRunStatus::Waiting);
        assert_eq!(result.metadata["response_round_id"], json!(callback));
        assert_eq!(
            result.required_action.unwrap().payload["callback_task_id"],
            json!(callback)
        );
    }
    let acquired = service
        .reserve_native_callback_reservation_for_actor(actor.clone(), &command)
        .await
        .unwrap();
    let error = execute_compatible_resume_for_actor(
        dependencies,
        actor,
        command,
        Some(CompatibleCallbackReservation::new(acquired, service)),
        CompatibleResumeConsumer::Scoped,
    )
    .await
    .unwrap_err();
    assert_eq!(
        error.code_for_test_support(),
        "native_waiting_receipt_consumer_required"
    );
    assert_eq!(delivery_rows(&state, run.id).await, before);
    assert_eq!(
        stream
            .local
            .terminal_writer(run.id)
            .await
            .unwrap()
            .generation_id(),
        generation
    );
    let claims: i64 =
        sqlx::query_scalar("select count(*) from flow_run_resume_claims where flow_run_id=$1")
            .bind(run.id)
            .fetch_one(state.store.pool())
            .await
            .unwrap();
    assert_eq!(claims, 0);
}

#[tokio::test]
async fn ordinary_open_empty_waiting_still_requires_closed_executable_proof() {
    let (state, _, mut run, _, command, _, _, _app) = fixture_with_tool_count("open", 2).await;
    let callback = callback_task_id_from_resume_command(&command);
    freeze_delivery_scope(
        &mut run,
        RuntimeEventDeliveryScope::Resume {
            callback_task_id: callback,
        },
    );
    let (tx, live) = mpsc::unbounded_channel();
    tx.send(RuntimeEventEnvelope::new(
        run.id,
        20,
        RuntimeEventPayload {
            event_type: "waiting_callback".into(),
            source: RuntimeEventSource::Runtime,
            durability: RuntimeEventDurability::Ephemeral,
            persist_required: false,
            trace_visible: true,
            payload: json!({"callback_task_id":callback}),
        },
    ))
    .unwrap();
    drop(tx);
    let (sender, receiver) = mpsc::channel(8);
    let task = spawn_scoped_typed_stream(
        &state,
        &run,
        RuntimeEventDeliveryScope::Resume {
            callback_task_id: callback,
        },
        Vec::new(),
        Vec::new(),
        live,
        sender,
    );
    let (events, claims) = delivery_proof::collect_projection(receiver).await;
    task.await.unwrap();
    assert_eq!(claims, 0);
    response_scoped_delivery::assert_protocol_failure(
        &events,
        "runtime_event_delivery_proof_unavailable",
    );
}

#[tokio::test]
async fn native_attach_keeps_llm_required_action_and_native_resume_owner_checks() {
    use control_plane::application_public_api::run_service::ApplicationPublishedRunControlRepository;
    use control_plane::application_public_api::{
        callback_resume::{PreparedPublishedCallback, PublishedCallbackReservation},
        native::ApplicationNativeRunService,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (state, dependencies, run, actor, mut command, service, stream, _app) =
        fixture_with_tool_count("open", 2).await;
    let callback_id = callback_task_id_from_resume_command(&command);
    command.source = PublishedCallbackResumeSource::NativeAgent;
    command.native_transport = None;
    command.response_payload["tool_results"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    command.target = PublishedCallbackResumeTarget::FlowRun {
        flow_run_id: run.id,
        callback_task_id: callback_id,
    };
    let callback = state
        .store
        .get_published_callback_task(callback_id)
        .await
        .unwrap()
        .unwrap();
    let actual = ApplicationNativeRunService::new(state.store.clone())
        .get_native_run_for_actor(actor.clone(), run.id)
        .await
        .unwrap();
    assert!(
        actual.metadata["response_round_id"].is_null(),
        "real ordinary Native read has no Responses identity"
    );
    let expected = debug_stream_events::waiting_callback_with_task(
        run.id,
        callback.node_run_id,
        "fixture",
        &callback,
    );
    stream.append(run.id, expected.clone()).await.unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let mut terminal_dependencies = native::native_run_terminal_dependencies(&dependencies.native);
    terminal_dependencies.set_delivery_read_attempts_for_test_support(Some(attempts.clone()));
    let mut attached =
        start_native_run_attachment_stream(terminal_dependencies, stream, actual, None)
            .await
            .unwrap();
    let (snapshot, event) = attached.next_native().await.unwrap();
    assert_eq!(event.event_type, "waiting_callback");
    let (_, payload) =
        crate::routes::application_public_api::sse::native_sse_payload_for_runtime_event(
            &snapshot,
            crate::routes::application_public_api::sse::IncludeWorkflowEvents::Public,
            event,
        )
        .unwrap();
    let payload = serde_json::to_value(payload).unwrap();
    assert_eq!(
        payload["required_action"],
        expected.payload["required_action"]
    );
    assert_eq!(
        payload["required_action"]["action_type"],
        "submit_tool_outputs"
    );
    assert_eq!(
        payload["required_action"]["payload"]["callback_task_id"],
        json!(callback_id)
    );
    assert_eq!(
        payload["required_action"]["payload"]["flow_run_id"],
        json!(run.id)
    );
    assert_eq!(
        payload["required_action"]["payload"]["tool_calls"],
        callback.request_payload["tool_calls"]
    );
    assert!(attached.next_native().await.is_none());
    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    // Native WS run.resume delegates these exact FlowRun/NativeAgent commands to
    // this CP owner; no Responses identity can replace its authorization checks.
    for bad_field in ["run", "app", "key", "creator"] {
        let mut bad_actor = actor.clone();
        let mut bad_command = command.clone();
        match bad_field {
            "run" => {
                bad_command.target = PublishedCallbackResumeTarget::FlowRun {
                    flow_run_id: Uuid::now_v7(),
                    callback_task_id: callback_id,
                }
            }
            "app" => bad_actor.application_id = Uuid::now_v7(),
            "key" => bad_actor.api_key_id = Uuid::now_v7(),
            "creator" => bad_actor.creator_user_id = Uuid::now_v7(),
            _ => unreachable!(),
        }
        let error = service
            .prepare_callback_resume_for_actor(bad_actor, &bad_command)
            .await
            .unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<control_plane::errors::ControlPlaneError>(),
                Some(control_plane::errors::ControlPlaneError::PermissionDenied(
                    _
                ))
            ),
            "{bad_field}: {error}"
        );
    }
    assert!(matches!(
        service
            .prepare_callback_resume_for_actor(actor.clone(), &command)
            .await
            .unwrap(),
        PreparedPublishedCallbackResume::NativeToolResume { .. }
    ));
    let PublishedCallbackReservation::Acquired(receipt) = service
        .reserve_native_callback_reservation_for_actor(actor.clone(), &command)
        .await
        .unwrap()
    else {
        panic!("new owned Native receipt must reserve");
    };
    command.reserved_attempt_id = Some(receipt.attempt_id());
    let prepared = service
        .prepare_reserved_native_callback_for_actor(actor, command, receipt)
        .await
        .unwrap();
    let PreparedPublishedCallback::PendingNativeWaiting(receipt) = prepared else {
        panic!("one of two Native tool results cannot execute a model or tool");
    };
    let result = receipt.into_result();
    assert_eq!(result.run.id, run.id);
    assert_eq!(result.run.status, NativeRunStatus::Waiting);
    let action = result.run.required_action.unwrap();
    assert_eq!(action.action_type, "submit_tool_outputs");
    assert_eq!(action.payload["callback_task_id"], json!(callback_id));
    assert_eq!(action.payload["flow_run_id"], json!(run.id));
    let inbox:Vec<(String,String)>=sqlx::query_as("select tool_call_id,status from flow_run_tool_callback_inbox where callback_task_id=$1 order by tool_ordinal")
        .bind(callback_id).fetch_all(state.store.pool()).await.unwrap();
    assert_eq!(
        inbox,
        vec![
            ("call_fixture".into(), "received".into()),
            ("call_pending".into(), "pending".into())
        ]
    );
}

#[tokio::test]
async fn completed_a_waiting_b_no_execution_keeps_ordinary_scoped_projection() {
    use control_plane::application_public_api::{
        callback_resume::ResumePublishedCallbackResult, native::ApplicationNativeRunService,
    };
    let (state, dependencies, run, actor, full, _, _, _app) =
        fixture_with_tool_count("open", 2).await;
    let callback = callback_task_id_from_resume_command(&full);
    complete_original_callback(&state, &run, &full).await;
    let generation = Uuid::now_v7();
    append_compat_sse_runtime_event(
        &state,
        run.id,
        "runtime_stream_opened",
        json!({"stream_generation_id":generation}),
    )
    .await;
    append_compat_sse_runtime_event(
        &state,
        run.id,
        "flow_started",
        json!({"stream_generation_id":generation,"response_round_id":callback}),
    )
    .await;
    let payload = delivery_proof::exact_payload(900);
    let next = delivery_proof::commit_wait(&state, &run, std::slice::from_ref(&payload)).await;
    let actual = ApplicationNativeRunService::new(state.store.clone())
        .get_native_run_for_actor(actor, run.id)
        .await
        .unwrap();
    assert_eq!(actual.status, NativeRunStatus::Waiting);
    assert_eq!(
        actual.required_action.as_ref().unwrap().payload["callback_task_id"],
        json!(next.callback_task.as_ref().unwrap().id)
    );
    // Ordinary prepared results are public data, never the private CP receipt.
    // Feed the real Waiting-B snapshot to the SAME ordinary Host branch.
    let attempt = state
        .store
        .record_flow_run_callback_resume_attempt(
            &control_plane::ports::RecordFlowRunCallbackResumeAttemptInput {
                flow_run_id: run.id,
                callback_task_id: callback,
                source: "native_agent".into(),
                response_payload: full.response_payload,
                idempotency_key: format!("callback_task:{callback}"),
            },
        )
        .await
        .unwrap()
        .attempt;
    let result = ResumePublishedCallbackResult {
        run: actual,
        attempt,
    };
    let opened = callback_execution::open_compatible_no_execution_replay(
        &dependencies,
        &run,
        result,
        RuntimeEventDeliveryScope::Resume {
            callback_task_id: callback,
        },
        Some(callback),
    )
    .await
    .unwrap();
    assert!(matches!(
        &opened.projection_for_test_support(),
        CompatibleTurnProjection::Scoped { .. }
    ));
    assert_eq!(
        opened.ignored_waiting_callback_task_id_for_test_support(),
        Some(callback)
    );
    let typed = opened_compatible_typed_stream(dependencies, opened).unwrap();
    let (events, claims) =
        delivery_proof::collect_projection(typed.into_events_for_test_support()).await;
    delivery_proof::assert_exact_response(&events, &[payload], callback);
    assert_eq!(
        claims, 1,
        "ordinary result must acquire B's actual scoped tool receipt"
    );
}
