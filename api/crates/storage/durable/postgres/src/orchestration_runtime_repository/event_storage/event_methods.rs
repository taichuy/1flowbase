struct LifecycleProjectionTransition<'a> {
    close_nodes: Option<&'static str>,
    status: domain::FlowRunStatus,
    output: &'a Value,
    error: Option<&'a Value>,
    finished_at: Option<OffsetDateTime>,
}

impl PgControlPlaneStore {
    async fn append_run_event(
        &self,
        input: &AppendRunEventInput,
    ) -> Result<domain::RunEventRecord> {
        self.append_run_event_with_id(input, Uuid::now_v7(), false)
            .await
    }

    async fn append_run_event_with_id(
        &self,
        input: &AppendRunEventInput,
        record_id: Uuid,
        historical_observation: bool,
    ) -> Result<domain::RunEventRecord> {
        let mut tx = self.pool().begin().await?;

        if historical_observation {
            // The scoped receipt proves this fact predates the terminal run.
            // Reconciliation may append its diagnostic projection afterwards;
            // ordinary event writers retain the existing open-run fence.
            sqlx::query("select id from flow_runs where id=$1 for no key update")
                .bind(input.flow_run_id)
                .fetch_one(&mut *tx)
                .await?;
        } else {
            lock_open_flow_run_for_event_append(&mut tx, input.flow_run_id).await?;
        }
        let scope_id = flow_run_scope_id_for_update(&mut tx, input.flow_run_id).await?;
        lock_flow_run_event_sequence(&mut tx, input.flow_run_id).await?;
        let next_sequence = next_event_sequence(&mut tx, input.flow_run_id).await?;
        let resume_timeline_description = resume_timeline_description(&input.payload);
        let row = sqlx::query(
            r#"
            insert into flow_run_events (
                id,
                scope_id,
                flow_run_id,
                node_run_id,
                sequence,
                event_type,
                payload,
                resume_timeline_description,
                resume_timeline_description_projected
            , raw_json_payloads) values ( $1, $2, $3, $4, $5, $6, ($7::jsonb -> 0), $8, true, jsonb_strip_nulls(jsonb_build_object('payload', ($7::jsonb -> 1))) )
            on conflict (id) do update set id=flow_run_events.id
            returning
                id,
                flow_run_id,
                node_run_id,
                sequence,
                event_type,
                runtime_original_json(payload, flow_run_events.raw_json_payloads, 'payload') as payload,
                created_at
            "#,
        )
        .bind(record_id)
        .bind(scope_id)
        .bind(input.flow_run_id)
        .bind(input.node_run_id)
        .bind(next_sequence)
        .bind(&input.event_type)
        .bind(lossless_json_parameter(&(&input.payload)))
        .bind(resume_timeline_description)
        .fetch_one(&mut *tx)
        .await?;
        let event = map_run_event_record(row);
        tx.commit().await?;
        Ok(event)
    }

    async fn append_run_events(
        &self,
        inputs: &[AppendRunEventInput],
    ) -> Result<Vec<domain::RunEventRecord>> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        if inputs
            .iter()
            .any(|input| input.flow_run_id != inputs[0].flow_run_id)
        {
            let mut records = Vec::with_capacity(inputs.len());
            for input in inputs {
                records.push(self.append_run_event(input).await?);
            }
            return Ok(records);
        }

        let mut tx = self.pool().begin().await?;

