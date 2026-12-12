#[path = "trace_projection/pages.rs"]
pub(crate) mod trace_pages;

impl PgControlPlaneStore {
    async fn list_application_run_trace_node_run_sections(
        &self,
        flow_run_id: Uuid,
        node_run_ids: Vec<Uuid>,
        section: &str,
    ) -> Result<Vec<domain::NodeRunRecord>> {
        if !matches!(
            section,
            "input_payload" | "debug_payload" | "output_payload"
        ) {
            anyhow::bail!("invalid trace payload section");
        }
        let mut nodes =
            list_node_run_metadata_for_flow_run(self, flow_run_id, &node_run_ids).await?;
        let sections = if section == "output_payload" {
            vec![section, "error_payload"]
        } else {
            vec![section]
        };
        let details = sqlx::query(
            r#"
            select detail.node_run_id, detail.section,
                runtime_original_json(detail.payload,detail.raw_json_payloads,detail.section) as payload
            from node_run_details detail
            join node_runs directory on directory.id=detail.node_run_id
            where directory.flow_run_id=$1 and detail.node_run_id=any($2)
                and detail.section=any($3)
            "#,
        )
        .bind(flow_run_id)
        .bind(node_run_ids)
        .bind(sections)
        .fetch_all(self.pool())
        .await?;
        let mut by_id = std::collections::HashMap::new();
        for detail in details {
            let id: Uuid = detail.get("node_run_id");
            let field: String = detail.get("section");
            let payload: Option<Value> = detail.get("payload");
            by_id.insert((id, field), payload);
        }
        for node in &mut nodes {
            let payload = by_id.remove(&(node.id, section.to_owned())).flatten();
            match section {
                "input_payload" => node.input_payload = payload.unwrap_or_else(|| json!({})),
                "debug_payload" => node.debug_payload = payload.unwrap_or_else(|| json!({})),
                "output_payload" => {
                    node.output_payload = payload.unwrap_or_else(|| json!({}));
                    node.error_payload = by_id.remove(&(node.id, "error_payload".into())).flatten();
                }
                _ => unreachable!("section checked above"),
            }
        }
        Ok(nodes)
    }

