//! Narrow client occurrences; all content sharing is proved on restored Values.
use super::*;
use sqlx::postgres::PgRow;

pub(super) fn step_metadata(body: Value, restored: bool) -> Result<Value> {
    anyhow::ensure!(restored, "client legacy step format is unsupported");
    Ok(body)
}

fn contains_nul(value: &Value) -> bool {
    match value {
        Value::String(value) => value.contains('\0'),
        Value::Array(items) => items.iter().any(contains_nul),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key.contains('\0') || contains_nul(value)),
        _ => false,
    }
}

pub(super) async fn write_step(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    input: &AppendClientTrajectoryInput,
    step: &ClientTrajectoryStep,
    sequence: i64,
    already_owned_by_request: bool,
) -> Result<()> {
    let previous:Option<(i64,Value)>=sqlx::query_as("select timing_sequence,runtime_original_json(to_jsonb(observed_at),raw_json_payloads,'observed_at') from client_trajectory_steps where id=$1 and request_id=$2 and timing_sequence is not null")
        .bind(step.id).bind(input.request_id).fetch_optional(&mut **tx).await?;
    if let Some((timing, observed)) = previous {
        if observed != json!(input.observed_at) {
            let (hash, size) = value_identity(&json!({"observed_at":observed}))?;
            sqlx::query("insert into client_trajectory_sections(id,step_id,request_id,flow_run_id,node_run_id,event_sequence,section,body_kind,observed_at,raw_json_payloads,value_digest,value_byte_size) select $2,id,request_id,flow_run_id,node_run_id,$3,'timing','timing',observed_at,raw_json_payloads-'metadata',$4,$5 from client_trajectory_steps where id=$1")
                .bind(step.id).bind(Uuid::now_v7()).bind(timing).bind(digest_bytes(&hash)?).bind(size).execute(&mut **tx).await?;
            sqlx::query("update client_trajectory_steps set timing_sequence=null where id=$1")
                .bind(step.id)
                .execute(&mut **tx)
                .await?;
        }
    }
    let (metadata, layout) = compact_metadata(
        serde_json::to_value(step)?,
        step.id,
        input.request_id,
        input.flow_run_id,
        input.node_run_id,
        &json!(input.observed_at),
    )?;
    let (projection, mut originals) = lossless_json_columns("metadata", &metadata);
    let (observed_at, at_originals) =
        lossless_json_columns("observed_at", &json!(input.observed_at));
    originals
        .as_object_mut()
        .expect("originals object")
        .extend(at_originals.as_object().expect("originals object").clone());
    let changed=sqlx::query(r#"
        insert into client_trajectory_steps(id,request_id,flow_run_id,node_run_id,event_sequence,metadata,
            raw_json_payloads,observed_at,semantic_metadata_restored,metadata_compact,metadata_layout)
        values($1,$2,$3,$4,$5,$6,$7,($8::jsonb->>0),true,true,$9)
        on conflict(id) do update set metadata=excluded.metadata,raw_json_payloads=excluded.raw_json_payloads,
            observed_at=excluded.observed_at,semantic_metadata_restored=true,metadata_compact=true,
            metadata_layout=excluded.metadata_layout
        where client_trajectory_steps.request_id=excluded.request_id
            and client_trajectory_steps.flow_run_id=excluded.flow_run_id
            and client_trajectory_steps.node_run_id is not distinct from excluded.node_run_id
    "#).bind(step.id).bind(input.request_id).bind(input.flow_run_id).bind(input.node_run_id)
        .bind(sequence).bind(projection).bind(originals)
        .bind(json!([observed_at])).bind(layout).execute(&mut **tx).await?.rows_affected();
    let packed_owner: bool = if already_owned_by_request {
        false
    } else {
        sqlx::query_scalar("select (select count(*) from client_trajectory_captures where directory_packed and packed_step_ids @> array[$1::uuid]) > 0")
            .bind(step.id)
            .fetch_one(&mut **tx)
            .await?
    };
    anyhow::ensure!(
        changed == 1 && !packed_owner,
        "client trajectory step scope mismatch"
    );
    Ok(())
}

fn value_identity(value: &Value) -> Result<(String, i64)> {
    canonical_runtime_json_identity(value)
}

fn digest_bytes(hash: &str) -> Result<Vec<u8>> {
    let hex = hash
        .strip_prefix("sha256:")
        .ok_or_else(|| anyhow!("client section hash invalid"))?;
    anyhow::ensure!(
        hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "client section hash invalid"
    );
    (0..32)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(Into::into))
        .collect()
}

