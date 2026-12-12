//! The compressed payload contains row projections and lossless JSON sidecars, never canonical bodies.
use super::*;
use futures_util::TryStreamExt;
use serde_json::value::RawValue;
use sqlx::{types::Json, Transaction};

// Raw JSON preserves PostgreSQL numerics without passing through a Rust f64.
pub(super) type Rows = Vec<Json<Box<RawValue>>>;

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(super) struct Directory {
    pub steps: Rows,
    pub sections: Rows,
}

fn decode(bytes: &[u8]) -> Result<Directory> {
    Ok(serde_json::from_slice(&zstd::stream::decode_all(bytes)?)?)
}

#[cfg(any(test, feature = "storage-maintenance"))]
pub(super) async fn pack(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    request: Uuid,
) -> Result<bool> {
    // Caller holds the flow writer lock, before this capture lock.
    let eligible = sqlx::query_scalar::<_, Uuid>("select request_id from client_trajectory_captures where request_id=$1 and flow_run_id=$2 and record_id is null and status in ('complete','incomplete') and not directory_packed for update")
        .bind(request).bind(run).fetch_optional(&mut **tx).await?;
    if eligible.is_none() {
        return Ok(false);
    }
    let steps = sqlx::query_scalar("select to_jsonb(s) from client_trajectory_steps s where request_id=$1 and flow_run_id=$2 order by event_sequence,id").bind(request).bind(run).fetch_all(&mut **tx).await?;
    let sections = sqlx::query_scalar("select to_jsonb(s) from client_trajectory_sections s where request_id=$1 and flow_run_id=$2 order by event_sequence,id").bind(request).bind(run).fetch_all(&mut **tx).await?;
    let directory = Directory { steps, sections };
    let bytes = serde_json::to_vec(&directory)?;
    let packed = zstd::stream::encode_all(bytes.as_slice(), 3)?;
    anyhow::ensure!(
        zstd::stream::decode_all(packed.as_slice())? == bytes,
        "client directory verification failed"
    );
    // Prove the SQL decoder uses the same restored step as the physical reader.
    // Compare JSON text, not jsonb: restored originals may contain escaped NUL.
    let same: bool = sqlx::query_scalar(
        r#"
        select not exists (
            select 1 from jsonb_populate_recordset(null::client_trajectory_steps,$1) p
            where p.semantic_metadata_restored and client_directory_body(p)::text is distinct from
                client_trajectory_step_storage_body(p.id,p.flow_run_id)::text
        )
    "#,
    )
    .bind(Json(&directory.steps))
    .fetch_one(&mut **tx)
    .await?;
    anyhow::ensure!(same, "packed step restoration mismatch");
    sqlx::query("select lock_runtime_canonical_hashes_exclusive(f.application_id,array(select c.content_hash from client_trajectory_sections s join runtime_canonical_contents c on c.id=s.content_id where s.request_id=$1 and s.flow_run_id=f.id)) from flow_runs f where f.id=$2").bind(request).bind(run).execute(&mut **tx).await?;
    sqlx::query(include_str!("publish_directory.sql"))
        .bind(request)
        .bind(run)
        .bind(packed)
        .execute(&mut **tx)
        .await?;
    sqlx::query("delete from client_trajectory_sections where request_id=$1 and flow_run_id=$2")
        .bind(request)
        .bind(run)
        .execute(&mut **tx)
        .await?;
    sqlx::query("delete from client_trajectory_steps where request_id=$1 and flow_run_id=$2")
        .bind(request)
        .bind(run)
        .execute(&mut **tx)
        .await?;
    Ok(true)
}

// A late append can reopen a directory. Transfer ownership before releasing packed references.
pub(super) async fn reopen(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    request: Uuid,
    new_section: Option<&Value>,
) -> Result<()> {
    let bytes: Option<Vec<u8>> = sqlx::query_scalar("select packed_directory from client_trajectory_captures where request_id=$1 and flow_run_id=$2 and directory_packed for update").bind(request).bind(run).fetch_optional(&mut **tx).await?;
    if let Some(bytes) = bytes {
        let new_hash = new_section
            .map(canonical_runtime_json_identity)
            .transpose()?
            .map(|(h, _)| h);
        sqlx::query("select lock_runtime_canonical_hashes_exclusive(f.application_id,array(select c.content_hash from runtime_canonical_contents c where c.id=any(cap.packed_content_ids) union all select $3::text where $3 is not null)) from flow_runs f join client_trajectory_captures cap on cap.flow_run_id=f.id where f.id=$1 and cap.request_id=$2").bind(run).bind(request).bind(new_hash).execute(&mut **tx).await?;
        let dir = decode(&bytes)?;
        sqlx::query("insert into client_trajectory_steps select * from jsonb_populate_recordset(null::client_trajectory_steps,$1)").bind(Json(dir.steps)).execute(&mut **tx).await?;
        sqlx::query("insert into client_trajectory_sections select * from jsonb_populate_recordset(null::client_trajectory_sections,$1)").bind(Json(dir.sections)).execute(&mut **tx).await?;
        sqlx::query("update client_trajectory_captures set directory_packed=false,packed_directory=null,legacy_section_locators=null,packed_step_ids='{}',packed_content_ids='{}',emitted_response_ids='{}',last_emitted_assistant_text=null,last_emitted_assistant_sequence=null where request_id=$1").bind(request).execute(&mut **tx).await?;
    }
    Ok(())
}

// Keep unpacked rows and their packed replacements in a single MVCC snapshot.
pub(super) async fn snapshot(
    pool: &sqlx::PgPool,
    run: Uuid,
    request: Option<Uuid>,
    step: Option<Uuid>,
) -> Result<(Transaction<'_, Postgres>, Directory)> {
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut *tx)
        .await?;
    let mut all = Directory::default();
    {
        let mut captures = sqlx::query_scalar::<_,Vec<u8>>("select packed_directory from client_trajectory_captures where flow_run_id=$1 and ($2::uuid is null or request_id=$2) and directory_packed and ($3::uuid is null or packed_step_ids @> array[$3])")
            .bind(run).bind(request).bind(step).fetch(&mut *tx);
        while let Some(bytes) = captures.try_next().await? {
            let dir = decode(&bytes)?;
            all.steps.extend(dir.steps);
            if step.is_some() {
                all.sections.extend(dir.sections);
            }
        }
    }
    Ok((tx, all))
}
