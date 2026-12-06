impl PgControlPlaneStore {
    // Plan from retained facts, never from a simulated mutation or trigger watermark.
    async fn prelock_run_and_native_projection_in_tx(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        run: Uuid,
        pending_input: Option<&Value>,
        pending_context: Option<&Value>,
        pending_output: Option<&Value>,
        deliveries: &[AppendRuntimeEventInput],
        mut hashes: std::collections::BTreeSet<String>,
    ) -> Result<()> {
        use futures_util::TryStreamExt;
        let (app, native): (Uuid, bool) = sqlx::query_as(r#"
            select f.application_id,(f.log_context is not null or $2) and a.application_type <> 'agent_logs'
            from flow_runs f join applications a on a.id=f.application_id where f.id=$1"#)
            .bind(run).bind(pending_context.is_some()).fetch_one(&mut **tx).await?;
        let locked = if native {
            lock_application_run_native_projection(tx, run).await?
        } else {
            None
        };
        sqlx::query("select id from flow_runs where id=$1 for no key update")
            .bind(run)
            .execute(&mut **tx)
            .await?;
        if native {
            let conversation = pending_context
                .and_then(|c| c["log_conversation_id"].as_str())
                .map(Uuid::parse_str)
                .transpose()?
                .or(locked);
            let members:Vec<Uuid> = sqlx::query_scalar("select $1::uuid union select run_id from application_run_log_conversation_runs($2,$3)").bind(run).bind(app).bind(conversation).fetch_all(&mut **tx).await?;
            hashes.extend(
                sqlx::query_scalar::<_, String>(
                    r#"
                select content_hash from runtime_canonical_contents where id in (
                    select runtime_merkle_closure(array(select content_id
                        from flow_run_canonical_content_refs where flow_run_id=any($1))))"#,
                )
                .bind(&members)
                .fetch_all(&mut **tx)
                .await?,
            );
            let pending_input = Self::pending_projection_source(tx, pending_input).await?;
            let pending_context = Self::pending_projection_source(tx, pending_context).await?;
            let pending_output = Self::pending_projection_source(tx, pending_output).await?;
            let mut runs = sqlx::query_as::<_, (Uuid, Value, Option<Value>, Value)>(
                r#"
                select id, runtime_original_json(input_payload,raw_json_payloads,'input_payload'),
                    runtime_original_json(log_context,raw_json_payloads,'log_context'),
                    runtime_original_json(output_payload,raw_json_payloads,'output_payload')
                from flow_runs where id=any($1)"#,
            )
            .bind(&members)
            .fetch(&mut **tx);
            while let Some((owner, input, context, output)) = runs.try_next().await? {
                let context = pending_context
                    .as_ref()
                    .filter(|_| owner == run)
                    .or(context.as_ref())
                    .unwrap_or(&Value::Null);
                if let Some(results) = context["tool_results"].as_array() {
                    for item in results {
                        Self::plan_native_item(item, &mut hashes)?;
                    }
                }
                for input in
                    std::iter::once(&input).chain(pending_input.as_ref().filter(|_| owner == run))
                {
                    for entry in application_run_conversation_contexts(input) {
                        Self::plan_native_message_hashes(
                            &json!({"content":entry.content}),
                            &mut hashes,
                        )?;
                    }
                    if let Some(message) = native_prompt_message(owner, input, context) {
                        Self::plan_native_message_hashes(&message, &mut hashes)?;
                    }
                }
                for output in
                    std::iter::once(&output).chain(pending_output.as_ref().filter(|_| owner == run))
                {
                    if let Some(answer) = application_conversation_answer_text(output) {
                        Self::plan_native_message_hashes(&json!({"content":answer}), &mut hashes)?;
                    }
                }
            }
            drop(runs);
            let mut items = sqlx::query_as::<_, (String, Value)>(r#"
                select 'item',runtime_event_original_payload(payload,raw_json_payloads,flow_run_id)
                from runtime_events where flow_run_id=any($1) and event_type='provider_output_item_done' and payload->'item' is not null
                union all select '_source_item',runtime_original_json(native_message,raw_json_payloads,'native_message')
                from application_run_conversation_message_items where flow_run_id=any($1) and source_occurrence_sequence is not null"#)
                .bind(&members).fetch(&mut **tx);
            while let Some((field, original)) = items.try_next().await? {
                if let Some(item) = original.get(field.as_str()) {
                    Self::plan_native_item(item, &mut hashes)?;
                }
            }
            drop(items);
            for event in deliveries
                .iter()
                .filter(|e| e.event_type == "provider_output_item_done")
            {
                if let Some(item) = Self::pending_projection_source(tx, Some(&event.payload))
                    .await?
                    .as_ref()
                    .and_then(|v| v.get("item"))
                {
                    Self::plan_native_item(item, &mut hashes)?;
                }
            }
        }
        Self::lock_merkle_hashes(tx, app, hashes).await
    }

    // Small ordinary originals come back in PostgreSQL JSONB member order;
    // Merkle originals and escaped lossless packets retain source order.
    async fn pending_projection_source(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        v: Option<&Value>,
    ) -> Result<Option<Value>> {
        let Some(v) = v else {
            return Ok(None);
        };
        if serde_json::to_vec(v)?.len() < 1024 && lossless_json_value(v)[1].is_null() {
            Ok(Some(
                sqlx::query_scalar("select $1::jsonb::json")
                    .bind(v)
                    .fetch_one(&mut **tx)
                    .await?,
            ))
        } else {
            Ok(Some(v.clone()))
        }
    }
    fn plan_native_item(
        item: &Value,
        hashes: &mut std::collections::BTreeSet<String>,
    ) -> Result<()> {
        Self::plan_native_message_hashes(
            &json!({"content":native_log_item_text(item),"_source_item":item}),
            hashes,
        )
    }
}