        lock_open_flow_run_for_event_append(&mut tx, inputs[0].flow_run_id).await?;
        lock_flow_run_event_sequence(&mut tx, inputs[0].flow_run_id).await?;
        let first_sequence = next_event_sequence(&mut tx, inputs[0].flow_run_id).await?;
        let scope_id = flow_run_scope_id_for_update(&mut tx, inputs[0].flow_run_id).await?;
        // PostgreSQL encodes the bind count as u16; each event binds 10 columns.
        const MAX_BATCH_ROWS: usize = u16::MAX as usize / 10;
        let mut records = Vec::with_capacity(inputs.len());
        for (chunk_index, chunk) in inputs.chunks(MAX_BATCH_ROWS).enumerate() {
            let mut builder = QueryBuilder::<Postgres>::new(
                r#"
                insert into flow_run_events (
                    id,
                    scope_id,
                    flow_run_id,
                    node_run_id,
                    sequence,
                    event_type,
                    payload,
                    resume_timeline_description,
                    resume_timeline_description_projected,
                    raw_json_payloads
                ) "#,
            );
            builder.push_values(chunk.iter().enumerate(), |mut row, (index, input)| {
                let (projection, originals) = lossless_json_columns("payload", &input.payload);
                row.push_bind(Uuid::now_v7())
                    .push_bind(scope_id)
                    .push_bind(input.flow_run_id)
                    .push_bind(input.node_run_id)
                    .push_bind(first_sequence + (chunk_index * MAX_BATCH_ROWS + index) as i64)
                    .push_bind(&input.event_type)
                    .push_bind(projection)
                    .push_bind(resume_timeline_description(&input.payload))
                    .push_bind(true)
                    .push_bind(originals);
            });
            builder.push(
                r#"
                returning
                    id,
                    flow_run_id,
                    node_run_id,
                    sequence,
                    event_type,
                    runtime_original_json(payload, flow_run_events.raw_json_payloads, 'payload') as payload,
                    created_at
                "#,
            );
            let rows = builder.build().fetch_all(&mut *tx).await?;
            records.extend(rows.into_iter().map(map_run_event_record));
        }
        tx.commit().await?;
        records.sort_by_key(|record| record.sequence);
        Ok(records)
    }

    async fn append_runtime_span(
        &self,
        input: &AppendRuntimeSpanInput,
    ) -> Result<domain::RuntimeSpanRecord> {
        self.append_runtime_span_with_id(input, Uuid::now_v7())
            .await
    }

    async fn append_runtime_span_with_id(
        &self,
        input: &AppendRuntimeSpanInput,
        record_id: Uuid,
    ) -> Result<domain::RuntimeSpanRecord> {
        let row = sqlx::query(
            r#"
            insert into runtime_spans (
                id,
                flow_run_id,
                node_run_id,
                parent_span_id,
                kind,
                name,
                status,
                capability_id,
                input_ref,
                output_ref,
                error_payload,
                metadata,
                started_at,
                finished_at
            ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
            on conflict (id) do update set id=runtime_spans.id
            returning
                id,
                flow_run_id,
                node_run_id,
                parent_span_id,
                kind,
                name,
                status,
                capability_id,
                input_ref,
                output_ref,
                error_payload,
                metadata,
                started_at,
                finished_at
            "#,
        )
        .bind(record_id)
        .bind(input.flow_run_id)
        .bind(input.node_run_id)
        .bind(input.parent_span_id)
        .bind(input.kind.as_str())
        .bind(&input.name)
        .bind(input.status.as_str())
        .bind(input.capability_id.as_deref())
        .bind(input.input_ref.as_deref())
        .bind(input.output_ref.as_deref())
        .bind(&input.error_payload)
        .bind(&input.metadata)
        .bind(input.started_at)
        .bind(input.finished_at)
        .fetch_one(self.pool())
        .await?;

        map_runtime_span_record(row)
    }

    async fn append_runtime_event(
        &self,
        input: &AppendRuntimeEventInput,
    ) -> Result<domain::RuntimeEventRecord> {
        self.append_runtime_event_with_id(input, Uuid::now_v7(), false)
            .await
    }

    async fn append_runtime_event_with_id(
        &self,
        input: &AppendRuntimeEventInput,
        record_id: Uuid,
        historical_observation: bool,
    ) -> Result<domain::RuntimeEventRecord> {
        let mut tx = self.pool().begin().await?;
        if native_projection_queue_event(&input.event_type) {
            lock_application_run_native_projection(&mut tx, input.flow_run_id).await?;
        }
        if historical_observation {
            // The scoped receipt proves this fact predates the terminal run.
            // Reconciliation may append its diagnostic projection afterwards;
            // ordinary event writers retain the existing open-run fence.
            sqlx::query("select id from flow_runs where id=$1 for no key update")
                .bind(input.flow_run_id)
                .fetch_one(&mut *tx)
                .await?;
        } else {
            lock_open_flow_run_for_event_append(&mut tx, input.flow_run_id).await?;
        }
        lock_flow_run_event_sequence(&mut tx, input.flow_run_id).await?;
        let next_sequence = next_runtime_event_sequence(&mut tx, input.flow_run_id).await?;
        if input.event_type == "provider_output_item_done" {
            let mut hashes = std::collections::BTreeSet::new();
            Self::plan_merkle_hashes(&input.payload, &mut hashes)?;
            Self::prelock_event_projection(
                &mut tx,
                std::slice::from_ref(input),
                &[record_id],
                next_sequence,
                hashes,
            )
            .await?;
        }
        observation_bodies::lock_native_batch(&mut tx, std::slice::from_ref(input)).await?;
        let (payload, observation_body_content_id, observation_body_manifest_id) =
            observation_bodies::archive_payload(&mut tx, input).await?;
        let row = sqlx::query(
            r#"
            insert into runtime_events (
                id,
                flow_run_id,
                node_run_id,
                span_id,
                parent_span_id,
                sequence,
                event_type,
                layer,
                source,
                trust_level,
                item_id,
                ledger_ref,
                payload,
                visibility,
                durability
            , raw_json_payloads, observation_body_content_id, observation_body_manifest_id) values ( $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, ($13::jsonb -> 0), $14, $15, jsonb_strip_nulls(jsonb_build_object('payload', ($13::jsonb -> 1))), $16, $17 )
            on conflict (id) do update set id=runtime_events.id
            returning
                id,
                flow_run_id,
                node_run_id,
                span_id,
                parent_span_id,
                sequence,
                event_type,
                layer,
                source,
                trust_level,
                item_id,
                ledger_ref,
                runtime_event_original_payload(payload, runtime_events.raw_json_payloads, flow_run_id) as payload,
                visibility,
                durability,
                created_at
            "#,
        )
        .bind(record_id)
        .bind(input.flow_run_id)
        .bind(input.node_run_id)
        .bind(input.span_id)
        .bind(input.parent_span_id)
        .bind(next_sequence)
        .bind(&input.event_type)
        .bind(input.layer.as_str())
        .bind(input.source.as_str())
        .bind(input.trust_level.as_str())
        .bind(input.item_id)
        .bind(input.ledger_ref.as_deref())
        .bind(if input.event_type == "provider_output_item_done" {Self::run_json_parameter(&mut tx,input.flow_run_id,"event",payload.as_ref()).await?} else {lossless_json_parameter(payload.as_ref())})
        .bind(input.visibility.as_str())
        .bind(input.durability.as_str())
        .bind(observation_body_content_id)
        .bind(observation_body_manifest_id)
        .fetch_one(&mut *tx)
        .await?;
        let event = map_runtime_event_record(row)?;
        if input.event_type == "provider_output_item_done" {
            Self::refresh_completed_output_projection(&mut tx, input.flow_run_id).await?;
        }
        tx.commit().await?;
        Ok(event)
    }

    async fn append_runtime_events(
        &self,
        inputs: &[AppendRuntimeEventInput],
    ) -> Result<Vec<domain::RuntimeEventRecord>> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        if inputs
            .iter()
            .any(|input| input.flow_run_id != inputs[0].flow_run_id)
        {
            let mut records = Vec::with_capacity(inputs.len());
            for input in inputs {
                records.push(self.append_runtime_event(input).await?);
            }
            return Ok(records);
        }

        let mut tx = self.pool().begin().await?;
        if inputs
            .iter()
            .any(|input| native_projection_queue_event(&input.event_type))
        {
            lock_application_run_native_projection(&mut tx, inputs[0].flow_run_id).await?;
        }
        lock_open_flow_run_for_event_append(&mut tx, inputs[0].flow_run_id).await?;
        lock_flow_run_event_sequence(&mut tx, inputs[0].flow_run_id).await?;
        let first_sequence = next_runtime_event_sequence(&mut tx, inputs[0].flow_run_id).await?;
        let mut hashes = std::collections::BTreeSet::new();
        for event in inputs {
            match event.event_type.as_str() {
                "provider_output_item_done" => {
                    Self::plan_merkle_hashes(&event.payload, &mut hashes)?
                }
                "node_started" | "node_finished" => {
                    if let Some(body) = observation_bodies::node_body(&event.payload) {
                        hashes.insert(canonical_runtime_json_identity(&body)?.0);
                    }
                }
                "provider_semantic_step" | "provider_protocol_observation" => {
                    if let Some(body) = event.payload.get("body") {
                        hashes.insert(canonical_runtime_json_identity(body)?.0);
                    }
                }
                _ => (),
            }
        }
        let ids: Vec<_> = inputs.iter().map(|_| Uuid::now_v7()).collect();
        Self::prelock_event_projection(&mut tx, inputs, &ids, first_sequence, hashes).await?;
        let mut ids = ids.chunks(MAX_BATCH_ROWS);
        observation_bodies::lock_native_batch(&mut tx, inputs).await?;
        // PostgreSQL encodes the bind count as u16; each event binds 18 columns.
        const MAX_BATCH_ROWS: usize = u16::MAX as usize / 18;
        let mut records = Vec::with_capacity(inputs.len());
        let mut sequence = first_sequence;
        for (chunk, ids) in inputs.chunks(MAX_BATCH_ROWS).zip(&mut ids) {
            let mut sequences = Vec::with_capacity(chunk.len());
            for input in chunk {
                sequences.push(sequence);
                sequence = sequence
                    .checked_add(1 + observation_bodies::occurrence_count(input)?)
                    .ok_or_else(|| anyhow!("runtime event sequence overflow"))?;
            }
            let mut builder = QueryBuilder::<Postgres>::new(
                r#"
                insert into runtime_events (
                    id,
                    flow_run_id,
                    node_run_id,
                    span_id,
                    parent_span_id,
                    sequence,
                    event_type,
                    layer,
                    source,
                    trust_level,
                    item_id,
                    ledger_ref,
                    payload,
                    visibility,
                    durability,
                    raw_json_payloads,
                    observation_body_content_id,
                    observation_body_manifest_id
                ) "#,
            );
            let mut archived = Vec::with_capacity(chunk.len());
            for input in chunk {
                let (payload, content, manifest) =
                    observation_bodies::archive_payload(&mut tx, input).await?;
                let columns = if input.event_type == "provider_output_item_done" {
                    let packet = Self::run_json_parameter(
                        &mut tx,
                        input.flow_run_id,
                        "event",
                        payload.as_ref(),
                    )
                    .await?
                    .ok_or_else(|| anyhow!("missing event payload packet"))?;
                    (
                        packet[0].clone(),
                        if packet[1].is_null() {
                            json!({})
                        } else {
                            json!({"payload":packet[1]})
                        },
                    )
                } else {
                    lossless_json_columns("payload", payload.as_ref())
                };
                archived.push((columns, content, manifest));
            }
            builder.push_values(
                chunk.iter().zip(archived.iter()).enumerate(),
                |mut row, (index, (input, ((projection, originals), content_id, manifest_id)))| {
                    row.push_bind(ids[index])
                        .push_bind(input.flow_run_id)
                        .push_bind(input.node_run_id)
                        .push_bind(input.span_id)
                        .push_bind(input.parent_span_id)
                        .push_bind(sequences[index])
                        .push_bind(&input.event_type)
                        .push_bind(input.layer.as_str())
                        .push_bind(input.source.as_str())
                        .push_bind(input.trust_level.as_str())
                        .push_bind(input.item_id)
                        .push_bind(input.ledger_ref.as_deref())
                        .push_bind(projection)
                        .push_bind(input.visibility.as_str())
                        .push_bind(input.durability.as_str())
                        .push_bind(originals)
                        .push_bind(*content_id)
                        .push_bind(*manifest_id);
                },
            );
            builder.push(
                r#"
                returning
                    id,
                    flow_run_id,
                    node_run_id,
                    span_id,
                    parent_span_id,
                    sequence,
                    event_type,
                    layer,
                    source,
                    trust_level,
                    item_id,
                    ledger_ref,
                    runtime_event_original_payload(payload, runtime_events.raw_json_payloads, flow_run_id) as payload,
                    visibility,
                    durability,
                    created_at
                "#,
            );
            let rows = builder.build().fetch_all(&mut *tx).await?;
            records.extend(
                rows.into_iter()
                    .map(map_runtime_event_record)
                    .collect::<Result<Vec<_>>>()?,
            );
        }
        if inputs
            .iter()
            .any(|input| input.event_type == "provider_output_item_done")
        {
            Self::refresh_completed_output_projection(&mut tx, inputs[0].flow_run_id).await?;
        }
        tx.commit().await?;
        records.sort_by_key(|record| record.sequence);
        Ok(records)
    }

    // Projection revisions, sticky conflicts and cross-run ownership are database facts,
    // not predictable decorations on the input. Expose pending observations under
    // the already-held conversation/run locks to the same read-only planner used by
    // the publisher. Roll back both preview events and their revision triggers before
    // acquiring any canonical lock. The real inserts reuse the same IDs and ranks.
    async fn stage_native_delivery(
        stage: &mut sqlx::Transaction<'_, Postgres>,
        e: &AppendRuntimeEventInput,
        id: Uuid,
        sequence: i64,
    ) -> Result<()> {
        let run = e.flow_run_id;
        // Preserve ordered source JSON (including NUL) without creating
        // CAS ownership. Only item presence is needed by the fact scan.
        let item = if e.payload.get("item").is_some() {
            json!({"item":{}})
        } else {
            json!({})
        };
        // Small inline events round-trip through JSONB; large events restore
        // the original member order from the Merkle document.
        let raw = serde_json::to_string(&e.payload)?;
        let packet = if raw.len() < 1024 {
            lossless_json_value(&e.payload)
        } else {
            json!([item, raw])
        };
        sqlx::query("insert into runtime_events(id,flow_run_id,node_run_id,sequence,event_type,layer,source,trust_level,payload,raw_json_payloads,visibility,durability) values($1,$2,$3,$4,$5,$6,$7,$8,$9::jsonb->0,jsonb_strip_nulls(jsonb_build_object('payload',$9::jsonb->1)),$10,$11) on conflict(id) do update set id=runtime_events.id").bind(id).bind(run).bind(e.node_run_id).bind(sequence).bind(&e.event_type).bind(e.layer.as_str()).bind(e.source.as_str()).bind(e.trust_level.as_str()).bind(packet).bind(e.visibility.as_str()).bind(e.durability.as_str()).execute(&mut **stage).await?;
        Ok(())
    }

    // Node UPDATE triggers also advance the owning run's message revision.
    async fn close_projection_nodes(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        runs: &[Uuid],
        status: &str,
        finished_at: Option<OffsetDateTime>,
    ) -> Result<()> {
        sqlx::query("update node_runs set status=$2, finished_at=coalesce(finished_at,$3) where flow_run_id=any($1) and status not in ('succeeded','failed','cancelled','skipped')")
            .bind(runs).bind(status).bind(finished_at).execute(&mut **tx).await?;
        Ok(())
    }

    async fn prelock_lifecycle_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        run: Uuid,
        transition: Option<LifecycleProjectionTransition<'_>>,
        deliveries: &[AppendRuntimeEventInput],
        ids: &[Uuid],
        mut hashes: std::collections::BTreeSet<String>,
    ) -> Result<()> {
        use sqlx::Acquire;
        anyhow::ensure!(
            ids.len() == deliveries.len(),
            "missing committed delivery identity"
        );
        for delivery in deliveries {
            if delivery.flow_run_id != run || delivery.event_type != "provider_output_item_done" {
                return Err(anyhow!(
                "terminal/waiting transaction accepts only same-run provider_output_item_done deliveries"
            ));
            }
        }
        if hashes.is_empty() && deliveries.is_empty() {
            return Ok(());
        }
        let (app,native):(Uuid,bool)=sqlx::query_as("select f.application_id,f.log_context is not null and a.application_type <> 'agent_logs' from flow_runs f join applications a on a.id=f.application_id where f.id=$1 for no key update of f").bind(run).fetch_one(&mut **tx).await?;
        if native {
            let mut stage = tx.begin().await?;
            let full_preview = transition.is_none();
            if let Some(t) = transition {
                sqlx::query("update flow_runs set status=$2, output_payload=$3::jsonb->0,
                    error_payload=$4::jsonb->0, finished_at=$5, updated_at=coalesce($5,now()),
                    raw_json_payloads=(raw_json_payloads-'output_payload'-'error_payload') ||
                    jsonb_strip_nulls(jsonb_build_object('output_payload',$3::jsonb->1,'error_payload',$4::jsonb->1)) where id=$1")
                    .bind(run).bind(t.status.as_str()).bind(Self::stage_run_json_parameter("output_payload", t.output)?)
                    .bind(t.error.map(|v| Self::stage_run_json_parameter("error_payload", v)).transpose()?).bind(t.finished_at).execute(&mut *stage).await?;
                if let Some(status) = t.close_nodes {
                    Self::close_projection_nodes(&mut stage, &[run], status, t.finished_at).await?;
                }
            }
            for (e, id) in deliveries.iter().zip(ids) {
                let sequence = next_runtime_event_sequence(&mut stage, run).await?;
                Self::stage_native_delivery(&mut stage, e, *id, sequence).await?;
            }
            let record = Self::fetch_application_run_projection_flow_run(&mut stage, run).await?;
            Self::native_projection_in_tx(&mut stage, &record, full_preview, Some(&mut hashes))
                .await?;
            stage.rollback().await?;
        }
        Self::lock_merkle_hashes(tx, app, hashes).await
    }

    async fn prelock_event_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        inputs: &[AppendRuntimeEventInput],
        ids: &[Uuid],
        mut sequence: i64,
        mut hashes: std::collections::BTreeSet<String>,
    ) -> Result<()> {
        use sqlx::Acquire;
        let run = inputs[0].flow_run_id;
        let has_output = inputs
            .iter()
            .any(|e| e.event_type == "provider_output_item_done");
        if !has_output && hashes.is_empty() {
            return Ok(());
        }
        let (app, needs_preview):(Uuid,bool)=sqlx::query_as("select f.application_id,f.log_context is not null and a.application_type <> 'agent_logs' from flow_runs f join applications a on a.id=f.application_id where f.id=$1").bind(run).fetch_one(&mut **tx).await?;
        if has_output && needs_preview {
            let mut stage = tx.begin().await?;
            for (e, id) in inputs.iter().zip(ids) {
                if e.event_type == "provider_output_item_done" {
                    Self::stage_native_delivery(&mut stage, e, *id, sequence).await?;
                }
                sequence = sequence
                    .checked_add(1 + observation_bodies::occurrence_count(e)?)
                    .ok_or_else(|| anyhow!("runtime event sequence overflow"))?;
            }
            let record = Self::fetch_application_run_projection_flow_run(&mut stage, run).await?;
            Self::native_projection_in_tx(&mut stage, &record, false, Some(&mut hashes)).await?;
            stage.rollback().await?;
        }
        Self::lock_merkle_hashes(tx, app, hashes).await
    }

    async fn append_runtime_item(
        &self,
        input: &AppendRuntimeItemInput,
    ) -> Result<domain::RuntimeItemRecord> {
        self.append_runtime_item_with_id(input, Uuid::now_v7())
            .await
    }

    async fn append_runtime_item_with_id(
        &self,
        input: &AppendRuntimeItemInput,
        record_id: Uuid,
    ) -> Result<domain::RuntimeItemRecord> {
        let row = sqlx::query(
            r#"
            insert into runtime_items (
                id,
                flow_run_id,
                span_id,
                kind,
                status,
                source_event_id,
                input_ref,
                output_ref,
                usage_ledger_id,
                trust_level
            ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            on conflict (id) do update set id=runtime_items.id
            returning
                id,
                flow_run_id,
                span_id,
                kind,
                status,
                source_event_id,
                input_ref,
                output_ref,
                usage_ledger_id,
                trust_level,
                created_at,
                updated_at
            "#,
        )
        .bind(record_id)
        .bind(input.flow_run_id)
        .bind(input.span_id)
        .bind(input.kind.as_str())
        .bind(input.status.as_str())
        .bind(input.source_event_id)
        .bind(input.input_ref.as_deref())
        .bind(input.output_ref.as_deref())
        .bind(input.usage_ledger_id)
        .bind(input.trust_level.as_str())
        .fetch_one(self.pool())
        .await?;

        map_runtime_item_record(row)
    }

    async fn append_context_projection(
        &self,
        input: &AppendContextProjectionInput,
    ) -> Result<domain::ContextProjectionRecord> {
        self.append_context_projection_with_id(input, Uuid::now_v7())
            .await
    }

    async fn append_context_projection_with_id(
        &self,
        input: &AppendContextProjectionInput,
        record_id: Uuid,
    ) -> Result<domain::ContextProjectionRecord> {
        let row = sqlx::query(
            r#"
            insert into runtime_context_projections (
                id,
                flow_run_id,
                node_run_id,
                llm_turn_span_id,
                projection_kind,
                merge_stage_ref,
                source_transcript_ref,
                source_item_refs,
                compaction_event_id,
                summary_version,
                model_input_ref,
                model_input_hash,
                compacted_summary_ref,
                previous_projection_id,
                token_estimate,
                provider_continuation_metadata
            ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            on conflict (id) do update set id=runtime_context_projections.id
            returning
                id,
                flow_run_id,
                node_run_id,
                llm_turn_span_id,
                projection_kind,
                merge_stage_ref,
                source_transcript_ref,
                source_item_refs,
                compaction_event_id,
                summary_version,
                model_input_ref,
                model_input_hash,
                compacted_summary_ref,
                previous_projection_id,
                token_estimate,
                provider_continuation_metadata,
                created_at
            "#,
        )
        .bind(record_id)
        .bind(input.flow_run_id)
        .bind(input.node_run_id)
        .bind(input.llm_turn_span_id)
        .bind(&input.projection_kind)
        .bind(input.merge_stage_ref.as_deref())
        .bind(input.source_transcript_ref.as_deref())
        .bind(&input.source_item_refs)
        .bind(input.compaction_event_id)
        .bind(input.summary_version.as_deref())
        .bind(&input.model_input_ref)
        .bind(&input.model_input_hash)
        .bind(input.compacted_summary_ref.as_deref())
        .bind(input.previous_projection_id)
        .bind(input.token_estimate)
        .bind(&input.provider_continuation_metadata)
        .fetch_one(self.pool())
        .await?;

        Ok(map_context_projection_record(row))
    }
}

// Mirrors enqueue_application_run_trace_refresh's structural event boundary.
// Token deltas have no shared queue/projection writes and avoid log-context reads.
fn native_projection_queue_event(event_type: &str) -> bool {
    matches!(
        event_type,
        "provider_output_item_done"
            | "provider_protocol_integrity"
            | "visible_internal_llm_tool_completed"
            | "visible_internal_llm_tool_failed"
    )
}

async fn lock_open_flow_run_for_event_append(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    flow_run_id: Uuid,
) -> Result<()> {
    let status = sqlx::query_scalar::<_, String>(
        "select status from flow_runs where id = $1 for no key update",
    )
    .bind(flow_run_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(ControlPlaneError::NotFound("flow_run"))?;
    if matches!(
        status.as_str(),
        "succeeded" | "incomplete" | "failed" | "cancelled"
    ) {
        return Err(ControlPlaneError::Conflict("flow_run_terminal").into());
    }
    Ok(())
}

fn resume_timeline_description(payload: &serde_json::Value) -> Option<&str> {
    ["resume_request_id", "callback_task_id"]
        .into_iter()
        .find_map(|key| {
            payload
                .get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.trim().is_empty())
        })
}
