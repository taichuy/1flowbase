use super::*;
use sqlx::AssertSqlSafe;

// The lease snapshot must be taken *after* acquiring the parent lock. A
// SELECT ... FOR UPDATE with a lease subquery can see the pre-wait snapshot.
async fn idle_after_lock(tx: &mut sqlx::Transaction<'_, Postgres>, run: Uuid) -> Result<bool> {
    let locked: Option<Uuid> =
        sqlx::query_scalar("select id from flow_runs where id=$1 for no key update")
            .bind(run)
            .fetch_optional(&mut **tx)
            .await?;
    if locked.is_none() {
        return Ok(false);
    }
    let q = format!("select {IDLE_TERMINAL} from flow_runs f where f.id=$1");
    Ok(sqlx::query_scalar(AssertSqlSafe(q))
        .bind(run)
        .fetch_one(&mut **tx)
        .await?)
}

impl PgControlPlaneStore {
    /// Claim/status fencing applies to each independent commit, not just to
    /// the scan that originally discovered the run. Explicit callers retain
    /// the original per-format transactions and eligibility rules.
    pub(crate) async fn retained_batch(
        &self,
        idle_run: Option<Uuid>,
    ) -> Result<Option<sqlx::Transaction<'static, Postgres>>> {
        let mut tx = self.pool().begin().await?;
        if let Some(run) = idle_run {
            if !idle_after_lock(&mut tx, run).await? {
                tx.rollback().await?;
                return Ok(None);
            }
        }
        Ok(Some(tx))
    }

    pub(super) async fn compact_historical_fields(
        &self,
        run: Uuid,
        batch: i64,
        receipt: &mut RuntimeStorageCompactionReceipt,
    ) -> Result<bool> {
        let mut tx = self.pool().begin().await?;
        if !idle_after_lock(&mut tx, run).await? {
            tx.rollback().await?;
            return Ok(false);
        }
        let mut checkpoints_removed=sqlx::query("delete from flow_container_checkpoints c using flow_runs f, applications a where c.flow_run_id=$1 and f.id=c.flow_run_id and a.id=f.application_id and f.run_mode not in ('debug_node_preview','debug_flow_run') and (f.status<>'failed' or a.application_type='workflow')").bind(run).execute(&mut *tx).await?.rows_affected();
        loop {
            let n=sqlx::query("update flow_run_tool_callback_inbox set result_payload=null,raw_json_payloads=raw_json_payloads-'result_payload' where id in (select id from flow_run_tool_callback_inbox where flow_run_id=$1 and (result_payload is not null or raw_json_payloads ? 'result_payload') order by id limit $2)").bind(run).bind(batch).execute(&mut *tx).await?.rows_affected();
            tx.commit().await?;
            receipt.inbox_payloads_removed += n;
            receipt.checkpoints_removed += std::mem::take(&mut checkpoints_removed);
            if n < batch as u64 {
                break;
            }
            tx = self.pool().begin().await?;
            if !idle_after_lock(&mut tx, run).await? {
                tx.rollback().await?;
                return Ok(false);
            }
        }
        // Only adapter-owned identifiers below enter SQL. Node sidecars use the
        // section name, not the name of the physical payload column.
        for (table, fields) in [
            (
                "flow_runs",
                &[
                    "input_payload",
                    "output_payload",
                    "error_payload",
                    "log_context",
                ][..],
            ),
            (
                "node_run_details",
                &[
                    "input_payload",
                    "output_payload",
                    "error_payload",
                    "debug_payload",
                    "metrics_payload",
                ],
            ),
            ("runtime_events", &["payload"]),
            (
                "flow_run_callback_tasks",
                &[
                    "request_payload",
                    "response_payload",
                    "external_ref_payload",
                ],
            ),
            (
                "flow_run_callback_resume_attempts",
                &["response_payload", "error_payload"],
            ),
            (
                "flow_run_resume_claims",
                &["request_payload", "error_payload"],
            ),
            (
                "application_run_trace_node_contents",
                &["payload", "source_refs"],
            ),
            (
                "application_run_conversation_message_items",
                &["native_message"],
            ),
        ] {
            for &field in fields {
                let (id,column,owner)=match table {
                    "flow_runs"=>("id",field,"id=$1".to_string()),
                    "node_run_details"=>("node_run_id","payload",format!("section='{field}' and node_run_id in (select id from node_runs where flow_run_id=$1)")),
                    "runtime_events"=>("id",field,"flow_run_id=$1 and event_type='provider_output_item_done' and observation_body_content_id is null and observation_body_manifest_id is null and not (payload ?| array['_observation_body_ref','_client_archive_ref','_node_payload_ref','_context_occurrences'])".into()),
                    "application_run_conversation_message_items"=>("id",field,"flow_run_id=$1 and (source_occurrence_sequence is not null or native_message ? '_log_source_revision')".into()),
                    _=>("id",field,"flow_run_id=$1".into())
                };
                let mode = match (table, field) {
                    ("runtime_events", _) => "event",
                    ("application_run_trace_node_contents", "payload") => "trace",
                    ("flow_run_callback_tasks", "request_payload") => "callback_request",
                    (_, "request_payload" | "response_payload") => "callback_response",
                    _ => field,
                };
                let original =
                    format!("runtime_original_json({column},raw_json_payloads,'{field}')::text");
                let threshold = Self::run_json_threshold(mode).min(1024);
                let single_root = if mode == "native_message" {
                    "coalesce((raw_json_payloads#>'{native_message,tree}') ? 'r', false)"
                } else {
                    "false"
                };
                let select=format!("select {id},{original},{single_root} from {table} where {owner} and ($2::uuid is null or {id}>$2) and (raw_json_payloads->'{field}') is distinct from 'null'::jsonb and ({single_root} or ((raw_json_payloads->'{field}'->'v') is distinct from '1'::jsonb and octet_length(coalesce(raw_json_payloads->>'{field}',{column}::text))>={threshold})) order by {id} limit $3 for update");
                let slot = format!("jsonb_set(raw_json_payloads,'{{{field}}}',$3::jsonb->1,true)");
                let slot = if mode == "native_message" {
                    format!("case when $3::jsonb->1='null'::jsonb then raw_json_payloads-'native_message' else {slot} end")
                } else {
                    slot
                };
                let update=format!("update {table} set {column}=$3::jsonb->0,raw_json_payloads={slot} where {owner} and {id}=$2 returning {original}");
                let mut cursor = None::<Uuid>;
                loop {
                    let mut tx = self.pool().begin().await?;
                    if !idle_after_lock(&mut tx, run).await? {
                        tx.rollback().await?;
                        return Ok(false);
                    }
                    let rows: Vec<(Uuid, String, bool)> =
                        sqlx::query_as(AssertSqlSafe(select.as_str()))
                            .bind(run)
                            .bind(cursor)
                            .bind(batch)
                            .fetch_all(&mut *tx)
                            .await?;
                    let more = rows.len() as i64 == batch;
                    if !rows.is_empty() {
                        sqlx::query("select set_config('oneflowbase.repack_slot',$1,true)")
                            .bind(field)
                            .execute(&mut *tx)
                            .await?;
                    }
                    let mut hashes = std::collections::BTreeSet::new();
                    let mut parsed = Vec::with_capacity(rows.len());
                    let repairing_roots = rows.iter().any(|row| row.2);
                    for (key, raw, single_root) in rows {
                        let value = serde_json::from_str(&raw)?;
                        if mode == "native_message" {
                            Self::plan_native_message_hashes(&value, &mut hashes)?;
                        } else {
                            Self::plan_merkle_hashes(&value, &mut hashes)?;
                        }
                        parsed.push((key, raw, value, single_root));
                    }
                    if !parsed.is_empty() {
                        let app =
                            sqlx::query_scalar("select application_id from flow_runs where id=$1")
                                .bind(run)
                                .fetch_one(&mut *tx)
                                .await?;
                        // Pruning direct refs locks their old DAGs. Plan those keys
                        // together with replacement keys before taking either lock.
                        if repairing_roots {
                            hashes.extend(sqlx::query_scalar::<_, String>("select content_hash from runtime_canonical_contents where id in (select runtime_merkle_closure(array(select content_id from flow_run_canonical_content_refs where flow_run_id=$1)))").bind(run).fetch_all(&mut *tx).await?);
                        }
                        Self::lock_merkle_hashes_in_mode(&mut tx, app, hashes, repairing_roots)
                            .await?;
                    }
                    let mut fields = 0;
                    let mut orphans = 0;
                    for (key, raw, value, single_root) in parsed {
                        cursor = Some(key);
                        let Some(mut packet) =
                            Self::historical_json_parameter(&mut tx, run, mode, &value).await?
                        else {
                            return Err(anyhow!("missing historical JSON packet"));
                        };
                        if !packet[1].is_object() && !single_root {
                            continue;
                        }
                        if single_root && packet[1].is_null() {
                            // JSONB sorts object keys. Keep a lossless string when
                            // inlining would change the ordered original.
                            let inline: Value = sqlx::query_scalar("select $1::jsonb")
                                .bind(&packet[0])
                                .fetch_one(&mut *tx)
                                .await?;
                            if serde_json::to_vec(&inline)? != serde_json::to_vec(&value)? {
                                packet[1] = Value::String(raw.clone());
                            }
                        }
                        let restored: String = sqlx::query_scalar(AssertSqlSafe(update.as_str()))
                            .bind(run)
                            .bind(key)
                            .bind(packet)
                            .fetch_one(&mut *tx)
                            .await?;
                        // Ordered Rust values check keys, NUL and structure. PG numeric
                        // comparison also detects values rounded by Rust's f64 parser.
                        let exact:bool=sqlx::query_scalar(r"select regexp_replace($1::text,'(?<!\\)((?:\\\\)*)\\u0000','\1\\\\u0000','g')::jsonb = regexp_replace($2::text,'(?<!\\)((?:\\\\)*)\\u0000','\1\\\\u0000','g')::jsonb").bind(&raw).bind(&restored).fetch_one(&mut *tx).await?;
                        anyhow::ensure!(
                            exact
                                && serde_json::to_vec(&value)?
                                    == serde_json::to_vec(&serde_json::from_str::<Value>(
                                        &restored
                                    )?)?,
                            "historical {table}.{field} did not round trip for {key}"
                        );
                        fields += 1;
                    }
                    if repairing_roots {
                        let detached: Vec<Uuid> = sqlx::query_scalar("delete from flow_run_canonical_content_refs where flow_run_id=$1 and content_id not in (select runtime_run_merkle_roots($1)) returning content_id").bind(run).fetch_all(&mut *tx).await?;
                        // A shared root is detached, not removed. Count only nodes
                        // that actually disappear when the deferred collector runs.
                        let candidates: Vec<Uuid> =
                            sqlx::query_scalar("select runtime_merkle_closure($1)")
                                .bind(&detached)
                                .fetch_all(&mut *tx)
                                .await?;
                        sqlx::query("set constraints all immediate")
                            .execute(&mut *tx)
                            .await?;
                        let removed: i64 = sqlx::query_scalar("select count(*) from unnest($1::uuid[]) node where not exists(select from runtime_canonical_contents where id=node)").bind(candidates).fetch_one(&mut *tx).await?;
                        orphans = u64::try_from(removed)?;
                    }
                    tx.commit().await?;
                    receipt.merkle_fields += fields;
                    receipt.orphan_contents_removed += orphans;
                    if !more {
                        break;
                    }
                }
            }
        }
        Ok(true)
    }
}

