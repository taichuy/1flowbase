// Reading and writing the run conversation message projection: lifecycle,
// paging, cursor probes and the row mapper. Derivation of the projected rows
// lives in run_conversation_projection_methods.rs.

// Bump when the projection derivation changes: the stored revision is prefixed
// with this version, so rows written by an older writer are never served as
// current.
const APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION: i32 = 7;

/// Roles that carry context rather than a conversation turn. They are projected
/// next to the paged items so the newest page never hides the context in force.
const APPLICATION_RUN_CONTEXT_ROLES: [&str; 2] = ["system", "developer"];

/// Context entries live outside the conversation sequence range. Adding or
/// removing a context entry therefore never shifts a conversation position, so
/// a cursor a client already holds keeps pointing at the same message.
const APPLICATION_RUN_CONTEXT_SEQUENCE_BASE: i64 = 1_000_000;

const APPLICATION_RUN_OUTPUT_SOURCE_PROVIDER_ITEM: &str = "provider_output_item";
const APPLICATION_RUN_OUTPUT_SOURCE_PERSISTED_ANSWER: &str = "persisted_answer";
const APPLICATION_RUN_OUTPUT_SOURCE_ERROR: &str = "error";
const APPLICATION_RUN_OUTPUT_SOURCE_NONE: &str = "none";

