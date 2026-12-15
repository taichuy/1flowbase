// Share the same point lookup between the observation and its delayed writer.
// Only a genuine miss probes source existence; ordinary reads never load source payloads.
macro_rules! trace_candidate_sql {
    ($statement:literal) => {
        concat!(r#"
            with candidate as (
                select f.id as run_id, f.created_at as run_created_at, f.updated_at as run_updated_at,
                    q.lease_until, current_status.*,
                    q.flow_run_id is null and current_status.flow_run_id is null as missing,
                    case
                        when current_status.flow_run_id is not null or q.flow_run_id is not null then null
                        when exists (select 1 from application_run_trace_projection_statuses newer
                            where newer.flow_run_id=f.id and newer.projection_version > $3)
                            then 'trace_projection_newer_version'
                        when not exists (select 1 from node_runs n where n.flow_run_id=f.id)
                            and exists (select 1 from application_run_trace_nodes t
                                where t.flow_run_id=f.id and t.node_kind='node_run'
                                  and t.source_flow_run_id is null)
                            then 'trace_projection_source_missing'
                    end as blocked
                from flow_runs f
                left join application_run_trace_projection_statuses current_status
                    on current_status.flow_run_id=f.id and current_status.projection_version=$3
                left join application_run_trace_refresh_queue q on q.flow_run_id=f.id
                where f.application_id=$1 and f.id=$2
                  and (f.import_job_id is null or exists (
                      select 1 from run_archive_import_jobs j where j.id=f.import_job_id and j.status='succeeded'))
            )
        "#, $statement)
    };
}

impl PgControlPlaneStore {
    async fn list_trace_enrichment_events(
        &self,
        flow_run_id: Uuid,
    ) -> Result<Vec<domain::RuntimeEventRecord>> {
        let rows = sqlx::query(
            r#"
            select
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
            from runtime_events
            where flow_run_id = $1
              and event_type like 'visible_internal_llm_tool_%'
            order by sequence asc, id asc
            "#,
        )
        .bind(flow_run_id)
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_runtime_event_record).collect()
    }

    pub fn subscribe_trace_misses(&self) -> tokio::sync::broadcast::Receiver<(Uuid, Uuid, i32)> {
        self.trace_misses.subscribe()
    }

    /// Writer only. A delayed observation must not bump an existing job's revision,
    /// steal its lease, bypass retry delay or replace a newer projection.
    pub async fn enqueue_missing_trace(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        projection_version: i32,
    ) -> Result<bool> {
        let result = sqlx::query(trace_candidate_sql!(
            r#"
            insert into application_run_trace_refresh_queue(flow_run_id)
            select run_id from candidate where missing and blocked is null
            on conflict (flow_run_id) do nothing
        "#
        ))
        .bind(application_id)
        .bind(flow_run_id)
        .bind(projection_version)
        .execute(self.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn claim_application_run_trace_refresh(
        &self,
    ) -> Result<Option<ApplicationRunTraceRefreshJob>> {
        let row = sqlx::query(
            r#"
            with candidate as (
                select flow_run_id from application_run_trace_refresh_queue
                where available_at <= now() and (lease_until is null or lease_until < now())
                order by available_at, flow_run_id for update skip locked limit 1
            ), claimed as (
                update application_run_trace_refresh_queue q
                set lease_until=now()+interval '5 minutes', attempts=attempts+1
                from candidate c where q.flow_run_id=c.flow_run_id
                returning q.flow_run_id, q.revision
            ) select c.*, f.application_id from claimed c join flow_runs f on f.id=c.flow_run_id
        "#,
        )
        .fetch_optional(self.pool())
        .await?;
        Ok(row.map(|row| ApplicationRunTraceRefreshJob {
            flow_run_id: row.get("flow_run_id"),
            application_id: row.get("application_id"),
            revision: row.get("revision"),
        }))
    }

    async fn finish_application_run_trace_refresh(
        &self,
        job: &ApplicationRunTraceRefreshJob,
        succeeded: bool,
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        if succeeded {
            sqlx::query("delete from application_run_trace_refresh_queue where flow_run_id=$1 and revision=$2")
                .bind(job.flow_run_id).bind(job.revision).execute(&mut *tx).await?;
        }
        // A concurrent source write keeps the row and schedules the next snapshot.
        sqlx::query("update application_run_trace_refresh_queue set lease_until=null, available_at=now()+case when $2 then interval '250 milliseconds' else interval '10 seconds' end where flow_run_id=$1")
            .bind(job.flow_run_id).bind(succeeded).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn get_application_run_trace_read_status(
        &self,
        application_id: Uuid,
        flow_run_id: Uuid,
        projection_version: i32,
    ) -> Result<Option<domain::ApplicationRunTraceProjectionStatusRecord>> {
        let row = sqlx::query(trace_candidate_sql!(r#"
            select s.run_id as flow_run_id, $3::integer as projection_version,
                s.missing and s.blocked is null as missing,
                coalesce(s.status, case when s.blocked is not null then 'failed'
                    when s.lease_until > now() then 'running' else 'pending' end) as status,
                coalesce(s.source_watermark, '') as source_watermark,
                coalesce(s.attempt_count, 0) as attempt_count,
                s.last_attempt_at, s.last_success_at, coalesce(s.last_error_code, s.blocked) as last_error_code,
                s.last_error_stage, s.last_error_source_kind, s.last_error_source_locator, s.last_error_message,
                s.last_error_ref, coalesce(s.retriable, s.blocked is null) as retriable,
                coalesce(s.created_at, s.run_created_at) as created_at,
                coalesce(s.updated_at, s.run_updated_at) as updated_at
            from candidate s
        "#))
        .bind(application_id)
        .bind(flow_run_id)
        .bind(projection_version)
        .fetch_optional(self.pool())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let missing: bool = row.get("missing");
        let status = map_application_run_trace_projection_status_record(row)?;
        if missing {
            // Observational only: never wait for the worker or mutate the database here.
            let _ = self
                .trace_misses
                .send((application_id, flow_run_id, projection_version));
        }
        Ok(Some(status))
    }
}