    async fn get_application_run_trace_projection_source_watermark(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
    ) -> Result<Option<String>> {
        let Some(flow_run) = sqlx::query(
            r#"
            select
                id,
                application_id,
                external_conversation_id,
                external_user,
                api_key_id,
                compatibility_mode,
                started_at,
                updated_at
            from flow_runs
            where application_id = $1
              and id = $2
            "#,
        )
        .bind(application_id)
        .bind(flow_run_id)
        .fetch_optional(self.pool())
        .await?
        else {
            return Ok(None);
        };

        let flow_run_updated_at: OffsetDateTime = flow_run.get("updated_at");
        let node_run_count =
            sqlx::query_scalar::<_, i64>("select count(*) from node_runs where flow_run_id = $1")
                .bind(flow_run_id)
                .fetch_one(self.pool())
                .await?;
        let callback_task_count = sqlx::query_scalar::<_, i64>(
            "select count(*) from flow_run_callback_tasks where flow_run_id = $1",
        )
        .bind(flow_run_id)
        .fetch_one(self.pool())
        .await?;
        let event_count = sqlx::query_scalar::<_, i64>(
            "select count(*) from flow_run_events where flow_run_id = $1",
        )
        .bind(flow_run_id)
        .fetch_one(self.pool())
        .await?;
        let external_conversation_id: Option<String> = flow_run.get("external_conversation_id");
        let external_user: Option<String> = flow_run.get("external_user");
        let api_key_id: Option<Uuid> = flow_run.get("api_key_id");
        let compatibility_mode: Option<String> = flow_run.get("compatibility_mode");
        let stitched_trace_count = if let (Some(external_conversation_id), Some(external_user)) = (
            external_conversation_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty()),
            external_user
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty()),
        ) {
            let current_started_at: OffsetDateTime = flow_run.get("started_at");

            sqlx::query_scalar::<_, i64>(
                r#"
                select count(*)
                from flow_runs prior
                where prior.application_id = $1
                  and prior.external_conversation_id = $2
                  and prior.id <> $3
                  and prior.started_at < $4
                  and prior.external_user = $5
                  and prior.api_key_id is not distinct from $6
                  and prior.compatibility_mode is not distinct from $7
                  and prior.status in ('cancelled', 'waiting_callback')
                  and (
                      prior.import_job_id is null
                      or exists (
                          select 1
                          from run_archive_import_jobs prior_import_jobs
                          where prior_import_jobs.id = prior.import_job_id
                            and prior_import_jobs.status = 'succeeded'
                      )
                  )
                  and not exists (
                      select 1
                      from flow_runs boundary
                      where boundary.application_id = prior.application_id
                        and boundary.external_conversation_id = prior.external_conversation_id
                        and boundary.external_user = prior.external_user
                        and boundary.api_key_id is not distinct from prior.api_key_id
                        and boundary.compatibility_mode is not distinct from prior.compatibility_mode
                        and boundary.id <> $3
                        and boundary.started_at > prior.started_at
                        and boundary.started_at < $4
                        and boundary.status in ('succeeded', 'failed')
                        and (
                            boundary.import_job_id is null
                            or exists (
                                select 1
                                from run_archive_import_jobs boundary_import_jobs
                                where boundary_import_jobs.id = boundary.import_job_id
                                  and boundary_import_jobs.status = 'succeeded'
                            )
                        )
                  )
                "#,
            )
            .bind(application_id)
            .bind(external_conversation_id)
            .bind(flow_run_id)
            .bind(current_started_at)
            .bind(external_user)
            .bind(api_key_id)
            .bind(compatibility_mode.as_deref())
            .fetch_one(self.pool())
            .await?
        } else {
            0
        };
        let subagent_trace_count = if let Some(external_conversation_id) = external_conversation_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .filter(|_| compatibility_mode.as_deref() == Some("anthropic-messages-v1"))
        {
            sqlx::query_scalar::<_, i64>(
                r#"
                with agent_calls as (
                    select
                        callback_tasks.id as callback_task_id,
                        callback_tasks.created_at,
                        callback_tasks.completed_at,
                        coalesce(
                            agent_tool_calls.tool_call ->> 'id',
                            agent_tool_calls.tool_call ->> 'tool_call_id',
                            agent_tool_calls.tool_call ->> 'call_id',
                            md5(agent_tool_calls.tool_call::text)
                        ) as tool_call_key,
                        agent_tool_calls.tool_call #>> '{arguments,prompt}' as prompt
                    from flow_run_callback_tasks callback_tasks
                    cross join lateral jsonb_array_elements(
                        coalesce(runtime_search_projection(callback_tasks.request_payload,callback_tasks.raw_json_payloads,'request_payload') -> 'tool_calls', '[]'::jsonb)
                    ) as agent_tool_calls(tool_call)
                    where callback_tasks.flow_run_id = $3
                      and callback_tasks.callback_kind = 'llm_tool_calls'
                      and agent_tool_calls.tool_call ->> 'name' = 'Agent'
                      and nullif(trim(agent_tool_calls.tool_call #>> '{arguments,prompt}'), '') is not null
                ),
                matched_agent_calls as (
                    select
                        agent_calls.callback_task_id,
                        agent_calls.tool_call_key,
                        count(candidate.id)::bigint as candidate_count
                    from agent_calls
                    left join flow_runs candidate
                      on candidate.application_id = $1
                     and candidate.id <> $3
                     and candidate.external_conversation_id = $2
                     and candidate.external_user is not distinct from $4
                     and candidate.api_key_id is not distinct from $5
                     and candidate.compatibility_mode is not distinct from $6
                     and candidate.compatibility_mode = 'anthropic-messages-v1'
                     and candidate.started_at >= agent_calls.created_at
                     and (
                         agent_calls.completed_at is null
                         or candidate.started_at <= agent_calls.completed_at
                     )
                     and coalesce(
                         candidate.input_payload #>> '{node-start,query}',
                         candidate.input_payload #>> '{start,query}',
                         candidate.input_payload #>> '{query}',
                         ''
                     ) = agent_calls.prompt
                     and (
                         position('cc_is_subagent=true' in coalesce(
                             runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{node-start,system}',
                             runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{start,system}',
                             runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{system}',
                             ''
                         )) > 0
                         or (
                             position('Agent threads always have their cwd reset between bash calls' in coalesce(
                                 runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{node-start,system}',
                                 runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{start,system}',
                                 runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{system}',
                                 ''
                             )) > 0
                             and position('the parent agent reads your text output' in coalesce(
                                 runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{node-start,system}',
                                 runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{start,system}',
                                 runtime_search_projection(candidate.input_payload,candidate.raw_json_payloads,'input_payload') #>> '{system}',
                                 ''
                             )) > 0
                         )
                     )
                     and (
                         candidate.import_job_id is null
                         or exists (
                             select 1
                             from run_archive_import_jobs import_jobs
                             where import_jobs.id = candidate.import_job_id
                               and import_jobs.status = 'succeeded'
                         )
                     )
                    group by agent_calls.callback_task_id, agent_calls.tool_call_key
                )
                select count(*)::bigint
                from matched_agent_calls
                where candidate_count = 1
                "#,
            )
            .bind(application_id)
            .bind(external_conversation_id)
            .bind(flow_run_id)
            .bind(external_user.as_deref())
            .bind(api_key_id)
            .bind(compatibility_mode.as_deref())
            .fetch_one(self.pool())
            .await?
        } else {
            0
        };

        let base = control_plane_contracts::trace_projection_source_watermark_from_counts(
            flow_run_updated_at,
            usize::try_from(node_run_count)
                .map_err(|_| anyhow!("node_run_count must fit usize"))?,
            usize::try_from(callback_task_count)
                .map_err(|_| anyhow!("callback_task_count must fit usize"))?,
            usize::try_from(event_count).map_err(|_| anyhow!("event_count must fit usize"))?,
            usize::try_from(stitched_trace_count)
                .map_err(|_| anyhow!("stitched_trace_count must fit usize"))?,
            usize::try_from(subagent_trace_count)
                .map_err(|_| anyhow!("subagent_trace_count must fit usize"))?,
        );
        let states =
            sqlx::query("select id,status,finished_at from node_runs where flow_run_id=$1")
                .bind(flow_run_id)
                .fetch_all(self.pool())
                .await?
                .into_iter()
                .map(|row| (row.get("id"), row.get("status"), row.get("finished_at")))
                .collect::<Vec<_>>();
        let base =
            control_plane_contracts::persistence_projection::trace_projection_node_state_watermark(
                base, &states,
            );
        let messages = self
            .application_run_native_trace_messages(application_id, flow_run_id)
            .await?;
        let base = control_plane_contracts::persistence_projection::trace_projection_native_message_watermark(base,&messages);
        let (task_rounds, child_tasks, task_outputs) = self
            .task_trace_source_counts(application_id, flow_run_id, messages.len())
            .await?;
        Ok(Some(
            control_plane_contracts::persistence_projection::trace_projection_task_watermark(
                base,
                task_rounds,
                child_tasks,
                task_outputs,
            ),
        ))
    }

    async fn replace_application_run_trace_projection(
        &self,
        input: &ReplaceApplicationRunTraceProjectionInput,
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        let scope_id =
            trace_projection_flow_run_scope_id_for_update(&mut tx, input.flow_run_id).await?;

        trace_pages::restore(&mut tx, input.flow_run_id, scope_id).await?;
        trace_projection_write::write_projection(&mut tx, scope_id, input).await?;

        upsert_application_run_trace_projection_status_in_tx(
            &mut tx,
            &UpsertApplicationRunTraceProjectionStatusInput {
                flow_run_id: input.flow_run_id,
                projection_version: input.projection_version,
                status: domain::ApplicationRunTraceProjectionStatus::Succeeded,
                source_watermark: input.source_watermark.clone(),
                attempt_count: 1,
                last_attempt_at: Some(OffsetDateTime::now_utc()),
                last_success_at: Some(OffsetDateTime::now_utc()),
                diagnostic: None,
            },
            scope_id,
            true,
        )
        .await?;

        tx.commit().await?;
        Ok(())
    }

    async fn upsert_application_run_trace_projection_status(
        &self,
        input: &UpsertApplicationRunTraceProjectionStatusInput,
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        let scope_id =
            trace_projection_flow_run_scope_id_for_update(&mut tx, input.flow_run_id).await?;
        upsert_application_run_trace_projection_status_in_tx(&mut tx, input, scope_id, false)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn get_application_run_trace_projection_status(
        &self,
        flow_run_id: Uuid,
        projection_version: i32,
    ) -> Result<Option<domain::ApplicationRunTraceProjectionStatusRecord>> {
        let row = sqlx::query(
            r#"
            select
                flow_run_id,
                projection_version,
                status,
                source_watermark,
                attempt_count,
                last_attempt_at,
                last_success_at,
                last_error_code,
                last_error_stage,
                last_error_source_kind,
                last_error_source_locator,
                last_error_message,
                last_error_ref,
                retriable,
                created_at,
                updated_at
            from application_run_trace_projection_statuses
            where flow_run_id = $1
              and projection_version = $2
            "#,
        )
        .bind(flow_run_id)
        .bind(projection_version)
        .fetch_optional(self.pool())
        .await?;

        row.map(map_application_run_trace_projection_status_record)
            .transpose()
    }

    async fn list_application_run_trace_roots(
        &self,
        flow_run_id: Uuid,
    ) -> Result<Vec<domain::ApplicationRunTraceNodeRecord>> {
        let sql = trace_node_select_sql(
            "where flow_run_id = $1 and parent_trace_node_id is null order by order_key asc, trace_node_id asc",
        );
        // SQL safety: trace_node_select_sql receives only internal literal predicates; locator and paging values remain bound.
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(flow_run_id)
            .fetch_all(self.pool())
            .await?;

        rows.into_iter()
            .map(map_application_run_trace_node_record)
            .collect()
    }

    async fn get_application_run_trace_statistics(
        &self,
        flow_run_id: Uuid,
    ) -> Result<ApplicationRunTraceProjectionStatistics> {
        // Task anchors use the same aggregate as the list; member runs use their summary.
        // Trace nodes are presentation snapshots and can repeat parent/child usage.
        let row = sqlx::query(
            r#"
            select invocation_count, compaction_count, total_tokens, input_tokens,
                   output_tokens, input_cache_hit_tokens, unique_node_count, tool_callback_count
            from application_run_log_tasks where id = $1
            union all
            select invocation_count, compaction_count, total_tokens, input_tokens,
                   output_tokens, input_cache_hit_tokens, unique_node_count, tool_callback_count
            from application_run_log_summaries where flow_run_id = $1
              and not exists (select 1 from application_run_log_tasks where id = $1)
            "#,
        )
        .bind(flow_run_id)
        .fetch_optional(self.pool())
        .await?;
        let count_tokens_input_tokens = self
            .list_application_run_count_tokens_results(&[flow_run_id])
            .await?
            .first()
            .map(|result| result.input_tokens);
        let Some(row) = row else {
            return Ok(ApplicationRunTraceProjectionStatistics {
                count_tokens_input_tokens,
                ..Default::default()
            });
        };
        Ok(ApplicationRunTraceProjectionStatistics {
            invocation_count: row.get("invocation_count"),
            compaction_count: row.get("compaction_count"),
            count_tokens_input_tokens,
            total_tokens: row.get("total_tokens"),
            input_tokens: row.get("input_tokens"),
            output_tokens: row.get("output_tokens"),
            input_cache_hit_tokens: row.get("input_cache_hit_tokens"),
            unique_node_count: row.get("unique_node_count"),
            tool_callback_count: row.get("tool_callback_count"),
        })
    }

    async fn list_application_run_trace_children_page(
        &self,
        input: ListApplicationRunTraceChildrenPageInput,
    ) -> Result<ListApplicationRunTraceChildrenPage> {
        let sql = trace_node_select_sql(
            r#"
            where flow_run_id = $1
              and (parent_trace_node_id = $2 or ($2 = '00000000-0000-0000-0000-000000000000'::uuid and parent_trace_node_id is null))
              and (
                $3::text is null
                or order_key > $3
                or (order_key = $3 and trace_node_id > $4)
              )
            order by order_key asc, trace_node_id asc
            limit $5
            "#,
        );
        let page_size = input.page_size.clamp(1, 100);
        let cursor_order_key = input
            .cursor
            .as_ref()
            .map(|cursor| cursor.order_key.as_str());
        let cursor_trace_node_id = input.cursor.as_ref().map(|cursor| cursor.trace_node_id);
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(input.flow_run_id)
            .bind(input.parent_trace_node_id)
            .bind(cursor_order_key)
            .bind(cursor_trace_node_id)
            .bind(page_size + 1)
            .fetch_all(self.pool())
            .await?;

        let mut items: Vec<domain::ApplicationRunTraceNodeRecord> = rows
            .into_iter()
            .map(map_application_run_trace_node_record)
            .collect::<Result<Vec<_>>>()?;
        let has_more = items.len() > page_size as usize;
        if has_more {
            items.truncate(page_size as usize);
        }
        let next_cursor = if has_more {
            items.last().map(|node| ApplicationRunTraceChildrenCursor {
                order_key: node.order_key.clone(),
                trace_node_id: node.trace_node_id,
            })
        } else {
            None
        };

        Ok(ListApplicationRunTraceChildrenPage {
            items,
            has_more,
            next_cursor,
            page_size,
        })
    }

    async fn get_application_run_trace_node(
        &self,
        flow_run_id: Uuid,
        trace_node_id: Uuid,
    ) -> Result<Option<domain::ApplicationRunTraceNodeRecord>> {
        let sql = trace_node_select_sql("where flow_run_id = $1 and trace_node_id = $2");
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(flow_run_id)
            .bind(trace_node_id)
            .fetch_optional(self.pool())
            .await?;

        row.map(map_application_run_trace_node_record).transpose()
    }

    async fn get_application_run_trace_node_by_locator(
        &self,
        flow_run_id: Uuid,
        stable_locator: &str,
    ) -> Result<Option<domain::ApplicationRunTraceNodeRecord>> {
        let sql = trace_node_select_sql("where flow_run_id = $1 and stable_locator = $2");
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(flow_run_id)
            .bind(stable_locator)
            .fetch_optional(self.pool())
            .await?;

        row.map(map_application_run_trace_node_record).transpose()
    }

    async fn get_application_run_trace_node_content(
        &self,
        flow_run_id: Uuid,
        trace_node_id: Uuid,
    ) -> Result<Option<domain::ApplicationRunTraceNodeContentRecord>> {
        // Public timestamps describe this complete projection generation. The
        // unchanged body may retain its physical row across several generations.
        let sql = format!(
            r#"
            select
                contents.trace_node_id,
                contents.content_kind,
                contents.flow_run_id, contents.scope_id, contents.trace_anchor, contents.trace_digest,
                anchor.trace_page,
                runtime_original_json(contents.payload, contents.raw_json_payloads, 'payload') as payload,
                runtime_original_json(contents.source_refs, contents.raw_json_payloads, 'source_refs') as source_refs,
                coalesce(s.published_at, n.created_at) as created_at,
                coalesce(s.published_at, n.updated_at) as updated_at
            from application_run_trace_node_contents contents
            join application_run_trace_nodes n
              on n.trace_node_id = contents.trace_node_id
            left join application_run_trace_node_contents anchor
              on anchor.trace_node_id = contents.trace_anchor
             and anchor.flow_run_id = contents.flow_run_id
             and anchor.scope_id = contents.scope_id and n.scope_id = contents.scope_id
             and anchor.trace_digest = contents.trace_digest
             and anchor.scope_id = (select scope_id from flow_runs where id = $1)
            {TRACE_PUBLICATION_JOIN}
            where n.flow_run_id = $1
              and contents.flow_run_id = $1
              and contents.trace_node_id = $2
            "#,
        );
        // SQL safety: only the static publication join is interpolated.
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(flow_run_id)
            .bind(trace_node_id)
            .fetch_optional(self.pool())
            .await?;

        row.map(map_application_run_trace_node_content_record)
            .transpose()
    }

    async fn list_application_run_trace_node_run_details(
        &self,
        flow_run_id: Uuid,
        node_run_ids: Vec<Uuid>,
    ) -> Result<Vec<domain::NodeRunRecord>> {
        let mut node_runs = Vec::with_capacity(node_run_ids.len());

        for node_run_id in node_run_ids {
            let Some(node_run) = fetch_node_run(self, node_run_id).await? else {
                continue;
            };
            if node_run.flow_run_id == flow_run_id {
                node_runs.push(node_run);
            }
        }

        Ok(node_runs)
    }
}

// Serialize projection writers without blocking cross-run foreign-key KEY SHARE locks.
// These writers never change the flow run identity key.
async fn trace_projection_flow_run_scope_id_for_update(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    flow_run_id: Uuid,
) -> Result<Uuid> {
    sqlx::query_scalar(
        r#"
        select flow_runs.scope_id
        from flow_runs
        join applications on applications.lifecycle_state = 'active' and applications.id = flow_runs.application_id
        where flow_runs.id = $1
        for no key update of flow_runs
        "#,
    )
    .bind(flow_run_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| ControlPlaneError::NotFound("flow_run").into())
}

async fn upsert_application_run_trace_projection_status_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    input: &UpsertApplicationRunTraceProjectionStatusInput,
    scope_id: Uuid,
    published: bool,
) -> Result<()> {
    let diagnostic = input.diagnostic.clone();

    sqlx::query(
        r#"
        insert into application_run_trace_projection_statuses (
            id,
            scope_id,
            flow_run_id,
            projection_version,
            status,
            source_watermark,
            attempt_count,
            last_attempt_at,
            last_success_at,
            last_error_code,
            last_error_stage,
            last_error_source_kind,
            last_error_source_locator,
            last_error_message,
            last_error_ref,
            retriable, published_watermark, published_at
        ) values (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
            case when $17 then $6 end, case when $17 then clock_timestamp() end
        )
        on conflict (flow_run_id, projection_version) do update
        set status = excluded.status,
            scope_id = excluded.scope_id,
            source_watermark = excluded.source_watermark,
            attempt_count = excluded.attempt_count,
            last_attempt_at = excluded.last_attempt_at,
            last_success_at = excluded.last_success_at,
            last_error_code = excluded.last_error_code,
            last_error_stage = excluded.last_error_stage,
            last_error_source_kind = excluded.last_error_source_kind,
            last_error_source_locator = excluded.last_error_source_locator,
            last_error_message = excluded.last_error_message,
            last_error_ref = excluded.last_error_ref,
            retriable = excluded.retriable,
            published_watermark = coalesce(excluded.published_watermark, application_run_trace_projection_statuses.published_watermark),
            published_at = coalesce(excluded.published_at, application_run_trace_projection_statuses.published_at),
            updated_at = now()
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(scope_id)
    .bind(input.flow_run_id)
    .bind(input.projection_version)
    .bind(input.status.as_str())
    .bind(&input.source_watermark)
    .bind(input.attempt_count)
    .bind(input.last_attempt_at)
    .bind(input.last_success_at)
    .bind(
        diagnostic
            .as_ref()
            .and_then(|value| value.last_error_code.as_deref()),
    )
    .bind(
        diagnostic
            .as_ref()
            .and_then(|value| value.last_error_stage.as_deref()),
    )
    .bind(
        diagnostic
            .as_ref()
            .and_then(|value| value.last_error_source_kind.as_deref()),
    )
    .bind(
        diagnostic
            .as_ref()
            .and_then(|value| value.last_error_source_locator.as_deref()),
    )
    .bind(
        diagnostic
            .as_ref()
            .and_then(|value| value.last_error_message.as_deref()),
    )
    .bind(
        diagnostic
            .as_ref()
            .and_then(|value| value.last_error_ref.as_deref()),
    )
    .bind(diagnostic.as_ref().is_some_and(|value| value.retriable))
    .bind(published)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

// One publication per run, not one joined row for every attempted version.
const TRACE_PUBLICATION_JOIN: &str = "join (select r.id as visible_run_id from flow_runs r
    join applications a on a.id=r.application_id where a.lifecycle_state='active') visible
    on visible.visible_run_id=n.flow_run_id
left join lateral (
    select projection_version, published_watermark as source_watermark, published_at
    from application_run_trace_projection_statuses where flow_run_id = n.flow_run_id and published_at is not null
    order by published_at desc, projection_version desc limit 1
) s on true";

fn trace_node_select_sql(predicate: &str) -> String {
    format!(
        r#"
        select
            trace_node_id,
            flow_run_id,
            parent_trace_node_id,
            stable_locator,
            node_kind,
            owner_kind,
            owner_id,
            order_key,
            node_id,
            node_type,
            node_mode,
            node_alias,
            status,
            started_at,
            finished_at,
            duration_ms,
            runtime_original_json(metrics_payload, n.raw_json_payloads, 'metrics_payload') as metrics_payload,
            has_children,
            child_count,
            has_content,
            content_ref, runtime_original_json(null,raw_json_payloads,'content_ref')::text as content_ref_original,
            source_flow_run_id,
            source_trace_node_id,
            parent_callback_task_id,
            parent_tool_call_id,
            trace_relation_kind,
            coalesce(s.projection_version, n.projection_version) as projection_version,
            coalesce(s.source_watermark, n.source_watermark) as source_watermark,
            coalesce(s.published_at, n.created_at) as created_at,
            coalesce(s.published_at, n.updated_at) as updated_at
        from application_run_trace_nodes n
        {TRACE_PUBLICATION_JOIN}
        {predicate}
        "#
    )
}

fn map_application_run_trace_projection_status_record(
    row: sqlx::postgres::PgRow,
) -> Result<domain::ApplicationRunTraceProjectionStatusRecord> {
    let status = match row.get::<String, _>("status").as_str() {
        "pending" => domain::ApplicationRunTraceProjectionStatus::Pending,
        "running" => domain::ApplicationRunTraceProjectionStatus::Running,
        "succeeded" => domain::ApplicationRunTraceProjectionStatus::Succeeded,
        "failed" => domain::ApplicationRunTraceProjectionStatus::Failed,
        "stale" => domain::ApplicationRunTraceProjectionStatus::Stale,
        "partial" => domain::ApplicationRunTraceProjectionStatus::Partial,
        value => return Err(anyhow!("unknown trace projection status: {value}")),
    };

    Ok(domain::ApplicationRunTraceProjectionStatusRecord {
        flow_run_id: row.get("flow_run_id"),
        projection_version: row.get("projection_version"),
        status,
        source_watermark: row.get("source_watermark"),
        attempt_count: row.get("attempt_count"),
        last_attempt_at: row.get("last_attempt_at"),
        last_success_at: row.get("last_success_at"),
        last_error_code: row.get("last_error_code"),
        last_error_stage: row.get("last_error_stage"),
        last_error_source_kind: row.get("last_error_source_kind"),
        last_error_source_locator: row.get("last_error_source_locator"),
        last_error_message: row.get("last_error_message"),
        last_error_ref: row.get("last_error_ref"),
        retriable: row.get("retriable"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

fn map_application_run_trace_node_record(
    row: sqlx::postgres::PgRow,
) -> Result<domain::ApplicationRunTraceNodeRecord> {
    Ok(domain::ApplicationRunTraceNodeRecord {
        trace_node_id: row.get("trace_node_id"),
        flow_run_id: row.get("flow_run_id"),
        parent_trace_node_id: row.get("parent_trace_node_id"),
        stable_locator: row.get("stable_locator"),
        node_kind: row.get("node_kind"),
        owner_kind: row.get("owner_kind"),
        owner_id: row.get("owner_id"),
        order_key: row.get("order_key"),
        node_id: row.get("node_id"),
        node_type: row.get("node_type"),
        node_mode: row.get("node_mode"),
        node_alias: row.get("node_alias"),
        status: row.get("status"),
        started_at: row.get("started_at"),
        finished_at: row.get("finished_at"),
        duration_ms: row.get("duration_ms"),
        metrics_payload: row.get("metrics_payload"),
        has_children: row.get("has_children"),
        child_count: row.get("child_count"),
        has_content: row.get("has_content"),
        content_ref: original_optional_text(&row, "content_ref")?,
        source_flow_run_id: row.get("source_flow_run_id"),
        source_trace_node_id: row.get("source_trace_node_id"),
        parent_callback_task_id: row.get("parent_callback_task_id"),
        parent_tool_call_id: row.get("parent_tool_call_id"),
        trace_relation_kind: row.get("trace_relation_kind"),
        projection_version: row.get("projection_version"),
        source_watermark: row.get("source_watermark"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

fn map_application_run_trace_node_content_record(
    row: sqlx::postgres::PgRow,
) -> Result<domain::ApplicationRunTraceNodeContentRecord> {
    Ok(domain::ApplicationRunTraceNodeContentRecord {
        trace_node_id: row.get("trace_node_id"),
        content_kind: row.get("content_kind"),
        payload: trace_pages::payload(&row)?,
        source_refs: row.get("source_refs"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

#[cfg(test)]
mod trace_projection_locking {
    include!("../_tests/trajectory/locking.rs");
}
