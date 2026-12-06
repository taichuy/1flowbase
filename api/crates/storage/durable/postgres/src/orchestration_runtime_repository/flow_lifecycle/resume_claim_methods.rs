// Callback-derived log triggers may update the task projection. Acquire the
// same owner as native deletion before advisory/child rows, then serialize the
// source run too (including nonnative runs and native runs without a conversation).
async fn lock_callback_run_mutation(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    flow_run_id: Uuid,
) -> Result<()> {
    lock_application_run_native_projection(tx, flow_run_id).await?;
    sqlx::query("select id from flow_runs where id=$1 for update")
        .bind(flow_run_id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(())
}

// Resolve immutable ownership without locking the child ahead of its parent.
async fn lock_resume_claim_mutation(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    claim_id: Uuid,
) -> Result<()> {
    let flow_run_id: Option<Uuid> =
        sqlx::query_scalar("select flow_run_id from flow_run_resume_claims where id=$1")
            .bind(claim_id)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(flow_run_id) = flow_run_id {
        lock_callback_run_mutation(tx, flow_run_id).await?;
    }
    Ok(())
}

// Resolve immutable ownership without locking the child ahead of its parent.
async fn lock_callback_attempt_mutation(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    attempt_id: Uuid,
) -> Result<Option<Uuid>> {
    let flow_run_id: Option<Uuid> =
        sqlx::query_scalar("select flow_run_id from flow_run_callback_resume_attempts where id=$1")
            .bind(attempt_id)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(flow_run_id) = flow_run_id {
        lock_callback_run_mutation(tx, flow_run_id).await?;
    }
    Ok(flow_run_id)
}

// Resolve immutable ownership without locking the child ahead of its parent.
async fn lock_callback_task_mutation(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    callback_task_id: Uuid,
) -> Result<Option<Uuid>> {
    let flow_run_id: Option<Uuid> =
        sqlx::query_scalar("select flow_run_id from flow_run_callback_tasks where id=$1")
            .bind(callback_task_id)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some(flow_run_id) = flow_run_id {
        lock_callback_run_mutation(tx, flow_run_id).await?;
    }
    Ok(flow_run_id)
}

async fn validate_callback_resume_admission(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    admission: &CallbackResumeAdmissionFence,
    flow_run_id: Uuid,
    callback_task_id: Uuid,
) -> Result<()> {
    // Caller holds the same callback advisory lock used by claim acquisition.
    // The row lock bridges this check and the actual claim write in this transaction.
    let owned: Option<Uuid> = sqlx::query_scalar(
        "select id from flow_run_callback_resume_attempts
         where id = $1 and updated_at = $2 and flow_run_id = $3 and callback_task_id = $4
           and status = 'processing'
         for update",
    )
    .bind(admission.attempt_id)
    .bind(admission.expected_updated_at)
    .bind(flow_run_id)
    .bind(callback_task_id)
    .fetch_optional(&mut **tx)
    .await?;
    if owned.is_none() {
        return Err(ControlPlaneError::Conflict("callback_resume_reservation_mismatch").into());
    }
    Ok(())
}

fn parse_resume_claim_kind(value: &str) -> Result<ResumeClaimKind> {
    match value {
        "human" => Ok(ResumeClaimKind::Human),
        "callback" => Ok(ResumeClaimKind::Callback),
        _ => Err(anyhow!("invalid resume claim kind: {value}")),
    }
}

fn parse_resume_claim_status(value: &str) -> Result<ResumeClaimStatus> {
    match value {
        "processing" => Ok(ResumeClaimStatus::Processing),
        "succeeded" => Ok(ResumeClaimStatus::Succeeded),
        "failed" => Ok(ResumeClaimStatus::Failed),
        _ => Err(anyhow!("invalid resume claim status: {value}")),
    }
}

fn map_resume_claim(row: &sqlx::postgres::PgRow) -> Result<ResumeClaimRecord> {
    Ok(ResumeClaimRecord {
        id: row.get("id"),
        flow_run_id: row.get("flow_run_id"),
        checkpoint_id: row.get("checkpoint_id"),
        callback_task_id: row.get("callback_task_id"),
        kind: parse_resume_claim_kind(row.get::<String, _>("resume_kind").as_str())?,
        status: parse_resume_claim_status(row.get::<String, _>("status").as_str())?,
        request_payload: row.get("request_payload"),
        claim_token: row.get("claim_token"),
        generation: row.get("generation"),
        lease_expires_at: row.get("lease_expires_at"),
        error_payload: row.get("error_payload"),
        completed_at: row.get("completed_at"),
    })
}

async fn settle_committed_callback_attempt(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    callback_task_id: Option<Uuid>,
) -> Result<()> {
    let Some(callback_task_id) = callback_task_id else {
        return Ok(());
    };
    sqlx::query(
        r#"
        update flow_run_callback_resume_attempts
           set status = 'succeeded', error_payload = null,
               completed_at = coalesce(completed_at, now()), updated_at = now(),
               raw_json_payloads = raw_json_payloads - 'error_payload'
         where callback_task_id = $1 and status in ('processing', 'received')
        "#,
    )
    .bind(callback_task_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

const RESUME_CLAIM_COLUMNS: &str = r#"
    id, flow_run_id, checkpoint_id, callback_task_id, resume_kind, status,
    runtime_original_json(request_payload, flow_run_resume_claims.raw_json_payloads, 'request_payload') as request_payload, claim_token, generation, lease_expires_at, runtime_original_json(error_payload, flow_run_resume_claims.raw_json_payloads, 'error_payload') as error_payload, completed_at
"#;

async fn append_resume_claim_running_recovery(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    input: &AcquireResumeClaimInput,
    claim: &ResumeClaimRecord,
) -> Result<()> {
    let waiting_state = match input.kind {
        ResumeClaimKind::Human => "waiting_human",
        ResumeClaimKind::Callback => "waiting_callback",
    };
    let idempotency_key = format!("resume_claim:{}:{}:running", claim.id, claim.generation);
    let latest = sqlx::query(
        r#"
        select id, state_code, idempotency_key
          from flow_run_recovery_history
         where flow_run_id = $1 and scope_id = $2 and application_id = $3
         order by sequence desc, id desc
         limit 1
         for update
        "#,
    )
    .bind(input.flow_run_id)
    .bind(input.scope_id)
    .bind(input.application_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(latest) = latest else {
        tracing::warn!(
            flow_run_id = %input.flow_run_id,
            claim_id = %claim.id,
            "legacy resume claim has no recovery history; preserving the pre-recovery contract"
        );
        return Ok(());
    };
    let latest_state: String = latest.get("state_code");
    if latest_state == "running" {
        let latest_idempotency_key: String = latest.get("idempotency_key");
        let claim_running_prefix = format!("resume_claim:{}:", claim.id);
        if latest_idempotency_key.starts_with(&claim_running_prefix) {
            return Ok(());
        }
        return Err(ControlPlaneError::Conflict("resume_claim_recovery_not_waiting").into());
    }
    if latest_state != waiting_state {
        return Err(ControlPlaneError::Conflict("resume_claim_recovery_not_waiting").into());
    }
    let latest_id: Uuid = latest.get("id");
    let inserted = sqlx::query(
        r#"
        insert into flow_run_recovery_history (
            id, scope_id, application_id, flow_run_id, node_run_id, sequence, state_code,
            node_sequence, iteration_index, attempt_index, resume_sequence, event_sequence,
            context_version_id, recovery_content_id, idempotency_key
        )
        select $1, latest.scope_id, latest.application_id, latest.flow_run_id,
               latest.node_run_id, latest.sequence + 1, 'running', latest.node_sequence,
               latest.iteration_index, latest.attempt_index, latest.resume_sequence,
               latest.event_sequence, latest.context_version_id, latest.recovery_content_id, $2
          from flow_run_recovery_history latest
         where latest.id = $3
           and latest.scope_id = $4
           and latest.application_id = $5
           and latest.flow_run_id = $6
        on conflict do nothing
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(idempotency_key)
    .bind(latest_id)
    .bind(input.scope_id)
    .bind(input.application_id)
    .bind(input.flow_run_id)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(ControlPlaneError::Conflict("resume_claim_recovery_not_waiting").into());
    }
    Ok(())
}

impl PgControlPlaneStore {
    async fn acquire_resume_claim(
        &self,
        input: &AcquireResumeClaimInput,
    ) -> Result<AcquireResumeClaimOutput> {
        self.acquire_resume_claim_inner(input, None).await
    }

    async fn acquire_resume_claim_with_admission(
        &self,
        input: &AcquireResumeClaimInput,
        admission: &CallbackResumeAdmissionFence,
    ) -> Result<AcquireResumeClaimOutput> {
        self.acquire_resume_claim_inner(input, Some(admission))
            .await
    }
}

impl PgControlPlaneStore {
    async fn acquire_resume_claim_inner(
        &self,
        input: &AcquireResumeClaimInput,
        admission: Option<&CallbackResumeAdmissionFence>,
    ) -> Result<AcquireResumeClaimOutput> {
        if (input.kind == ResumeClaimKind::Callback) != input.callback_task_id.is_some() {
            return Err(anyhow!("resume claim kind does not match callback task"));
        }
        let mut tx = self.pool().begin().await?;
        lock_callback_run_mutation(&mut tx, input.flow_run_id).await?;
        let target_id = input.callback_task_id.unwrap_or(input.checkpoint_id);
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(target_id.to_string())
            .execute(&mut *tx)
            .await?;
        if let Some(admission) = admission {
            let callback_task_id = input.callback_task_id.ok_or(ControlPlaneError::Conflict(
                "callback_resume_reservation_mismatch",
            ))?;
            validate_callback_resume_admission(
                &mut tx,
                admission,
                input.flow_run_id,
                callback_task_id,
            )
            .await?;
        }
        let existing = if let Some(callback_task_id) = input.callback_task_id {
            // SQL safety: RESUME_CLAIM_COLUMNS is static SQL; claim input remains bound.
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "select {RESUME_CLAIM_COLUMNS} from flow_run_resume_claims where callback_task_id = $1 for update"
            )))
            .bind(callback_task_id)
            .fetch_optional(&mut *tx)
            .await?
        } else {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "select {RESUME_CLAIM_COLUMNS} from flow_run_resume_claims where checkpoint_id = $1 and resume_kind = 'human' for update"
            )))
            .bind(input.checkpoint_id)
            .fetch_optional(&mut *tx)
            .await?
        };

        if let Some(row) = existing {
            let existing = map_resume_claim(&row)?;
            if existing.flow_run_id != input.flow_run_id
                || existing.checkpoint_id != input.checkpoint_id
                || existing.kind != input.kind
                || existing.request_payload != input.request_payload
            {
                return Err(ControlPlaneError::Conflict("resume_claim_payload_conflict").into());
            }
            let flow_status: String =
                sqlx::query_scalar("select status from flow_runs where id = $1 and application_id = $2 and scope_id = $3")
                    .bind(input.flow_run_id)
                    .bind(input.application_id)
                    .bind(input.scope_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let waiting_status = match input.kind {
                ResumeClaimKind::Human => "waiting_human",
                ResumeClaimKind::Callback => "waiting_callback",
            };
            if existing.status == ResumeClaimStatus::Succeeded || flow_status != waiting_status {
                let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "update flow_run_resume_claims set status = 'succeeded', completed_at = coalesce(completed_at, now()), updated_at = now() where id = $1 returning {RESUME_CLAIM_COLUMNS}"
                )))
                .bind(existing.id)
                .fetch_one(&mut *tx)
                .await?;
                tx.commit().await?;
                return Ok(AcquireResumeClaimOutput {
                    claim: map_resume_claim(&row)?,
                    disposition: ResumeClaimDisposition::Completed,
                });
            }
            if existing.status == ResumeClaimStatus::Processing
                && existing.lease_expires_at > OffsetDateTime::now_utc()
            {
                tx.commit().await?;
                return Ok(AcquireResumeClaimOutput {
                    claim: existing,
                    disposition: ResumeClaimDisposition::InProgress,
                });
            }
            let claim_token = Uuid::now_v7();
            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "update flow_run_resume_claims set status = 'processing',\n                claim_token = $2,\n                generation = generation + 1,\n                lease_expires_at = now() + interval '5 minutes',\n                error_payload = null,\n                completed_at = null,\n                updated_at = now(),\n                raw_json_payloads = (flow_run_resume_claims.raw_json_payloads - 'error_payload') || jsonb_strip_nulls(jsonb_build_object('error_payload', null))\n            where id = $1 returning {RESUME_CLAIM_COLUMNS}"
            )))
            .bind(existing.id)
            .bind(claim_token)
            .fetch_one(&mut *tx)
            .await?;
            let claim = map_resume_claim(&row)?;
            append_resume_claim_running_recovery(&mut tx, input, &claim).await?;
            tx.commit().await?;
            return Ok(AcquireResumeClaimOutput {
                claim,
                disposition: ResumeClaimDisposition::Acquired,
            });
        }

        let claim_token = Uuid::now_v7();
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "insert into flow_run_resume_claims (id, scope_id, application_id, flow_run_id, checkpoint_id, callback_task_id, resume_kind, status, request_payload, claim_token, lease_expires_at, raw_json_payloads) select $1, $2, $3, flow_runs.id, flow_run_checkpoints.id, $6, $7, 'processing', ($8::jsonb -> 0), $9, now() + interval '5 minutes', jsonb_strip_nulls(jsonb_build_object('request_payload', ($8::jsonb -> 1))) from flow_runs join flow_run_checkpoints on flow_run_checkpoints.id = $5 and flow_run_checkpoints.flow_run_id = flow_runs.id where flow_runs.id = $4 and flow_runs.scope_id = $2 and flow_runs.application_id = $3 and flow_runs.status = $10 returning {RESUME_CLAIM_COLUMNS}"
        )))
        .bind(Uuid::now_v7())
        .bind(input.scope_id)
        .bind(input.application_id)
        .bind(input.flow_run_id)
        .bind(input.checkpoint_id)
        .bind(input.callback_task_id)
        .bind(input.kind.as_str())
        .bind(Self::run_json_parameter(&mut tx, input.flow_run_id, "callback_response", &input.request_payload).await?)
        .bind(claim_token)
        .bind(match input.kind {
            ResumeClaimKind::Human => "waiting_human",
            ResumeClaimKind::Callback => "waiting_callback",
        })
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ControlPlaneError::Conflict("resume_claim_not_waiting"))?;
        let claim = map_resume_claim(&row)?;
        append_resume_claim_running_recovery(&mut tx, input, &claim).await?;
        tx.commit().await?;
        Ok(AcquireResumeClaimOutput {
            claim,
            disposition: ResumeClaimDisposition::Acquired,
        })
    }
}

