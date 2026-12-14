impl PgControlPlaneStore {
    pub async fn record_flow_run_callback_resume_attempt(
        &self,
        input: &RecordFlowRunCallbackResumeAttemptInput,
    ) -> Result<RecordFlowRunCallbackResumeAttemptOutput> {
        let mut tx = self.pool().begin().await?;
        lock_callback_run_mutation(&mut tx, input.flow_run_id).await?;
        let inserted = sqlx::query(
            r#"
            insert into flow_run_callback_resume_attempts (
                id,
                scope_id,
                flow_run_id,
                callback_task_id,
                source,
                status,
                response_payload,
                idempotency_key
            , raw_json_payloads) values ( $1, (
                    select applications.workspace_id
                    from flow_runs
                    join applications on applications.lifecycle_state = 'active' and applications.id = flow_runs.application_id
                    where flow_runs.id = $2
                ), $2, $3, $4, 'processing', ($5::jsonb -> 0), $6, jsonb_strip_nulls(jsonb_build_object('response_payload', ($5::jsonb -> 1))) )
            on conflict (callback_task_id) do nothing
            returning
                id,
                flow_run_id,
                callback_task_id,
                source,
                status,
                runtime_original_json(response_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'response_payload') as response_payload,
                idempotency_key,
                runtime_original_json(error_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'error_payload') as error_payload,
                created_at,
                updated_at,
                completed_at
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(input.flow_run_id)
        .bind(input.callback_task_id)
        .bind(&input.source)
        .bind(Self::run_json_parameter(&mut tx,input.flow_run_id,"callback_response",&input.response_payload).await?)
        .bind(&input.idempotency_key)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = inserted {
            tx.commit().await?;
            return Ok(RecordFlowRunCallbackResumeAttemptOutput {
                attempt: map_flow_run_callback_resume_attempt_record(&row)?,
                inserted: true,
            });
        }

        tx.rollback().await?;
        let existing = self
            .get_flow_run_callback_resume_attempt_by_callback_task(input.callback_task_id)
            .await?
            .ok_or(ControlPlaneError::Conflict(
                "callback_resume_attempt_missing",
            ))?;
        Ok(RecordFlowRunCallbackResumeAttemptOutput {
            attempt: existing,
            inserted: false,
        })
    }

    pub async fn get_flow_run_callback_resume_attempt_by_callback_task(
        &self,
        callback_task_id: Uuid,
    ) -> Result<Option<domain::FlowRunCallbackResumeAttemptRecord>> {
        let row = sqlx::query(
            r#"
            select
                id,
                flow_run_id,
                callback_task_id,
                source,
                status,
                runtime_original_json(response_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'response_payload') as response_payload,
                idempotency_key,
                runtime_original_json(error_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'error_payload') as error_payload,
                created_at,
                updated_at,
                completed_at
            from flow_run_callback_resume_attempts
            where callback_task_id = $1
            "#,
        )
        .bind(callback_task_id)
        .fetch_optional(self.pool())
        .await?;

        row.as_ref()
            .map(map_flow_run_callback_resume_attempt_record)
            .transpose()
    }

    pub async fn finish_flow_run_callback_resume_attempt(
        &self,
        input: &FinishFlowRunCallbackResumeAttemptInput,
    ) -> Result<domain::FlowRunCallbackResumeAttemptRecord> {
        let mut tx = self.pool().begin().await?;
        lock_callback_attempt_mutation(&mut tx, input.attempt_id).await?;
        let row = sqlx::query(
            r#"
            update flow_run_callback_resume_attempts
            set status = case when status = 'processing' then $2 else status end,
                error_payload = case when status = 'processing' then ($3::jsonb -> 0) else error_payload end,
                completed_at = coalesce(completed_at, $4),
                updated_at = now(),
                raw_json_payloads = (flow_run_callback_resume_attempts.raw_json_payloads - 'error_payload') || jsonb_strip_nulls(jsonb_build_object('error_payload', case when status = 'processing' then ($3::jsonb -> 1) else flow_run_callback_resume_attempts.raw_json_payloads -> 'error_payload' end))
            where id = $1
              and (status in ('processing', 'cancelled') or status = $2)
            returning
                id,
                flow_run_id,
                callback_task_id,
                source,
                status,
                runtime_original_json(response_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'response_payload') as response_payload,
                idempotency_key,
                runtime_original_json(error_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'error_payload') as error_payload,
                created_at,
                updated_at,
                completed_at
            "#,
        )
        .bind(input.attempt_id)
        .bind(input.status.as_str())
        .bind(lossless_json_parameter(&(&input.error_payload)))
        .bind(input.completed_at)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;

        let Some(row) = row else {
            return Err(
                ControlPlaneError::Conflict("callback_resume_attempt_not_processing").into(),
            );
        };

        map_flow_run_callback_resume_attempt_record(&row)
    }

    async fn transition_flow_run_callback_resume_attempt(
        &self,
        attempt_id: Uuid,
        from_status: &str,
        to_status: &str,
        response_payload: Option<&Value>,
    ) -> Result<Option<domain::FlowRunCallbackResumeAttemptRecord>> {
        let mut tx = self.pool().begin().await?;
        let Some(run) = lock_callback_attempt_mutation(&mut tx, attempt_id).await? else {
            return Ok(None);
        };
        let row = sqlx::query(
            r#"
            update flow_run_callback_resume_attempts
            set status = $3,
                response_payload = coalesce(($4::jsonb -> 0), response_payload),
                updated_at = greatest(clock_timestamp(), updated_at + interval '1 microsecond'),
                raw_json_payloads = (flow_run_callback_resume_attempts.raw_json_payloads - 'response_payload') || jsonb_strip_nulls(jsonb_build_object('response_payload', coalesce(($4::jsonb -> 1), flow_run_callback_resume_attempts.raw_json_payloads -> 'response_payload')))
            where id = $1
              and status = $2
            returning
                id,
                flow_run_id,
                callback_task_id,
                source,
                status,
                runtime_original_json(response_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'response_payload') as response_payload,
                idempotency_key,
                runtime_original_json(error_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'error_payload') as error_payload,
                created_at,
                updated_at,
                completed_at
            "#,
        )
        .bind(attempt_id)
        .bind(from_status)
        .bind(to_status)
        .bind(Self::run_json_parameter(&mut tx,run,"callback_response",&response_payload).await?)
        .fetch_optional(&mut *tx)
        .await?;
        if row.is_some() {
            tx.commit().await?
        } else {
            tx.rollback().await?
        }
        row.as_ref()
            .map(map_flow_run_callback_resume_attempt_record)
            .transpose()
    }

    pub async fn claim_flow_run_callback_resume_attempt(
        &self,
        attempt_id: Uuid,
        response_payload: &Value,
    ) -> Result<Option<domain::FlowRunCallbackResumeAttemptRecord>> {
        self.transition_flow_run_callback_resume_attempt(
            attempt_id,
            "received",
            "processing",
            Some(response_payload),
        )
        .await
    }

    pub async fn release_unstarted_flow_run_callback_resume_attempt(
        &self,
        attempt_id: Uuid,
        expected_updated_at: OffsetDateTime,
    ) -> Result<bool> {
        let mut tx = self.pool().begin().await?;
        lock_callback_attempt_mutation(&mut tx, attempt_id).await?;
        let callback_task_id: Option<Uuid> = sqlx::query_scalar(
            "select callback_task_id from flow_run_callback_resume_attempts where id = $1",
        )
        .bind(attempt_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(callback_task_id) = callback_task_id else {
            return Ok(false);
        };
        // Serialize with callback execution-claim acquisition, including the first
        // claim insert. Locking only an existing claim row would miss that race.
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(callback_task_id.to_string())
            .execute(&mut *tx)
            .await?;
        let released = sqlx::query(
            "update flow_run_callback_resume_attempts a
             set status = 'received', updated_at = greatest(clock_timestamp(), a.updated_at + interval '1 microsecond')
             where a.id = $1 and a.updated_at = $2 and a.status = 'processing'
               and not exists (select 1 from flow_run_resume_claims c
                   where c.callback_task_id = a.callback_task_id
                     and c.status = 'processing' and c.lease_expires_at > now())",
        ).bind(attempt_id).bind(expected_updated_at).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(released.rows_affected() == 1)
    }

    pub async fn park_flow_run_callback_resume_attempt(
        &self,
        attempt_id: Uuid,
    ) -> Result<Option<domain::FlowRunCallbackResumeAttemptRecord>> {
        self.transition_flow_run_callback_resume_attempt(attempt_id, "processing", "received", None)
            .await
    }

    pub async fn cancel_flow_run_callback_resume_attempts_for_run(
        &self,
        flow_run_id: Uuid,
        completed_at: OffsetDateTime,
    ) -> Result<Vec<domain::FlowRunCallbackResumeAttemptRecord>> {
        let mut tx = self.pool().begin().await?;
        lock_callback_run_mutation(&mut tx, flow_run_id).await?;
        let rows = sqlx::query(
            r#"
            update flow_run_callback_resume_attempts
            set status = 'cancelled',
                completed_at = $2,
                updated_at = now()
            where flow_run_id = $1
              and status in ('received', 'processing')
            returning
                id,
                flow_run_id,
                callback_task_id,
                source,
                status,
                runtime_original_json(response_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'response_payload') as response_payload,
                idempotency_key,
                runtime_original_json(error_payload, flow_run_callback_resume_attempts.raw_json_payloads, 'error_payload') as error_payload,
                created_at,
                updated_at,
                completed_at
            "#,
        )
        .bind(flow_run_id)
        .bind(completed_at)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;

        rows.iter()
            .map(map_flow_run_callback_resume_attempt_record)
            .collect()
    }
}