impl PgControlPlaneStore {
    /// Completed output and node fact boundaries refresh once per batch, never per token.
    async fn refresh_completed_output_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
    ) -> Result<()> {
        // Callers establish this order at entry before source-trigger queue writes.
        lock_application_run_native_projection(tx, flow_run_id).await?;
        let run = Self::fetch_application_run_projection_flow_run(tx, flow_run_id).await?;
        Self::upsert_application_run_log_summary_projection_for_flow_run(tx, &run).await?;
        // Completed output boundaries refresh retained message facts in the same transaction.
        Self::replace_application_run_conversation_message_items_projection(tx, &run).await?;
        Self::refresh_application_run_log_task_for_flow_run(tx, flow_run_id).await
    }

    async fn fetch_application_run_projection_flow_run(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
    ) -> Result<domain::FlowRunRecord> {
        let row = sqlx::query("select f.id, f.application_id, f.flow_id, f.flow_draft_id, f.compiled_plan_id, f.debug_session_id, f.flow_schema_version, f.document_hash, f.run_mode, f.target_node_id, f.title, f.status, runtime_original_json(f.input_payload,f.raw_json_payloads,'input_payload') as input_payload, runtime_original_json(f.output_payload,f.raw_json_payloads,'output_payload') as output_payload, runtime_original_json(f.error_payload,f.raw_json_payloads,'error_payload') as error_payload, f.created_by, (select account from users where id=f.created_by) as authorized_account, f.api_key_id, f.publication_version_id, f.external_user, f.external_conversation_id, f.external_trace_id, f.compatibility_mode, f.idempotency_key, f.started_at, f.finished_at, f.created_at, f.updated_at from flow_runs f where f.id=$1")
            .bind(flow_run_id).fetch_one(&mut **tx).await?;
        map_flow_run_record(row)
    }

    /// Returns whether the stored rows were replaced.
    async fn ensure_application_run_conversation_message_items_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run: &domain::FlowRunRecord,
    ) -> Result<bool> {
        if Self::application_run_conversation_message_items_projection_is_current(tx, flow_run.id)
            .await?
        {
            return Ok(false);
        }

        Self::replace_application_run_conversation_message_items_projection(tx, flow_run).await?;
        Ok(true)
    }

    /// Native freshness comes from atomically published progress. Unchanged rows
    /// retain their materialization revision; legacy rows still require matching
    /// watermarks. Missing progress and older versions take the full repair path.
    async fn application_run_conversation_message_items_projection_is_current(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
    ) -> Result<bool> {
        let revision =
            Self::application_run_conversation_message_watermark(tx, flow_run_id).await?;
        let current: bool = sqlx::query_scalar(
            r#"
            select case when exists(select 1 from flow_runs where id=$1 and (log_context is not null and coalesce(log_context->>'protocol','') not in ('openai-chat-completions-v1','anthropic-messages-v1')))
                then exists(select 1 from application_run_native_projection_progress p
                    join flow_runs f on f.id=p.flow_run_id where p.flow_run_id=$1
                        and p.projection_version=$2 and not p.invalidated
                        and p.source_revision=f.message_projection_revision)
                    and exists(select 1 from application_run_conversation_message_items
                        where flow_run_id=$1 and projection_version=$2)
                    and not exists(select 1 from application_run_conversation_message_items
                        where flow_run_id=$1 and projection_version<>$2)
                else (select coalesce(bool_and(source_revision is not distinct from $3),false)
                    from application_run_conversation_message_items
                    where flow_run_id=$1 and projection_version=$2)
                end
            "#,
        )
        .bind(flow_run_id)
        .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
        .bind(revision)
        .fetch_one(&mut **tx)
        .await?;
        Ok(current)
    }

    /// The revision a projection must carry to be current: the retained-fact
    /// watermark plus the writer version that produced the rows.
    async fn application_run_conversation_message_watermark(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
    ) -> Result<Option<String>> {
        let watermark: Option<String> =
            sqlx::query_scalar("select application_run_message_projection_watermark($1)")
                .bind(flow_run_id)
                .fetch_one(&mut **tx)
                .await?;
        Ok(watermark.map(|watermark| {
            format!(
                "v{}:{watermark}",
                APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION
            )
        }))
    }

    async fn replace_application_run_conversation_message_items_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run: &domain::FlowRunRecord,
    ) -> Result<()> {
        if Self::refresh_native_canonical_projection(tx, flow_run).await? {
            return Ok(());
        }
        Self::write_application_run_conversation_projection(tx, flow_run, None).await
    }

    // Shared lossless row encoding for full repair and new canonical tail rows.
    async fn insert_application_run_native_message_item(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
        scope_id: Uuid,
        revision: &Option<String>,
        sequence: i64,
        source_key: String,
        native: Value,
    ) -> Result<()> {
        let output_source = native
            .get("_log_output_source")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        let context_source = native
            .get("_log_context_source")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        sqlx::query(r#"insert into application_run_conversation_message_items(
            id,scope_id,application_id,flow_run_id,display_sequence,source_kind,role,content,
            native_message,detail_run_id,can_open_detail,is_current,status,started_at,finished_at,
            projection_version,log_conversation_id,source_item_key,
            output_source,context_source,source_revision, source_occurrence_sequence, raw_json_payloads)
            select md5(coalesce(log_context->>'log_conversation_id',id::text)||':'||$5)::uuid, $2, application_id, id, $3, 'current_run', $6, ($7::jsonb ->> 0), ($8::jsonb -> 0), case when $10::text is null then id else null end, $10::text is null, $10::text is null, case when $10::text is null then status else 'succeeded' end, started_at, finished_at, $4, (log_context->>'log_conversation_id')::uuid, case when ($8::jsonb -> 0) ? '_source_item' then $5 else null end, $9, $10, $11, (($8::jsonb -> 0)->>'_log_source_sequence')::bigint, jsonb_strip_nulls(jsonb_build_object('content', ($7::jsonb -> 1), 'native_message', ($8::jsonb -> 1))) from flow_runs where id=$1"#)
            .bind(flow_run_id).bind(scope_id).bind(sequence)
            .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION).bind(source_key)
            .bind(native.get("role").and_then(Value::as_str)).bind(lossless_text_parameter(&(native.get("content").and_then(Value::as_str))))
            .bind(Self::run_json_parameter(tx,flow_run_id,"native_message",&native).await?).bind(output_source).bind(context_source).bind(revision)
            .execute(&mut **tx).await?;
        Ok(())
    }

    fn plan_native_messages(
        items: &[(i64, String, Value)],
        hashes: &mut std::collections::BTreeSet<String>,
    ) -> Result<()> {
        for (_, _, v) in items {
            Self::plan_native_message_hashes(v, hashes)?;
        }
        Ok(())
    }
    async fn write_application_run_conversation_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run: &domain::FlowRunRecord,
        native_items: Option<Vec<(i64, String, Value)>>,
    ) -> Result<()> {
        Self::delete_application_run_conversation_message_items_projection(tx, flow_run.id).await?;

        let scope_id =
            sqlx::query_scalar::<_, Uuid>("select workspace_id from applications where lifecycle_state = 'active' and id = $1")
                .bind(flow_run.application_id)
                .fetch_one(&mut **tx)
                .await?;
        let revision =
            Self::application_run_conversation_message_watermark(tx, flow_run.id).await?;
        if let Some(items) = native_items {
            for (sequence, source_key, native) in items {
                Self::insert_application_run_native_message_item(
                    tx,
                    flow_run.id,
                    scope_id,
                    &revision,
                    sequence,
                    source_key,
                    native,
                )
                .await?;
            }
            return Ok(());
        }
        let contexts = application_run_conversation_contexts(&flow_run.input_payload);
        let llm_assistant_message =
            Self::application_run_conversation_llm_assistant_message(tx, flow_run.id).await?;
        let items = application_run_conversation_message_items_from_flow_run(
            flow_run,
            scope_id,
            contexts,
            llm_assistant_message,
        );

        for item in items {
            sqlx::query(
                r#"
                insert into application_run_conversation_message_items (
                    id,
                    scope_id,
                    application_id,
                    flow_run_id,
                    display_sequence,
                    source_kind,
                    role,
                    content,
                    query,
                    model,
                    answer,
                    native_message,
                    detail_run_id,
                    can_open_detail,
                    is_current,
                    status,
                    started_at,
                    finished_at,
                    projection_version,
                    created_at,
                    updated_at,
                    output_source,
                    context_source,
                    source_revision
                , raw_json_payloads) values ( $1, $2, $3, $4, $5, $6, $7, ($8::jsonb ->> 0), ($9::jsonb ->> 0), $10, ($11::jsonb ->> 0), ($12::jsonb -> 0), $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, jsonb_strip_nulls(jsonb_build_object('content', ($8::jsonb -> 1), 'query', ($9::jsonb -> 1), 'answer', ($11::jsonb -> 1), 'native_message', ($12::jsonb -> 1))) )
                "#,
            )
            .bind(
                sqlx::query_scalar::<_, Uuid>("select md5($1)::uuid")
                    .bind(format!(
                        "{}:legacy:{}",
                        item.flow_run_id, item.display_sequence
                    ))
                    .fetch_one(&mut **tx)
                    .await?,
            )
            .bind(item.scope_id)
            .bind(item.application_id)
            .bind(item.flow_run_id)
            .bind(item.display_sequence)
            .bind(item.source_kind)
            .bind(item.role)
            .bind(lossless_text_parameter(&(item.content)))
            .bind(lossless_text_parameter(&(item.query)))
            .bind(item.model)
            .bind(lossless_text_parameter(&(item.answer)))
            .bind(lossless_json_parameter(&(item.native_message)))
            .bind(item.detail_run_id)
            .bind(item.can_open_detail)
            .bind(item.is_current)
            .bind(item.status)
            .bind(item.started_at)
            .bind(item.finished_at)
            .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
            .bind(item.created_at)
            .bind(item.updated_at)
            .bind(item.output_source)
            .bind(item.context_source)
            .bind(&revision)
            .execute(&mut **tx)
            .await?;
        }

        Ok(())
    }

    async fn application_run_conversation_llm_assistant_message(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
    ) -> Result<Option<serde_json::Value>> {
        let rows = sqlx::query(
            r#"
            select runtime_original_json(debug_payload, node_run_records.raw_json_payloads, 'debug_payload') as debug_payload
            from node_run_records
            where flow_run_id = $1
              and node_type = 'llm'
              and status = 'succeeded'
            order by finished_at desc nulls last, started_at desc, id desc
            "#,
        )
        .bind(flow_run_id)
        .fetch_all(&mut **tx)
        .await?;

        for row in rows {
            let debug_payload: serde_json::Value = row.try_get("debug_payload")?;
            if let Some(message) =
                canonical_assistant_message(debug_payload.get("assistant_message"))
            {
                return Ok(Some(message));
            }
        }

        Ok(None)
    }

    async fn delete_application_run_conversation_message_items_projection(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        flow_run_id: Uuid,
    ) -> Result<()> {
        sqlx::query(
            r#"
            delete from application_run_conversation_message_items
            where flow_run_id = $1
            "#,
        )
        .bind(flow_run_id)
        .execute(&mut **tx)
        .await?;

        Ok(())
    }

    async fn list_application_run_conversation_message_items_page(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        input: ListApplicationRunConversationMessageItemsPageInput,
    ) -> Result<control_plane_contracts::ports::ApplicationRunConversationMessageItemsPage> {
        let limit = input.limit.clamp(1, 50);
        let total_count = self
            .application_run_conversation_message_items_count(application_id, flow_run_id)
            .await?;
        let contexts = self
            .application_run_conversation_context_items(application_id, flow_run_id)
            .await?;
        let output_state = self
            .application_run_conversation_output_state(application_id, flow_run_id)
            .await?;

        let mut rows = if let Some(before_sequence) = input.before_sequence {
            let sql = run_conversation_message_items_select_sql(
                "and display_sequence < $4",
                "display_sequence desc, id desc",
                "$5",
            );
            // SQL safety: Message-item SQL uses internal literal predicates, ordering and placeholders; all message selectors remain bound.
            sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(application_id)
                .bind(flow_run_id)
                .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
                .bind(before_sequence)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        } else if let Some(after_sequence) = input.after_sequence {
            let sql = run_conversation_message_items_select_sql(
                "and display_sequence > $4",
                "display_sequence asc, id asc",
                "$5",
            );
            sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(application_id)
                .bind(flow_run_id)
                .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
                .bind(after_sequence)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        } else {
            let sql = run_conversation_message_items_select_sql(
                "",
                "display_sequence desc, id desc",
                "$4",
            );
            sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(application_id)
                .bind(flow_run_id)
                .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
                .bind(limit)
                .fetch_all(self.pool())
                .await?
        };

        if input.before_sequence.is_some()
            || (input.before_sequence.is_none() && input.after_sequence.is_none())
        {
            rows.reverse();
        }

        let items = rows
            .into_iter()
            .map(map_application_run_conversation_message_item)
            .collect::<Result<Vec<_>>>()?;
        let first_sequence = items.first().map(|item| item.display_sequence);
        let last_sequence = items.last().map(|item| item.display_sequence);
        let has_before = match first_sequence {
            Some(sequence) => {
                self.application_run_conversation_message_item_sequence_exists(
                    application_id,
                    flow_run_id,
                    "display_sequence < $4",
                    sequence,
                )
                .await?
            }
            None => match input.after_sequence {
                Some(sequence) => {
                    self.application_run_conversation_message_item_sequence_exists(
                        application_id,
                        flow_run_id,
                        "display_sequence <= $4",
                        sequence,
                    )
                    .await?
                }
                None => false,
            },
        };
        let has_after = match last_sequence {
            Some(sequence) => {
                self.application_run_conversation_message_item_sequence_exists(
                    application_id,
                    flow_run_id,
                    "display_sequence > $4",
                    sequence,
                )
                .await?
            }
            None => match input.before_sequence {
                Some(sequence) => {
                    self.application_run_conversation_message_item_sequence_exists(
                        application_id,
                        flow_run_id,
                        "display_sequence >= $4",
                        sequence,
                    )
                    .await?
                }
                None => false,
            },
        };

        Ok(
            control_plane_contracts::ports::ApplicationRunConversationMessageItemsPage {
                items,
                contexts,
                output_state,
                total_count,
                has_before,
                has_after,
                before_cursor: has_before
                    .then(|| {
                        first_sequence.or_else(|| {
                            input
                                .after_sequence
                                .map(|sequence| sequence.saturating_add(1))
                        })
                    })
                    .flatten(),
                after_cursor: has_after
                    .then(|| {
                        last_sequence.or_else(|| {
                            input
                                .before_sequence
                                .map(|sequence| sequence.saturating_sub(1))
                        })
                    })
                    .flatten(),
                newest_sequence: last_sequence,
            },
        )
    }

    async fn application_run_conversation_message_items_count(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> Result<i64> {
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
            "{} select count(*)::bigint from task_message_items",
            application_run_task_message_items_cte(),
        )))
        .bind(application_id)
        .bind(flow_run_id)
        .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
        .fetch_one(self.pool())
        .await
        .map_err(Into::into)
    }

    /// Context entries are served beside the page, never inside it, so a full
    /// page of new turns cannot push the context out of reach.
    async fn application_run_conversation_context_items(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> Result<Vec<domain::ApplicationRunConversationContextItem>> {
        let rows = sqlx::query(
            r#"
            select m.id, m.flow_run_id, m.role, m.context_source, m.content,
                runtime_original_json(null,m.raw_json_payloads,'content')::text as content_original, m.display_sequence
            from application_run_conversation_message_items m
            join application_run_log_tasks t on t.application_id=m.application_id
                and m.flow_run_id=any(t.member_run_ids)
            where m.application_id = $1 and $2=any(t.member_run_ids)
              and m.projection_version = $3 and m.context_source is not null
              and m.flow_run_id=(select member from unnest(t.member_run_ids) with ordinality x(member,ord)
                  where exists(select 1 from application_run_conversation_message_items ctx
                      where ctx.flow_run_id=member and ctx.context_source is not null and ctx.projection_version=$3)
                  order by ord limit 1)
            order by array_position(t.member_run_ids,m.flow_run_id),m.display_sequence,m.id
            "#,
        )
        .bind(application_id)
        .bind(flow_run_id)
        .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
        .fetch_all(self.pool())
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(domain::ApplicationRunConversationContextItem {
                    id: row.try_get("id")?,
                    flow_run_id: row.try_get("flow_run_id")?,
                    role: row.try_get("role")?,
                    context_source: row.try_get("context_source")?,
                    content: original_required_text(&row, "content")?,
                    display_sequence: row.try_get("display_sequence")?,
                })
            })
            .collect()
    }

    async fn application_run_conversation_output_state(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> Result<Option<domain::ApplicationRunConversationOutputState>> {
        let row = sqlx::query(
            r#"
            select
                f.id as flow_run_id,
                f.status,
                coalesce(s.call_kind, 'generate') as call_kind,
                f.log_context->>'request_kind' as request_kind,
                -- The state reports where the visible answer came from: a
                -- stored answer outranks tool-call items, which are output
                -- items but not an answer.
                coalesce(max(case m.output_source
                    when 'persisted_answer' then 3
                    when 'provider_output_item' then 2
                    when 'error' then 1
                    when 'none' then 0
                end), 0) as output_rank,
                count(*) filter (where m.output_source = 'provider_output_item')::bigint
                    as output_item_count
            from flow_runs f
            left join application_run_log_summaries s on s.flow_run_id = f.id
            left join application_run_conversation_message_items m
                on m.flow_run_id = f.id
               and m.projection_version = $3
            where f.application_id = $1
              and f.id = $2
            group by f.id, f.status, s.call_kind, f.log_context
            "#,
        )
        .bind(application_id)
        .bind(flow_run_id)
        .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
        .fetch_optional(self.pool())
        .await?;

        row.map(|row| {
            let output_rank: i32 = row.try_get("output_rank")?;
            Ok(domain::ApplicationRunConversationOutputState {
                flow_run_id: row.try_get("flow_run_id")?,
                status: row.try_get("status")?,
                call_kind: row.try_get("call_kind")?,
                request_kind: row.try_get("request_kind")?,
                output_source: application_run_output_source_from_rank(output_rank).to_string(),
                output_item_count: row.try_get("output_item_count")?,
            })
        })
        .transpose()
    }

    async fn get_application_run_conversation_current_item(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> Result<Option<domain::ApplicationRunConversationMessageItem>> {
        let row = sqlx::query(
            r#"
            select
                flow_runs.id as id,
                applications.workspace_id as scope_id,
                flow_runs.application_id,
                flow_runs.id as flow_run_id,
                0::bigint as display_sequence,
                'current_run'::text as source_kind,
                null::text as role,
                null::text as content,
                case when (flow_runs.log_context is not null and coalesce(flow_runs.log_context->>'protocol','') not in ('openai-chat-completions-v1','anthropic-messages-v1')) then recovered.input_text
                else coalesce(
                    nullif(btrim(original.input_payload #>> '{query}'), ''),
                    nullif(btrim(original.input_payload #>> '{input_text}'), ''),
                    nullif(btrim(original.input_payload #>> '{node-start,query}'), ''),
                    nullif(btrim(original.input_payload #>> '{node-start,question}'), ''),
                    nullif(btrim(original.input_payload #>> '{node-start,prompt}'), ''),
                    nullif(btrim(original.input_payload #>> '{node-start,message}'), ''),
                    nullif(btrim(original.input_payload #>> '{node-start,input}'), ''),
                    nullif(btrim(original.input_payload #>> '{start,query}'), ''),
                    nullif(btrim(original.input_payload #>> '{start,question}'), ''),
                    nullif(btrim(original.input_payload #>> '{start,prompt}'), ''),
                    nullif(btrim(original.input_payload #>> '{start,message}'), ''),
                    nullif(btrim(original.input_payload #>> '{start,input}'), '')
                ) end as query,
                recovered.input_original as query_original,
                recovered.input_raw_source as query_raw_source,
                recovered.input_raw_path as query_raw_path,
                recovered.input_raw_mode as query_raw_mode,
                coalesce(
                    nullif(btrim(original.input_payload #>> '{model}'), ''),
                    nullif(btrim(original.input_payload #>> '{node-start,model}'), ''),
                    nullif(btrim(original.input_payload #>> '{start,model}'), '')
                ) as model,
                coalesce(
                    case when jsonb_typeof(original.output_payload -> 'answer') = 'string'
                        then nullif(btrim(original.output_payload #>> '{answer}'), '') end,
                    case when jsonb_typeof(original.output_payload -> 'answer') = 'object'
                        then nullif(btrim(original.output_payload #>> '{answer,preview}'), '') end,
                    case when jsonb_typeof(original.output_payload -> 'text') = 'string'
                        then nullif(btrim(original.output_payload #>> '{text}'), '') end,
                    case when jsonb_typeof(original.output_payload -> 'output') = 'string'
                        then nullif(btrim(original.output_payload #>> '{output}'), '') end,
                    case when jsonb_typeof(original.output_payload -> 'content') = 'string'
                        then nullif(btrim(original.output_payload #>> '{content}'), '') end,
                    case when jsonb_typeof(original.output_payload -> 'message') = 'string'
                        then nullif(btrim(original.output_payload #>> '{message}'), '') end,
                    nullif(btrim(original.error_payload #>> '{error,message}'), '')
                ) as answer,
                flow_runs.id as detail_run_id,
                true as can_open_detail,
                true as is_current,
                flow_runs.status,
                flow_runs.started_at,
                flow_runs.finished_at,
                $3::integer as projection_version,
                flow_runs.created_at,
                flow_runs.updated_at,
                case
                    when jsonb_typeof(original.output_payload -> 'answer') = 'string'
                      or jsonb_typeof(original.output_payload -> 'text') = 'string'
                      or jsonb_typeof(original.output_payload -> 'output') = 'string'
                      or jsonb_typeof(original.output_payload -> 'content') = 'string'
                      or jsonb_typeof(original.output_payload -> 'message') = 'string'
                    then 'persisted_answer'
                    when nullif(btrim(original.error_payload #>> '{error,message}'), '') is not null
                    then 'error'
                    else 'none'
                end as output_source
            from flow_runs
            cross join lateral (select runtime_search_projection(flow_runs.input_payload,flow_runs.raw_json_payloads,'input_payload') as input_payload,
                runtime_search_projection(flow_runs.output_payload,flow_runs.raw_json_payloads,'output_payload') as output_payload,
                runtime_search_projection(flow_runs.error_payload,flow_runs.raw_json_payloads,'error_payload') as error_payload offset 0) original
            join applications on applications.lifecycle_state = 'active' and applications.id = flow_runs.application_id
            left join lateral application_run_log_task_user_input_source(
                case when (flow_runs.log_context is not null and coalesce(flow_runs.log_context->>'protocol','') not in ('openai-chat-completions-v1','anthropic-messages-v1'))
                    and (flow_runs.log_context->>'log_task_run_id' is null
                        or flow_runs.log_context->>'log_task_run_id'=flow_runs.id::text)
                    then flow_runs.id end
            ) recovered on true
            where flow_runs.application_id = $1
              and flow_runs.id = $2
            "#,
        )
        .bind(application_id)
        .bind(flow_run_id)
        .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
        .fetch_optional(self.pool())
        .await?;

        row.map(|row| {
            let mut item = map_application_run_conversation_message_item(row)?;
            if item.output_source.as_deref() == Some(APPLICATION_RUN_OUTPUT_SOURCE_ERROR) {
                item.answer = None;
            }
            Ok(item)
        })
        .transpose()
    }

    async fn application_run_conversation_message_item_sequence_exists(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        display_sequence_filter: &'static str,
        display_sequence: i64,
    ) -> Result<bool> {
        let sql = format!(
            "{} select exists(select 1 from task_message_items where {})",
            application_run_task_message_items_cte(),
            display_sequence_filter.replace("display_sequence", "task_sequence"),
        );

        let exists = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(application_id)
            .bind(flow_run_id)
            .bind(APPLICATION_RUN_CONVERSATION_MESSAGE_ITEM_PROJECTION_VERSION)
            .bind(display_sequence)
            .fetch_one(self.pool())
            .await?;
        Ok(exists)
    }
}

fn application_run_output_source_from_rank(rank: i32) -> &'static str {
    match rank {
        3 => APPLICATION_RUN_OUTPUT_SOURCE_PERSISTED_ANSWER,
        2 => APPLICATION_RUN_OUTPUT_SOURCE_PROVIDER_ITEM,
        1 => APPLICATION_RUN_OUTPUT_SOURCE_ERROR,
        _ => APPLICATION_RUN_OUTPUT_SOURCE_NONE,
    }
}

// The business chat reads one stable task anchor, never the provider-item
// stream. The native projection stays retained for trace readers. A final
// answer carries its actual source run while detail opens the owning task.
fn application_run_task_message_items_cte() -> &'static str {
    r#"with task_message_items as (
        select t.id, t.scope_id, t.application_id,
            coalesce(t.final_output_run_id,t.id) as flow_run_id,
            0::bigint as task_sequence, 'business_turn'::text as source_kind,
            null::text as role, null::text as content,
            coalesce(recovered.input_text,t.user_input) as query,
            t.compatibility_mode='openai-chat-completions-v1' as is_chat,
            coalesce((select m.model from application_run_conversation_message_items m
                where m.flow_run_id=coalesce(t.final_output_run_id,t.id) and m.model is not null
                order by m.is_current desc,m.display_sequence desc limit 1),t.requested_model_id) as model,
            case when t.outcome='final_answer_observed' then t.final_output
                when t.projection_settled_at is not null then t.projection_output
                when t.status='waiting_callback' then 'waiting_callback' end as answer,
            t.id as detail_run_id, true as can_open_detail, true as is_current,
            t.status, t.started_at, t.finished_at, $3::integer as projection_version,
            t.created_at,t.updated_at,
            jsonb_strip_nulls(jsonb_build_object('query',recovered.input_original)) as raw_json_payloads,
            recovered.input_raw_source as query_raw_source,
            recovered.input_raw_path as query_raw_path,
            recovered.input_raw_mode as query_raw_mode,
            case when t.outcome='final_answer_observed' and t.final_output is not null
                then 'persisted_answer'
                when t.projection_settled_at is not null and t.projection_output_source='observed_output'
                    then 'provider_output_item'
                when t.projection_settled_at is not null then 'projection_timeout'
                when t.status='waiting_callback' then 'waiting_callback'
                else 'none' end as output_source
        from application_run_log_tasks t
        left join lateral application_run_log_task_user_input_source(t.id) recovered on true
        where t.application_id=$1 and $2=any(t.member_run_ids)
    )"#
}

fn run_conversation_message_items_select_sql(
    cursor_filter: &str,
    order_by: &str,
    limit_placeholder: &str,
) -> String {
    format!(
        r#"{}
        select id,scope_id,application_id,flow_run_id,task_sequence as display_sequence,
            source_kind,role,content,query,model,answer,detail_run_id,can_open_detail,
            runtime_original_json(null,raw_json_payloads,'content')::text as content_original,
            runtime_original_json(null,raw_json_payloads,'query')::text as query_original,
            query_raw_source,query_raw_path,query_raw_mode,
            -- Only hydrate returned Chat anchors, never count/cursor probes or member runs.
            -- A raw query path already carries the original input, including history.
            is_chat,
            case when is_chat and query is not null and (query_raw_source is null
                    or query_raw_path[array_length(query_raw_path,1)] is distinct from 'query')
                then (select runtime_original_json(f.input_payload,f.raw_json_payloads,'input_payload')::text
                      from flow_runs f where f.id=task_message_items.detail_run_id)
            end as chat_input,
            runtime_original_json(null,raw_json_payloads,'answer')::text as answer_original,
            is_current,status,started_at,finished_at,projection_version,created_at,updated_at,
            output_source
        from task_message_items where true {}
        order by {} limit {limit_placeholder}"#,
        application_run_task_message_items_cte(),
        cursor_filter.replace("display_sequence", "task_sequence"),
        order_by.replace("display_sequence", "task_sequence"),
    )
}

fn map_application_run_conversation_message_item(
    row: sqlx::postgres::PgRow,
) -> Result<domain::ApplicationRunConversationMessageItem> {
    Ok(domain::ApplicationRunConversationMessageItem {
        id: row.try_get("id")?,
        scope_id: row.try_get("scope_id")?,
        application_id: row.try_get("application_id")?,
        flow_run_id: row.try_get("flow_run_id")?,
        display_sequence: row.try_get("display_sequence")?,
        source_kind: row.try_get("source_kind")?,
        role: row.try_get("role")?,
        content: original_optional_text(&row, "content")?,
        query: application_run_log_message_query(&row)?,
        model: row.try_get("model")?,
        answer: original_optional_text(&row, "answer")?,
        detail_run_id: row.try_get("detail_run_id")?,
        can_open_detail: row.try_get("can_open_detail")?,
        is_current: row.try_get("is_current")?,
        status: row.try_get("status")?,
        started_at: row.try_get("started_at")?,
        finished_at: row.try_get("finished_at")?,
        projection_version: row.try_get("projection_version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        output_source: row.try_get("output_source")?,
    })
}
