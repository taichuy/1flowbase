use super::*;

#[tokio::test]
async fn terminal_storage_keeps_recovery_heads_and_active_callback_leases_only_when_needed() {
    let (store, run, app, scope) = seed().await;
    let pool = store.pool();
    let task = Uuid::now_v7();
    sqlx::query(
        "insert into flow_container_checkpoints (flow_run_id, checkpoint) values ($1, '{}')",
    )
    .bind(run)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(r#"with node as (
        insert into node_runs (id, flow_run_id, scope_id, node_id, node_type, node_alias, status)
        values (gen_random_uuid(), $1, $2, 'tool', 'tool', 'Tool', 'waiting_callback') returning id
    ) insert into flow_run_callback_tasks (id, flow_run_id, scope_id, node_run_id, callback_kind, status)
      select $3, $1, $2, id, 'tool', 'pending' from node"#)
        .bind(run).bind(scope).bind(task).execute(pool).await.unwrap();
    sqlx::query(r#"insert into flow_run_tool_callback_inbox (id, scope_id, application_id, flow_run_id,
        callback_task_id, tool_call_id, tool_ordinal, status, result_payload, result_fingerprint, received_at, raw_json_payloads)
        values (gen_random_uuid(), $1, $2, $3, $4, 'call', 0, 'received', '42', 'fingerprint', now(), '{"result_payload":"42"}')"#)
        .bind(scope).bind(app).bind(run).bind(task).execute(pool).await.unwrap();
    for (kind, mode, status, keep_head, lease_seconds, keep_body) in [
        (
            "agent_flow",
            "published_api_run",
            "succeeded",
            false,
            0,
            false,
        ),
        (
            "agent_flow",
            "published_api_run",
            "cancelled",
            false,
            -3600,
            false,
        ),
        (
            "agent_flow",
            "published_api_run",
            "incomplete",
            false,
            3600,
            true,
        ),
        ("agent_flow", "published_api_run", "failed", true, 0, false),
        ("workflow", "workflow_http_run", "failed", false, 0, false),
        ("workflow", "debug_flow_run", "failed", true, 0, false),
        (
            "agent_flow",
            "debug_node_preview",
            "succeeded",
            true,
            0,
            false,
        ),
        ("agent_flow", "debug_flow_run", "succeeded", true, 0, false),
        ("agent_flow", "published_api_run", "running", true, 0, true),
    ] {
        let mut tx = pool.begin().await.unwrap();
        if kind == "workflow" {
            sqlx::query("update applications set application_type='workflow', workflow_trigger_type='extension' where id=$1")
                .bind(app).execute(&mut *tx).await.unwrap();
        }
        if lease_seconds != 0 {
            sqlx::query(r#"with head as (
                insert into flow_run_checkpoints (id, flow_run_id, scope_id, status, reason, locator_payload, variable_snapshot)
                values (gen_random_uuid(), $1, $2, 'waiting', 'callback', '{}', '{}') returning id
            ) insert into flow_run_resume_claims (id, scope_id, application_id, flow_run_id, checkpoint_id, callback_task_id,
                resume_kind, status, request_payload, claim_token, lease_expires_at)
              select gen_random_uuid(), $2, $3, $1, id, $4, 'callback', 'processing', '{}', gen_random_uuid(),
                clock_timestamp() + $5::int * interval '1 second' from head"#)
                .bind(run).bind(scope).bind(app).bind(task).bind(lease_seconds).execute(&mut *tx).await.unwrap();
        }
        sqlx::query("update flow_runs set run_mode=$2, status=$3 where id=$1")
            .bind(run)
            .bind(mode)
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
        let (head, payload, raw, fingerprint): (bool, Option<Value>, Value, String) = sqlx::query_as(
            "select exists(select 1 from flow_container_checkpoints where flow_run_id=$1), result_payload, raw_json_payloads, result_fingerprint from flow_run_tool_callback_inbox where flow_run_id=$1 and status='received'",
        ).bind(run).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(head, keep_head, "{kind}/{mode}/{status}");
        assert_eq!(payload, keep_body.then(|| json!(42)));
        assert_eq!(
            raw,
            if keep_body {
                json!({"result_payload":"42"})
            } else {
                json!({})
            }
        );
        assert_eq!(fingerprint, "fingerprint");
        tx.rollback().await.unwrap();
    }
}