impl PgControlPlaneStore {
    /// Canonical contents with observation ownership are disposable only after
    /// their last durable reference disappears. Generic standalone values do
    /// not grant this lifecycle permission merely by existing in the table.
    pub async fn reclaim_unreferenced_runtime_contents(
        &self,
        app: Option<Uuid>,
        batch: i64,
    ) -> Result<u64> {
        anyhow::ensure!(batch > 0, "maintenance batch size must be positive");
        let mut cursor = None::<Uuid>;
        let mut total = 0;
        loop {
            let ids:Vec<(Uuid,Uuid)>=sqlx::query_as(concat!("select c.id,c.application_id from runtime_canonical_contents c join runtime_observation_body_ownership o on o.content_id=c.id where ($1::uuid is null or c.application_id=$1) and ($2::uuid is null or c.id>$2) ",include_str!("without_content_owners.sql")," order by c.id limit $3")).bind(app).bind(cursor).bind(batch).fetch_all(self.pool()).await?;
            if ids.is_empty() {
                break;
            }
            cursor = ids.last().map(|r| r.0);
            // Take the writers' hash locks before the fresh owner recheck. A
            // concurrent run attaching the same object wins or waits safely.
            let mut groups = std::collections::BTreeMap::<Uuid, Vec<Uuid>>::new();
            for (id, app) in ids {
                groups.entry(app).or_default().push(id);
            }
            for (app, ids) in groups {
                let mut tx = self.pool().begin().await?;
                sqlx::query("select lock_runtime_canonical_hashes_exclusive($1,array(select c.content_hash from runtime_canonical_contents c where c.id in (select runtime_merkle_closure($2))))")
                    .bind(app)
                    .bind(&ids)
                    .execute(&mut *tx)
                    .await?;
                total+=sqlx::query(concat!("delete from runtime_canonical_contents c where c.application_id=$1 and c.id=any($2) and exists(select from runtime_observation_body_ownership o where o.content_id=c.id) ",include_str!("without_content_owners.sql"))).bind(app).bind(ids).execute(&mut *tx).await?.rows_affected();
                tx.commit().await?;
            }
        }
        Ok(total)
    }
}