// Every DTO key must exist in the original before missing keys acquire dense defaults.
const STEP_METADATA_KEYS: &[&str] = &[
    "id",
    "request_id",
    "sequence",
    "created_at",
    "category",
    "name",
    "namespace",
    "preview",
    "parameters_preview",
    "result_preview",
    "status",
    "origin",
    "protocol",
    "transport",
    "flow_run_id",
    "node_run_id",
    "parent_id",
    "call_id",
    "item_id",
    "response_id",
    "turn_id",
    "related_step_id",
    "available_sections",
];

fn dense_metadata_eligible(metadata: &Value, observed_at: &Value) -> bool {
    // PostgreSQL JSON field extraction rejects actual NUL anywhere in its input.
    // Keep such originals in the existing text-preserving identity-only layout.
    !contains_nul(metadata)
        && !contains_nul(observed_at)
        && metadata.as_object().is_some_and(|fields| {
            STEP_METADATA_KEYS
                .iter()
                .all(|key| fields.contains_key(*key))
        })
}

fn compact_metadata(
    mut metadata: Value,
    id: Uuid,
    request: Uuid,
    flow: Uuid,
    node: Option<Uuid>,
    observed_at: &Value,
) -> Result<(Value, i16)> {
    let dense = dense_metadata_eligible(&metadata, observed_at);
    let expected = json!({"id":id,"request_id":request,"flow_run_id":flow,"node_run_id":node});
    let fields = metadata
        .as_object_mut()
        .ok_or_else(|| anyhow!("client step metadata object unavailable"))?;
    for (key, value) in expected.as_object().expect("identities object") {
        anyhow::ensure!(
            fields.get(key) == Some(value),
            "client step metadata identity mismatch"
        );
    }
    for key in ["id", "request_id", "flow_run_id", "node_run_id"] {
        fields.remove(key);
    }
    if dense {
        // Snapshot all equality sources before removing anything: these relations
        // concern the original values, including explicit nulls and unknown keys.
        let category = fields["category"].clone();
        let name = fields["name"].clone();
        let preview = fields["preview"].clone();
        let defaults = [
            ("namespace", Value::Null),
            ("parameters_preview", Value::Null),
            ("call_id", Value::Null),
            ("item_id", Value::Null),
            ("response_id", Value::Null),
            ("turn_id", Value::Null),
            ("related_step_id", Value::Null),
            ("sequence", json!(0)),
            ("protocol", json!("responses")),
            ("transport", json!("http")),
            ("status", json!("submitted")),
            ("created_at", observed_at.clone()),
            ("parent_id", json!(request)),
            ("name", category),
            ("preview", name),
            ("result_preview", preview),
        ];
        for (key, value) in defaults {
            if fields.get(key) == Some(&value) {
                fields.remove(key);
            }
        }
    }
    Ok((metadata, i16::from(dense)))
}

fn locate<'a>(body: &'a Value, path: &[String]) -> Result<&'a Value> {
    // Limit locators to the actual protocol fields emitted by classification.
    // Other shapes simply own a canonical body with the empty path.
    anyhow::ensure!(
        path.is_empty()
            || path.len() == 1
                && ["arguments", "input", "output", "content", "summary"]
                    .contains(&path[0].as_str()),
        "client section locator invalid"
    );
    if path.is_empty() {
        Ok(body)
    } else {
        body.get(&path[0])
            .ok_or_else(|| anyhow!("client section locator unavailable"))
    }
}

