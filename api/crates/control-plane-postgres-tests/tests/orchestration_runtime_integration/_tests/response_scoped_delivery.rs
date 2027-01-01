use super::*;
use control_plane_contracts::ports::{RuntimeEventDeliveryBatch, RuntimeEventDeliveryScope};

async fn fixture() -> (
    PgControlPlaneStore,
    RuntimeSeedState,
    domain::FlowRunRecord,
    domain::NodeRunRecord,
) {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run(&store, &seeded, &compiled, OffsetDateTime::now_utc()).await;
    let node = seed_node_run(&store, &run, OffsetDateTime::now_utc()).await;
    (store, seeded, run, node)
}

fn input(
    run: Uuid,
    scope: RuntimeEventDeliveryScope,
    limit: usize,
) -> ClaimRuntimeEventDeliveriesInput {
    ClaimRuntimeEventDeliveriesInput {
        include_membership: true,
        flow_run_id: run,
        scope,
        limit,
        lease_seconds: 30,
    }
}

// The real resume owner appends Running between every business wait and
// hands its actual token to the next atomic writer (including human waits).
async fn resume_previous_wait(
    store: &PgControlPlaneStore,
    seeded: &RuntimeSeedState,
    run: &domain::FlowRunRecord,
) -> (Option<Uuid>, Option<(Uuid, Uuid)>) {
    let previous: Option<(String, Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "select h.state_code,h.context_version_id,c.id,h.node_run_id \
         from flow_run_recovery_history h join flow_run_checkpoints c \
         on c.flow_run_id=h.flow_run_id and c.locator_payload->>'context_version_id'=h.context_version_id::text \
         where h.flow_run_id=$1 order by h.sequence desc limit 1",
    ).bind(run.id).fetch_optional(store.pool()).await.unwrap();
    let Some((state, context, checkpoint, node)) = previous else {
        return (None, None);
    };
    let claim = if state == "running" {
        // The failed-ACK regression has already consumed its predecessor through
        // commit_tool_callback_results; retain that exact processing owner.
        sqlx::query_as::<_,(Uuid,Uuid)>("select id,claim_token from flow_run_resume_claims where checkpoint_id=$1 and status='processing'")
            .bind(checkpoint).fetch_one(store.pool()).await.unwrap()
    } else if state == "waiting_human" {
        let resumed = store
            .acquire_resume_claim(&AcquireResumeClaimInput {
                scope_id: seeded.workspace_id,
                application_id: seeded.application_id,
                flow_run_id: run.id,
                checkpoint_id: checkpoint,
                callback_task_id: None,
                kind: ResumeClaimKind::Human,
                request_payload: json!({"approved":true}),
            })
            .await
            .unwrap();
        assert_eq!(resumed.disposition, ResumeClaimDisposition::Acquired);
        (resumed.claim.id, resumed.claim.claim_token)
    } else {
        assert_eq!(state, "waiting_callback");
        let callback: Uuid = sqlx::query_scalar("select id from flow_run_callback_tasks where flow_run_id=$1 and node_run_id=$2 and status='pending' order by created_at desc,id desc limit 1")
            .bind(run.id).bind(node).fetch_one(store.pool()).await.unwrap();
        let task = store.get_callback_task(callback).await.unwrap().unwrap();
        let results = task.request_payload["tool_calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|call| tool_result(call["id"].as_str().unwrap(), json!("fixture-result")))
            .collect();
        let resumed = store
            .commit_tool_callback_results(&CommitToolCallbackResultsInput {
                chat_tool_policy: None,
                anthropic_continuation: None,
                responses_continuation: None,
                scope_id: seeded.workspace_id,
                application_id: seeded.application_id,
                flow_run_id: run.id,
                checkpoint_id: checkpoint,
                callback_task_id: callback,
                results,
            })
            .await
            .unwrap();
        let owner = resumed
            .claim
            .expect("complete callback results must acquire execution");
        (owner.id, owner.claim_token)
    };
    (Some(context), Some(claim))
}

async fn wait(
    store: &PgControlPlaneStore,
    seeded: &RuntimeSeedState,
    run: &domain::FlowRunRecord,
    node: &domain::NodeRunRecord,
    ordinal: usize,
    count: usize,
) -> control_plane_contracts::ports::PersistedWaitingState {
    let (context, claim) = resume_previous_wait(store, seeded, run).await;
    let mut value = callback_wait_input(seeded, run, node, ordinal, context, claim, count);
    value.expected_status = store
        .get_flow_run(seeded.application_id, run.id)
        .await
        .unwrap()
        .unwrap()
        .status;
    let template = value.tool_delivery_events[0].clone();
    value.tool_delivery_events = (0..count)
        .map(|i| {
            let mut e = template.clone();
            e.payload = json!({"committed_delivery":true,"output_index":i,
            "item":{"id":format!("ctc-{ordinal}-{i}"),"type":"custom_tool_call",
                "call_id":format!("call-{ordinal}-{i}"),"name":"exec","input":"exact\nbytes",
                "opaque_extension":{"retain":[1,2,3]}}});
            e
        })
        .collect();
    store.persist_waiting_state(&value).await.unwrap().unwrap()
}

fn ids(batch: &RuntimeEventDeliveryBatch) -> Vec<Uuid> {
    batch.events.iter().map(|e| e.id).collect()
}

#[tokio::test]
async fn response_scope_precedes_limit_and_reconnect_excludes_descendants_after_failed_ack() {
    let (store, seeded, run, node) = fixture().await;
    // More historical rows than the existing host batch size, in one real waiting transaction.
    let old = wait(&store, &seeded, &run, &node, 1, 129).await;
    let predecessor = old.callback_task.as_ref().unwrap().id;
    let initial = store
        .claim_runtime_event_deliveries(&input(run.id, RuntimeEventDeliveryScope::Start, 128))
        .await
        .unwrap();
    assert_eq!(initial.claims.len(), 128);
    // Projected client output has arrived; its ACK did not persist. Leave claims
    // unacked, consume the callback through its real inbox, then expire the lease.
    let consumed = store
        .commit_tool_callback_results(&CommitToolCallbackResultsInput {
            chat_tool_policy: None,
            anthropic_continuation: None,
            responses_continuation: None,
            scope_id: seeded.workspace_id,
            application_id: seeded.application_id,
            flow_run_id: run.id,
            checkpoint_id: old.checkpoint.id,
            callback_task_id: predecessor,
            results: (0..129)
                .map(|i| tool_result(&format!("call-1-{i}"), json!("done")))
                .collect(),
        })
        .await
        .unwrap();
    assert_eq!(consumed.callback_task.status, CallbackTaskStatus::Completed);
    sqlx::query("update runtime_events set delivery_lease_expires_at=now()-interval '1 second' where flow_run_id=$1 and delivery_status='claimed'")
        .bind(run.id).execute(store.pool()).await.unwrap();
    let scope = RuntimeEventDeliveryScope::Resume {
        callback_task_id: predecessor,
    };
    let empty = store
        .claim_runtime_event_deliveries(&input(run.id, scope, 128))
        .await
        .unwrap();
    assert!(
        empty.claims.is_empty() && empty.events.is_empty(),
        "not yet committed upper is not permanently open"
    );
    assert!(
        empty.closed_proof.is_none(),
        "Open empty never establishes complete membership"
    );
    let own = wait(&store, &seeded, &run, &node, 2, 2).await;
    let future = wait(&store, &seeded, &run, &node, 3, 2).await;
    // A delayed async waiting copy is later than both real business boundaries.
    let mut diagnostic = callback_wait_input(&seeded, &run, &node, 4, None, None, 1).waiting_event;
    diagnostic.payload = json!({"callback_task_id":predecessor});
    store.append_runtime_event(&diagnostic).await.unwrap();
    let batch = store
        .claim_runtime_event_deliveries(&input(run.id, scope, 128))
        .await
        .unwrap();
    let proof = batch
        .closed_proof
        .as_ref()
        .expect("atomic own tools+upper establish Closed");
    assert_eq!(
        proof.upper.recovery().unwrap().recovery_id,
        own.recovery_history.id
    );
    assert_eq!(proof.upper.event_sequence(), own.waiting_event.sequence);
    let canonical = store
        .get_original_callback_waiting_boundary(run.id, predecessor)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        canonical.original.event_sequence,
        old.waiting_event.sequence
    );
    assert_eq!(canonical.next.unwrap(), proof.upper.recovery().unwrap());
    let own_ids = own
        .tool_delivery_events
        .iter()
        .map(|e| e.id)
        .collect::<Vec<_>>();
    assert_eq!(ids(&batch), own_ids);
    assert_eq!(
        batch.claims.iter().map(|c| c.event.id).collect::<Vec<_>>(),
        own_ids
    );
    let generation_counts: Vec<(i64,i64)> = sqlx::query_as("select delivery_generation,count(*) from runtime_events where flow_run_id=$1 and sequence<$2 and delivery_status in ('pending','claimed') group by delivery_generation order by delivery_generation")
        .bind(run.id).bind(old.waiting_event.sequence).fetch_all(store.pool()).await.unwrap();
    assert_eq!(
        generation_counts,
        vec![(0, 1), (1, 128)],
        "historical rows cannot be claimed then filtered/released"
    );
    let future_generations: Vec<i64> = sqlx::query_scalar(
        "select delivery_generation from runtime_events where id=any($1) order by sequence",
    )
    .bind(
        future
            .tool_delivery_events
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert_eq!(future_generations, vec![0, 0]);
    // No claim is required to prove exact same-response acked/uncertain facts.
    let first = &batch.claims[0];
    let second = &batch.claims[1];
    store
        .ack_runtime_event_delivery(&AckRuntimeEventDeliveryInput {
            event_id: first.event.id,
            claim_token: first.claim_token,
            expected_generation: first.generation,
            acknowledged_at: OffsetDateTime::now_utc(),
        })
        .await
        .unwrap();
    store
        .mark_runtime_event_delivery_uncertain(&MarkRuntimeEventDeliveryUncertainInput {
            event_id: second.event.id,
            claim_token: second.claim_token,
            expected_generation: second.generation,
            marked_at: OffsetDateTime::now_utc(),
        })
        .await
        .unwrap();
    let replay = store
        .claim_runtime_event_deliveries(&input(run.id, scope, 128))
        .await
        .unwrap();
    assert!(replay.claims.is_empty());
    assert_eq!(ids(&replay), own_ids);
    assert_eq!(
        replay
            .events
            .iter()
            .map(|e| e.payload.clone())
            .collect::<Vec<_>>(),
        own.tool_delivery_events
            .iter()
            .map(|e| e.payload.clone())
            .collect::<Vec<_>>()
    );
    let reconnected = store
        .claim_runtime_event_deliveries(&input(run.id, RuntimeEventDeliveryScope::Start, 128))
        .await
        .unwrap();
    assert_eq!(
        ids(&reconnected),
        old.tool_delivery_events
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    );
    assert!(reconnected
        .claims
        .iter()
        .all(|c| c.event.sequence < old.waiting_event.sequence));
}

#[tokio::test]
async fn scoped_concurrent_claims_and_stale_receipts_keep_token_generation_fencing() {
    let (store, seeded, run, node) = fixture().await;
    let old = wait(&store, &seeded, &run, &node, 1, 2).await;
    let callback = old.callback_task.as_ref().unwrap().id;
    let own = wait(&store, &seeded, &run, &node, 2, 2).await;
    let scope = RuntimeEventDeliveryScope::Resume {
        callback_task_id: callback,
    };
    let value = input(run.id, scope, 128);
    let other_scope = input(run.id, RuntimeEventDeliveryScope::Start, 128);
    let (left, right, old_left, old_right) = tokio::join!(
        store.claim_runtime_event_deliveries(&value),
        store.claim_runtime_event_deliveries(&value),
        store.claim_runtime_event_deliveries(&other_scope),
        store.claim_runtime_event_deliveries(&other_scope)
    );
    let left = left.unwrap();
    let right = right.unwrap();
    let claims = left
        .claims
        .into_iter()
        .chain(right.claims)
        .collect::<Vec<_>>();
    let unique = claims
        .iter()
        .map(|c| c.event.id)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(claims.len(), 2);
    assert_eq!(unique.len(), 2);
    assert_eq!(
        unique,
        own.tool_delivery_events
            .iter()
            .map(|e| e.id)
            .collect::<std::collections::BTreeSet<_>>()
    );
    let old_claims = old_left
        .unwrap()
        .claims
        .into_iter()
        .chain(old_right.unwrap().claims)
        .collect::<Vec<_>>();
    assert_eq!(old_claims.len(), 2);
    assert_eq!(
        old_claims
            .iter()
            .map(|c| c.event.id)
            .collect::<std::collections::BTreeSet<_>>(),
        old.tool_delivery_events
            .iter()
            .map(|e| e.id)
            .collect::<std::collections::BTreeSet<_>>()
    );
    let stale = &claims[0];
    sqlx::query(
        "update runtime_events set delivery_lease_expires_at=now()-interval '1 second' where id=$1",
    )
    .bind(stale.event.id)
    .execute(store.pool())
    .await
    .unwrap();
    let reclaimed = store.claim_runtime_event_deliveries(&value).await.unwrap();
    assert_eq!(reclaimed.claims.len(), 1);
    let fresh = &reclaimed.claims[0];
    assert_eq!(fresh.event.id, stale.event.id);
    assert_eq!(fresh.generation, stale.generation + 1);
    assert_ne!(fresh.claim_token, stale.claim_token);
    assert!(store
        .ack_runtime_event_delivery(&AckRuntimeEventDeliveryInput {
            event_id: stale.event.id,
            claim_token: stale.claim_token,
            expected_generation: stale.generation,
            acknowledged_at: OffsetDateTime::now_utc()
        })
        .await
        .is_err());
    assert!(store
        .release_runtime_event_delivery(&ReleaseRuntimeEventDeliveryInput {
            event_id: stale.event.id,
            claim_token: stale.claim_token,
            expected_generation: stale.generation
        })
        .await
        .is_err());
    assert!(store
        .mark_runtime_event_delivery_uncertain(&MarkRuntimeEventDeliveryUncertainInput {
            event_id: stale.event.id,
            claim_token: stale.claim_token,
            expected_generation: stale.generation,
            marked_at: OffsetDateTime::now_utc()
        })
        .await
        .is_err());
    store
        .ack_runtime_event_delivery(&AckRuntimeEventDeliveryInput {
            event_id: fresh.event.id,
            claim_token: fresh.claim_token,
            expected_generation: fresh.generation,
            acknowledged_at: OffsetDateTime::now_utc(),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn original_human_stop_is_an_upper_boundary_without_any_stream_generation_marker() {
    let (store, seeded, run, node) = fixture().await;
    let old = wait(&store, &seeded, &run, &node, 1, 1).await;
    let callback = old.callback_task.as_ref().unwrap().id;
    let (context, claim) = resume_previous_wait(&store, &seeded, &run).await;
    let mut human = callback_wait_input(&seeded, &run, &node, 2, context, claim, 1);
    human.kind = PersistWaitingKind::Human;
    human.checkpoint_status = "waiting_human".into();
    human.checkpoint_reason = "human".into();
    human.tool_delivery_events.clear();
    human.recovery_idempotency_key = format!("waiting_human:{}", node.id);
    human.waiting_event.event_type = "waiting_human".into();
    let stopped = store.persist_waiting_state(&human).await.unwrap().unwrap();
    assert_eq!(
        stopped.recovery_history.state_code,
        RecoveryStateCode::WaitingHuman
    );
    let later = wait(&store, &seeded, &run, &node, 3, 1).await;
    let batch = store
        .claim_runtime_event_deliveries(&input(
            run.id,
            RuntimeEventDeliveryScope::Resume {
                callback_task_id: callback,
            },
            128,
        ))
        .await
        .unwrap();
    assert!(batch.claims.is_empty() && batch.events.is_empty());
    let generation: i64 =
        sqlx::query_scalar("select delivery_generation from runtime_events where id=$1")
            .bind(later.tool_delivery_events[0].id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(generation, 0);
}

#[tokio::test]
async fn closed_proof_385_atomic_facts_once_and_later_claims_are_independent() {
    let (store, seeded, run, node) = fixture().await;
    let old = wait(&store, &seeded, &run, &node, 1, 2).await;
    let scope = RuntimeEventDeliveryScope::Resume {
        callback_task_id: old.callback_task.as_ref().unwrap().id,
    };
    let open = store
        .claim_runtime_event_deliveries(&input(run.id, scope, 128))
        .await
        .unwrap();
    assert!(open.closed_proof.is_none());
    assert!(open.events.is_empty());
    assert!(open.claims.is_empty());
    let own = wait(&store, &seeded, &run, &node, 2, 385).await;
    let future = wait(&store, &seeded, &run, &node, 3, 2).await;
    let expected = own
        .tool_delivery_events
        .iter()
        .map(|e| e.payload.clone())
        .collect::<Vec<_>>();
    let mut request = input(run.id, scope, 128);
    let mut proof = None;
    let mut claims = Vec::new();
    let mut reads = Vec::new();
    for expected_count in [128, 128, 128, 1, 0] {
        let batch = store
            .claim_runtime_event_deliveries(&request)
            .await
            .unwrap();
        let decoded_bytes: usize = batch
            .events
            .iter()
            .map(|e| serde_json::to_vec(&e.payload).unwrap().len())
            .sum();
        reads.push((
            batch.closed_proof.is_some(),
            batch.events.len(),
            batch.claims.len(),
            decoded_bytes,
        ));
        assert_eq!(batch.claims.len(), expected_count);
        if proof.is_none() {
            assert_eq!(
                batch
                    .events
                    .iter()
                    .map(|e| e.payload.clone())
                    .collect::<Vec<_>>(),
                expected
            );
            proof = batch.closed_proof.clone();
            assert!(proof.is_some());
        } else {
            assert_eq!(batch.closed_proof, proof);
            assert!(batch.events.is_empty());
        }
        claims.extend(batch.claims);
        request.include_membership = false;
    }
    eprintln!("PG proof (closed, full facts, claims, reserialized proof bytes): {reads:?}");
    assert_eq!(
        reads.iter().map(|r| r.1).collect::<Vec<_>>(),
        vec![385, 0, 0, 0, 0]
    );
    assert_eq!(claims.len(), 385);
    assert_eq!(
        claims
            .iter()
            .map(|c| c.event.payload.clone())
            .collect::<Vec<_>>(),
        expected
    );
    let mut unique = claims.iter().map(|c| c.event.id).collect::<Vec<_>>();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 385);
    let foreign = old
        .tool_delivery_events
        .iter()
        .chain(&future.tool_delivery_events)
        .map(|e| e.id)
        .collect::<Vec<_>>();
    let foreign_generations: Vec<i64> = sqlx::query_scalar(
        "select delivery_generation from runtime_events where id=any($1) order by sequence",
    )
    .bind(foreign)
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert_eq!(foreign_generations, vec![0; 4]);
}

#[tokio::test]
async fn malformed_recovery_upper_rejects_without_claim_side_effects() {
    let (store, seeded, run, node) = fixture().await;
    let waiting = wait(&store, &seeded, &run, &node, 1, 1).await;
    // Controlled corrupt-legacy fixture in this test's isolated schema only.
    // Current production migrations forbid both mutation and a NULL coordinate.
    sqlx::query("alter table flow_run_recovery_history disable trigger flow_run_recovery_history_reject_update")
        .execute(store.pool()).await.unwrap();
    sqlx::query("alter table flow_run_recovery_history alter column event_sequence drop not null")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("update flow_run_recovery_history set event_sequence=null where id=$1")
        .bind(waiting.recovery_history.id)
        .execute(store.pool())
        .await
        .unwrap();
    for include_membership in [true, false] {
        let mut request = input(run.id, RuntimeEventDeliveryScope::Start, 8);
        request.include_membership = include_membership;
        let error = store
            .claim_runtime_event_deliveries(&request)
            .await
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("runtime_event_delivery_scope_unresolved"));
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "select delivery_generation,delivery_status from runtime_events where id=any($1)",
        )
        .bind(
            waiting
                .tool_delivery_events
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
        )
        .fetch_all(store.pool())
        .await
        .unwrap();
        assert_eq!(rows,vec![(0,"pending".to_owned())],
            "a bad upper must be SQL fail-closed before claimed UPDATE (membership={include_membership})");
    }
}
