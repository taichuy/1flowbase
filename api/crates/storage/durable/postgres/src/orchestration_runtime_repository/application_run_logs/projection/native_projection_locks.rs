#[derive(Default)]
struct PendingProjection<'a> {
    input: Option<&'a Value>,
    context: Option<&'a Value>,
    output: Option<&'a Value>,
}

impl PgControlPlaneStore {
    // Plan from retained facts, never from a simulated mutation or trigger watermark.
    async fn prelock_run_and_native_projection_in_tx(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        run: Uuid,
        PendingProjection {
            input: pending_input,
            context: pending_context,
            output: pending_output,
        }: PendingProjection<'_>,
        deliveries: &[AppendRuntimeEventInput],
        mut hashes: std::collections::BTreeSet<String>,
        exclusive: bool,
    ) -> Result<()> {
        use futures_util::TryStreamExt;
        let (app, native): (Uuid, bool) = sqlx::query_as(r#"
            select f.application_id,((f.log_context is not null and coalesce(f.log_context->>'protocol','') not in ('openai-chat-completions-v1','anthropic-messages-v1')) or $2) and a.application_type <> 'agent_logs'
            from flow_runs f join applications a on a.lifecycle_state = 'active' and a.id=f.application_id where f.id=$1"#)
            .bind(run).bind(pending_context.is_some()).fetch_optional(&mut **tx).await?.ok_or(ControlPlaneError::NotFound("flow_run"))?;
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
            // The conversation lock stabilizes membership. Only a full repair can
            // rewrite unrelated owners. Supersession also refreshes predecessors
            // after binding the new, as yet unprojected, member.
            let rebuild = pending_context.is_some()
                || Self::native_projection_needs_rebuild(tx, &members, run).await?;
            let planned = if rebuild {
                members.as_slice()
            } else {
                std::slice::from_ref(&run)
            };
            let mut keys = Vec::new();
            let pending_input = Self::pending_projection_source(tx, pending_input).await?;
            let pending_context = Self::pending_projection_source(tx, pending_context).await?;
            let pending_output = Self::pending_projection_source(tx, pending_output).await?;
            let mut sources = Vec::new();
            let mut event_cursors = Vec::new();
            let mut legacy_sources = Vec::new();
            let mut rebuild_sources = Vec::new();
            let mut runs = sqlx::query(include_str!("native_projection_lock_sources.sql"))
                .bind(planned)
                .bind(run)
                .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
                .bind(pending_context.is_some())
                .bind(pending_input.is_some())
                .bind(pending_output.is_some())
                .bind(rebuild)
                .fetch(&mut **tx);
            while let Some(row) = runs.try_next().await? {
                let owner: Uuid = row.try_get("id")?;
                sources.push(owner);
                event_cursors.push(row.try_get::<Option<i64>, _>("event_cursor")?);
                if !row.try_get::<bool, _>("valid")? {
                    rebuild_sources.push(owner);
                } else if !row.try_get::<bool, _>("owned")? {
                    legacy_sources.push(owner);
                }
                let input: Value = row.try_get("input")?;
                let context: Option<Value> = row.try_get("context")?;
                let output: Value = row.try_get("output")?;
                let context = pending_context
                    .as_ref()
                    .filter(|_| owner == run)
                    .or(context.as_ref())
                    .unwrap_or(&Value::Null);
                if let Some(results) = context["tool_results"].as_array() {
                    for item in results {
                        if let Some(call) = item.get("call_id").and_then(Value::as_str) {
                            keys.push(format!("result:{call}"));
                        }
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
            let mut items = sqlx::query_as::<_, (String, Uuid, Value)>(r#"
                select 'item',id,runtime_event_original_payload(payload,raw_json_payloads,flow_run_id)
                from unnest($1::uuid[],$2::bigint[]) s(owner,cursor) join runtime_events on flow_run_id=owner and (cursor is null or sequence>cursor) where event_type='provider_output_item_done' and payload->'item' is not null
                union all select '_source_item',id,case when raw_json_payloads ? 'native_message' then runtime_original_json(native_message,raw_json_payloads,'native_message') else native_message::json end
                from application_run_conversation_message_items where source_occurrence_sequence is not null and (flow_run_id=any($4) or (flow_run_id=any($3)
                    and (raw_json_payloads->'native_message'->'v') is distinct from '1'::jsonb and octet_length(native_message::text)>=128))"#)
                .bind(&sources).bind(&event_cursors).bind(&legacy_sources).bind(&rebuild_sources).fetch(&mut **tx);
            while let Some((field, id, original)) = items.try_next().await? {
                if let Some(item) = original.get(field.as_str()) {
                    if field == "item" {
                        keys.extend(native_output_key(item, Some(id)));
                    }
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
                    // A generated event id cannot overlap a previously committed event.
                    keys.extend(native_output_key(item, None));
                    Self::plan_native_item(item, &mut hashes)?;
                }
            }
            // Only message descriptors can be rewritten. Event, trace and callback
            // bodies remain protected by their durable owner references. An earlier
            // occurrence or a conflict can also rewrite the old key owner's siblings.
            let mut owners = planned.to_vec();
            if !rebuild && !keys.is_empty() {
                owners.extend(
                    sqlx::query_scalar::<_, Uuid>(
                        r#"
                    select distinct flow_run_id from application_run_conversation_message_items
                    where log_conversation_id=$1 and source_item_key=any($2)
                      and flow_run_id=any($3) and source_occurrence_sequence is not null"#,
                    )
                    .bind(conversation)
                    .bind(&keys)
                    .bind(&members)
                    .fetch_all(&mut **tx)
                    .await?,
                );
            }
            hashes.extend(sqlx::query_scalar::<_, String>(r#"
                select content_hash from runtime_canonical_contents where id in (
                    select runtime_merkle_closure(array(
                        select (ref #>> '{}')::uuid
                        from application_run_conversation_message_items mi,
                             lateral jsonb_path_query(mi.raw_json_payloads#>'{native_message,tree}','$.**.r') ref
                        where mi.flow_run_id=any($1) and mi.raw_json_payloads#>'{native_message,v}'='1'::jsonb
                    )))"#).bind(&owners).fetch_all(&mut **tx).await?);
        }
        Self::lock_merkle_hashes_in_mode(tx, app, hashes, exclusive).await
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