impl PgControlPlaneStore {
    async fn renew_resume_claim(&self, input: &RenewResumeClaimInput) -> Result<bool> {
        let mut tx = self.pool().begin().await?;
        lock_resume_claim_mutation(&mut tx, input.claim_id).await?;
        let updated = sqlx::query(
            "update flow_run_resume_claims \
             set lease_expires_at = now() + interval '5 minutes', updated_at = now() \
             where id = $1 and claim_token = $2 and generation = $3 \
               and status = 'processing' and lease_expires_at > now()",
        )
        .bind(input.claim_id)
        .bind(input.claim_token)
        .bind(input.expected_generation)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(updated.rows_affected() == 1)
    }

    async fn finish_resume_claim(
        &self,
        input: &FinishResumeClaimInput,
    ) -> Result<ResumeClaimRecord> {
        if input.status == ResumeClaimStatus::Processing {
            return Err(anyhow!("resume claim cannot finish as processing"));
        }
        let mut tx = self.pool().begin().await?;
        lock_resume_claim_mutation(&mut tx, input.claim_id).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "update flow_run_resume_claims set status = $4,\n                error_payload = case when status = 'processing' then ($5::jsonb -> 0) else error_payload end,\n                completed_at = coalesce(completed_at, $6),\n                updated_at = now(),\n                raw_json_payloads = (flow_run_resume_claims.raw_json_payloads - 'error_payload') || jsonb_strip_nulls(jsonb_build_object('error_payload', case when status = 'processing' then ($5::jsonb -> 1) else flow_run_resume_claims.raw_json_payloads -> 'error_payload' end))\n            where id = $1 and claim_token = $2 and generation = $3 and status in ('processing', $4) returning {RESUME_CLAIM_COLUMNS}"
        )))
        .bind(input.claim_id)
        .bind(input.claim_token)
        .bind(input.expected_generation)
        .bind(input.status.as_str())
        .bind(lossless_json_parameter(&(&input.error_payload)))
        .bind(input.completed_at)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Err(ControlPlaneError::Conflict("resume_claim_not_owned").into());
        };
        let claim = map_resume_claim(&row)?;
        if input.status == ResumeClaimStatus::Succeeded {
            settle_committed_callback_attempt(&mut tx, claim.callback_task_id).await?;
        }
        tx.commit().await?;
        Ok(claim)
    }
}