async fn shared_overview_child(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    input: &AppendClientTrajectoryInput,
    step_id: Uuid,
    section: &str,
    value: &Value,
) -> Result<Option<(Uuid, Vec<String>)>> {
    let keys: &[&str] = match section {
        "parameters" => &["arguments", "input"],
        "result" => &["output", "content", "summary"],
        _ => return Ok(None),
    };
    // Restore the entire overview before comparing its child. Never use SQL
    // JSONB equality or a hash as proof of the original section value.
    // Locate the target metadata before joining bodies: otherwise a cached
    // plan can walk all application bodies and expand their history references.
    let rows = sqlx::query(r#"
        with overview as materialized (
            select content_id,content_path,flow_run_id,event_sequence
            from client_trajectory_sections
            where flow_run_id=$1 and request_id=$2 and step_id=$3
                and section='overview' and body_kind='content'
        )
        select p.content_id,p.content_path,runtime_original_json(c.content,c.raw_json_payloads,'content') as body
        from overview p join flow_runs f on f.id=p.flow_run_id
        join runtime_canonical_contents c on c.id=p.content_id and c.scope_id=f.scope_id and c.application_id=f.application_id
        where f.id=$1
        order by p.event_sequence desc
    "#).bind(input.flow_run_id).bind(input.request_id).bind(step_id).fetch_all(&mut **tx).await?;
    for row in rows {
        let body: Value = row.get("body");
        let path: Vec<String> = row.get("content_path");
        // Overviews are full immutable bodies, never another child locator.
        anyhow::ensure!(path.is_empty(), "client overview locator invalid");
        for key in keys {
            if body.get(*key).is_some_and(|candidate| candidate == value) {
                return Ok(Some((row.get("content_id"), vec![(*key).to_owned()])));
            }
        }
    }
    Ok(None)
}

pub(super) async fn write_section(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    input: &AppendClientTrajectoryInput,
    sequence: i64,
    flow_scope: &FlowContentScope,
) -> Result<()> {
    let ClientTrajectoryFact::Section {
        step_id,
        section,
        value,
    } = &input.fact
    else {
        return Err(anyhow!("client trajectory section fact required"));
    };
    let step_id = *step_id;
    if section == "timing" {
        let observed: Option<Value> = sqlx::query_scalar("select runtime_original_json(to_jsonb(s.observed_at),s.raw_json_payloads,'observed_at') from client_trajectory_steps s where s.id=$1 and s.request_id=$2 and s.timing_sequence is null and not exists(select 1 from client_trajectory_sections p where p.step_id=s.id and p.request_id=s.request_id and p.section='timing')")
            .bind(step_id).bind(input.request_id).fetch_optional(&mut **tx).await?;
        if observed.is_some_and(|observed| *value == json!({"observed_at":observed})) {
            sqlx::query("update client_trajectory_steps set timing_sequence=$2 where id=$1")
                .bind(step_id)
                .bind(sequence)
                .execute(&mut **tx)
                .await?;
            return Ok(());
        }
    }
    let id = Uuid::now_v7();
    let (value_hash, value_byte_size) = value_identity(value)?;
    let value_digest = digest_bytes(&value_hash)?;
    let mut content_id = None;
    let mut content_path = Vec::<String>::new();
    let body_kind = if section == "timing" && *value == json!({"observed_at":input.observed_at}) {
        "timing"
    } else {
        if let Some((id, path)) = shared_overview_child(tx, input, step_id, section, value).await? {
            content_id = Some(id);
            content_path = path;
        } else {
            let (id, _, _, created) = put_canonical_runtime_content_with_creation(
                tx,
                flow_scope.scope_id,
                flow_scope.application_id,
                value,
            )
            .await?;
            if created {
                sqlx::query(
                    "insert into runtime_observation_body_ownership(content_id) values($1)",
                )
                .bind(id)
                .execute(&mut **tx)
                .await?;
            }
            content_id = Some(id);
        }
        "content"
    };
    let (observed_at, originals) = lossless_json_columns("observed_at", &json!(input.observed_at));
    sqlx::query(r#"
        insert into client_trajectory_sections(id,event_id,request_id,step_id,flow_run_id,node_run_id,section,event_sequence,
            content_id,content_path,body_kind,observed_at,raw_json_payloads,value_hash,value_byte_size,value_digest)
        values($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,($12::jsonb#>>'{}'),$13,NULL,$15,$14)
        on conflict(id) do update set content_id=excluded.content_id,content_path=excluded.content_path,
            body_kind=excluded.body_kind,observed_at=excluded.observed_at,raw_json_payloads=excluded.raw_json_payloads,
            value_hash=excluded.value_hash,value_byte_size=excluded.value_byte_size,value_digest=excluded.value_digest
        where client_trajectory_sections.event_id=excluded.event_id
            and client_trajectory_sections.flow_run_id=excluded.flow_run_id
            and client_trajectory_sections.request_id=excluded.request_id
            and client_trajectory_sections.step_id=excluded.step_id
            and client_trajectory_sections.section=excluded.section
            and client_trajectory_sections.event_sequence=excluded.event_sequence
    "#).bind(id).bind(None::<Uuid>).bind(input.request_id).bind(step_id).bind(input.flow_run_id).bind(input.node_run_id)
        .bind(section).bind(sequence).bind(content_id).bind(&content_path).bind(body_kind).bind(observed_at).bind(originals)
        .bind(value_digest).bind(value_byte_size).execute(&mut **tx).await?;
    Ok(())
}

#[cfg(any(test, feature = "storage-maintenance"))]
const SECTION_ROWS: &str = r#"
    select p.event_sequence,p.body_kind,p.content_path,coalesce(p.value_hash,'sha256:'||encode(p.value_digest,'hex')) as value_hash,p.value_byte_size,
        runtime_original_json(to_jsonb(p.observed_at),p.raw_json_payloads,'observed_at') as observed_at,
        case when p.body_kind='content' then runtime_original_json(c.content,c.raw_json_payloads,'content') end as body
    from client_trajectory_sections p join flow_runs f on f.id=p.flow_run_id
    left join runtime_canonical_contents c on c.id=p.content_id and c.scope_id=f.scope_id and c.application_id=f.application_id
    where p.flow_run_id=$1 and p.request_id=$2 and p.step_id=$3 and p.section=$4 and p.event_sequence>$5
    order by p.event_sequence limit $6
"#;

pub(super) async fn section_rows(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    steps: sqlx::types::Json<directory::Rows>,
    sections: sqlx::types::Json<directory::Rows>,
    flow_run_id: Uuid,
    request_id: Uuid,
    step_id: Uuid,
    section: &str,
    cursor: i64,
    limit: i64,
) -> Result<Vec<PgRow>> {
    Ok(sqlx::query(include_str!("read_sections.sql"))
        .bind(flow_run_id)
        .bind(request_id)
        .bind(step_id)
        .bind(section)
        .bind(cursor)
        .bind(limit)
        .bind(sections)
        .bind(steps)
        .fetch_all(&mut **tx)
        .await?)
}

pub(super) fn restore_section(row: &PgRow) -> Result<Value> {
    let body_kind: String = row.try_get("body_kind")?;
    let value = match body_kind.as_str() {
        "legacy" => {
            return Err(anyhow!(
                "legacy client trajectory section format is unsupported"
            ))
        }
        "step_timing" => {
            return Ok(json!({"observed_at": row.try_get::<Value, _>("observed_at")?}))
        }
        "timing" => json!({"observed_at": row.try_get::<Value, _>("observed_at")?}),
        "content" => {
            let body: Value = row.try_get("body")?;
            let path: Vec<String> = row.try_get("content_path")?;
            locate(&body, &path)?.clone()
        }
        _ => return Err(anyhow!("client section body kind invalid")),
    };
    let expected_hash: String = row.try_get("value_hash")?;
    let expected_size: i64 = row.try_get("value_byte_size")?;
    let (hash, size) = value_identity(&value)?;
    anyhow::ensure!(
        hash == expected_hash && size == expected_size,
        "client section value integrity mismatch"
    );
    Ok(value)
}

#[cfg(any(test, feature = "storage-maintenance"))]
impl PgControlPlaneStore {
    /// Compact one bounded directory batch from an explicit run allowlist.
    /// Verify restored originals before publication; any mismatch rolls back the batch.
    #[cfg(test)]
    pub(crate) async fn compact_client_trajectory_directories(
        &self,
        run_ids: &[Uuid],
        batch_size: i64,
    ) -> Result<u64> {
        self.compact_client_trajectory_directories_guarded(run_ids, batch_size, None)
            .await
    }

    pub(crate) async fn compact_client_trajectory_directories_guarded(
        &self,
        run_ids: &[Uuid],
        batch_size: i64,
        idle_run: Option<Uuid>,
    ) -> Result<u64> {
        anyhow::ensure!(
            batch_size > 0,
            "client directory compaction batch size invalid"
        );
        if run_ids.is_empty() {
            return Ok(0);
        }
        let mut runs = run_ids.to_vec();
        runs.sort_unstable();
        runs.dedup();
        let Some(mut tx) = self.retained_batch(idle_run).await? else {
            return Ok(0);
        };
        for run in &runs {
            let exists: Option<Uuid> =
                sqlx::query_scalar("select id from flow_runs where id=$1 for no key update")
                    .bind(run)
                    .fetch_optional(&mut *tx)
                    .await?;
            anyhow::ensure!(
                exists.is_some(),
                "client directory compaction run unavailable"
            );
        }
        // Parse complete originals in Rust: PostgreSQL JSON key enumeration can
        // reject unknown NUL keys. Keyset pages skip already compacted partial or
        // NUL-bearing shapes without hiding eligible rows later in the run.
        let mut rows = Vec::new();
        let mut cursor: Option<(Uuid, i64, Uuid)> = None;
        loop {
            let candidates = sqlx::query(r#"
                select id,request_id,flow_run_id,node_run_id,event_sequence,metadata_compact,
                    client_trajectory_step_storage_body(id,flow_run_id) as original,
                    runtime_original_json(to_jsonb(observed_at),raw_json_payloads,'observed_at') as original_observed_at,
                    raw_json_payloads
                from client_trajectory_steps
                where flow_run_id=any($1) and semantic_metadata_restored and metadata_layout=0
                    and ($3::uuid is null or (flow_run_id,event_sequence,id)>($3,$4,$5))
                order by flow_run_id,event_sequence,id limit $2
            "#)
            .bind(&runs)
            .bind(batch_size)
            .bind(cursor.map(|value| value.0))
            .bind(cursor.map(|value| value.1))
            .bind(cursor.map(|value| value.2))
            .fetch_all(&mut *tx)
            .await?;
            if candidates.is_empty() {
                break;
            }
            for row in candidates {
                cursor = Some((
                    row.try_get("flow_run_id")?,
                    row.try_get("event_sequence")?,
                    row.try_get("id")?,
                ));
                let original: Value = row.try_get("original")?;
                let observed_at: Value = row.try_get("original_observed_at")?;
                if !row.try_get::<bool, _>("metadata_compact")?
                    || dense_metadata_eligible(&original, &observed_at)
                {
                    rows.push(row);
                    if i64::try_from(rows.len())? == batch_size {
                        break;
                    }
                }
            }
            if i64::try_from(rows.len())? == batch_size {
                break;
            }
        }
        let mut count = u64::try_from(rows.len())?;
        for row in rows {
            let id: Uuid = row.try_get("id")?;
            let original: Value = row.try_get("original")?;
            let valid: bool = sqlx::query_scalar("select exists(select 1 from client_trajectory_captures where request_id=$1 and flow_run_id=$2 and node_run_id is not distinct from $3)")
                .bind(row.try_get::<Uuid,_>("request_id")?).bind(row.try_get::<Uuid,_>("flow_run_id")?)
                .bind(row.try_get::<Option<Uuid>,_>("node_run_id")?).fetch_one(&mut *tx).await?;
            anyhow::ensure!(valid, "client compact step scope mismatch");
            let (compact, layout) = compact_metadata(
                original.clone(),
                id,
                row.try_get("request_id")?,
                row.try_get("flow_run_id")?,
                row.try_get("node_run_id")?,
                &row.try_get::<Value, _>("original_observed_at")?,
            )?;
            let (projection, metadata_originals) = lossless_json_columns("metadata", &compact);
            let mut originals: Value = row.try_get("raw_json_payloads")?;
            let fields = originals
                .as_object_mut()
                .ok_or_else(|| anyhow!("client metadata originals invalid"))?;
            fields.remove("metadata");
            fields.extend(
                metadata_originals
                    .as_object()
                    .expect("originals object")
                    .clone(),
            );
            sqlx::query("update client_trajectory_steps set metadata=$2,raw_json_payloads=$3,metadata_compact=true,metadata_layout=$4 where id=$1 and metadata_layout=0")
                .bind(id).bind(projection).bind(originals).bind(layout).execute(&mut *tx).await?;
            let restored: Value = sqlx::query_scalar("select client_trajectory_step_storage_body(id,flow_run_id) from client_trajectory_steps where id=$1")
                .bind(id).fetch_one(&mut *tx).await?;
            anyhow::ensure!(
                restored == original,
                "client compact step original mismatch"
            );
        }
        let remaining = batch_size - i64::try_from(count)?;
        // Only valid SHA text identities are conversion candidates. Invalid text remains
        // visible to normal reader integrity checks, rather than being silently repaired.
        let query = SECTION_ROWS.replace("select p.event_sequence", "select p.id,p.request_id,p.step_id,p.flow_run_id,p.node_run_id,p.event_sequence")
            .replace("where p.flow_run_id=$1 and p.request_id=$2 and p.step_id=$3 and p.section=$4 and p.event_sequence>$5", "where p.flow_run_id=any($1) and p.body_kind in ('content','timing') and p.value_hash ~ '^sha256:[0-9a-f]{64}$'")
            .replace("order by p.event_sequence limit $6", "order by p.flow_run_id,p.event_sequence,p.id limit $2");
        // SQL safety: SECTION_ROWS replacements use only literal SQL fragments; trajectory identifiers remain bound.
        let rows = sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind(&runs)
            .bind(remaining)
            .fetch_all(&mut *tx)
            .await?;
        count += u64::try_from(rows.len())?;
        for row in rows {
            let id: Uuid = row.try_get("id")?;
            let valid: bool = sqlx::query_scalar(r#"
                select exists(select 1 from client_trajectory_steps s
                    join client_trajectory_captures c on c.request_id=s.request_id
                    where s.id=$1 and s.request_id=$2 and s.flow_run_id=$3
                    and s.node_run_id is not distinct from $4
                    and c.flow_run_id=s.flow_run_id and c.node_run_id is not distinct from s.node_run_id)
            "#).bind(row.try_get::<Uuid,_>("step_id")?).bind(row.try_get::<Uuid,_>("request_id")?)
                .bind(row.try_get::<Uuid,_>("flow_run_id")?).bind(row.try_get::<Option<Uuid>,_>("node_run_id")?)
                .fetch_one(&mut *tx).await?;
            anyhow::ensure!(valid, "client compact section scope mismatch");
            let original = restore_section(&row)?;
            let (hash, _) = value_identity(&original)?;
            sqlx::query(
                "update client_trajectory_sections set value_digest=$2,value_hash=NULL where id=$1",
            )
            .bind(id)
            .bind(digest_bytes(&hash)?)
            .execute(&mut *tx)
            .await?;
            let restored_query = SECTION_ROWS.replace("where p.flow_run_id=$1 and p.request_id=$2 and p.step_id=$3 and p.section=$4 and p.event_sequence>$5", "where p.id=$1")
                .replace("order by p.event_sequence limit $6", "");
            let restored = sqlx::query(sqlx::AssertSqlSafe(restored_query.as_str()))
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            anyhow::ensure!(
                restore_section(&restored)? == original,
                "client compact section original mismatch"
            );
        }
        // Only the single, unanchored timing occurrence can use the step's
        // sequence slot. Leave historical event anchors and differing clocks intact.
        let timings=sqlx::query(r#"select p.id,p.step_id,p.event_sequence,p.body_kind,p.value_byte_size,
            coalesce(p.value_hash,'sha256:'||encode(p.value_digest,'hex')) as value_hash,
            runtime_original_json(to_jsonb(p.observed_at),p.raw_json_payloads,'observed_at') as observed_at
            from client_trajectory_sections p join client_trajectory_steps s on s.id=p.step_id
              and s.request_id=p.request_id and s.flow_run_id=p.flow_run_id
              and s.node_run_id is not distinct from p.node_run_id
            where p.flow_run_id=any($1) and p.body_kind='timing' and p.section='timing' and p.event_id is null
              and s.timing_sequence is null and not exists(select 1 from client_trajectory_sections other
                where other.request_id=p.request_id and other.step_id=p.step_id and other.section='timing' and other.id<>p.id)
              and runtime_original_json(to_jsonb(p.observed_at),p.raw_json_payloads,'observed_at')::text
                =runtime_original_json(to_jsonb(s.observed_at),s.raw_json_payloads,'observed_at')::text
            order by p.id limit $2 for update of s,p"#).bind(&runs).bind(batch_size-i64::try_from(count)?).fetch_all(&mut *tx).await?;
        for row in timings {
            restore_section(&row)?;
            sqlx::query("update client_trajectory_steps set timing_sequence=$2 where id=$1")
                .bind(row.try_get::<Uuid, _>("step_id")?)
                .bind(row.try_get::<i64, _>("event_sequence")?)
                .execute(&mut *tx)
                .await?;
            sqlx::query("delete from client_trajectory_sections where id=$1")
                .bind(row.try_get::<Uuid, _>("id")?)
                .execute(&mut *tx)
                .await?;
            count += 1;
        }
        let requests:Vec<(Uuid,Uuid)>=sqlx::query_as("select flow_run_id,request_id from client_trajectory_captures where flow_run_id=any($1) and record_id is null and status in ('complete','incomplete') and not directory_packed order by flow_run_id,request_id limit $2")
            .bind(&runs).bind(batch_size-i64::try_from(count)?).fetch_all(&mut *tx).await?;
        let request_ids: Vec<Uuid> = requests.iter().map(|(_, id)| *id).collect();
        let groups:Vec<(Uuid,Vec<String>)>=sqlx::query_as("select c.application_id,array_agg(c.content_hash) from client_trajectory_sections s join runtime_canonical_contents c on c.id=s.content_id where s.request_id=any($1) group by c.application_id order by c.application_id").bind(request_ids).fetch_all(&mut *tx).await?;
        for (app, hashes) in groups {
            sqlx::query("select lock_runtime_canonical_hashes_exclusive($1,$2)")
                .bind(app)
                .bind(hashes)
                .execute(&mut *tx)
                .await?;
        }
        for (run, request) in requests {
            count += u64::from(directory::pack(&mut tx, run, request).await?);
        }
        tx.commit().await?;
        Ok(count)
    }
}
