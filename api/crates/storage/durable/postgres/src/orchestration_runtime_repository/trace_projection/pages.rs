//! Cold trace pages. Never encode the parsed Value: PG's JSONB text is the
//! original here, including numeric scale and the database's key ordering.
use super::*;
use sha2::{Digest, Sha256};

// A format bound, not a run limit. Each group covers at most 64 small inline
// rows. Leave oversized rows to the normal JSON owner. Allow JSON escaping.
const MAX_DECODED: usize = 256 * 1024;
type Entries = Vec<(Uuid, String)>;

pub(crate) fn decode(
    bytes: &[u8],
    digest: &[u8],
    run: Uuid,
    scope: Uuid,
    anchor: Uuid,
) -> Result<Entries> {
    anyhow::ensure!(
        &Sha256::digest(bytes)[..] == digest,
        "trace page checksum mismatch"
    );
    let raw = zstd::bulk::decompress(bytes, MAX_DECODED)?;
    let (version, owner, workspace, rows): (u8, Uuid, Uuid, Entries) =
        serde_json::from_slice(&raw)?;
    anyhow::ensure!(
        version == 1
            && (owner, workspace) == (run, scope)
            && rows.first().map(|r| r.0) == Some(anchor)
            && rows.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "invalid trace page identity"
    );
    Ok(rows)
}

pub(super) fn payload(row: &sqlx::postgres::PgRow) -> Result<Value> {
    let Some(anchor) = row.try_get::<Option<Uuid>, _>("trace_anchor")? else {
        return Ok(row.try_get("payload")?);
    };
    let id: Uuid = row.try_get("trace_node_id")?;
    let entries = decode(
        row.try_get("trace_page")?,
        row.try_get("trace_digest")?,
        row.try_get("flow_run_id")?,
        row.try_get("scope_id")?,
        anchor,
    )?;
    let (_, raw) = entries
        .into_iter()
        .find(|entry| entry.0 == id)
        .ok_or_else(|| anyhow!("missing trace page member"))?;
    Ok(serde_json::from_str(&raw)?)
}

// Caller holds the parent run lock. Restore *all* members before any diff,
// privacy scan or delete. A missing anchor, foreign row or failed byte check
// aborts the enclosing transaction, including previously restored pages.
pub(super) async fn restore(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    run: Uuid,
    scope: Uuid,
) -> Result<()> {
    // Inclusive lower bound: a surviving member of the previous page is
    // invalid, not a reason to advance past it. Use the partial page index.
    let mut cursor = Uuid::nil();
    loop {
        let next = sqlx::query_as::<_, (Uuid, Vec<u8>, Vec<u8>)>(
            "select trace_node_id,trace_digest,trace_page from application_run_trace_node_contents
             where flow_run_id=$1 and trace_anchor is not null and trace_anchor >= $2
             order by trace_anchor, trace_node_id limit 1 for update",
        )
        .bind(run)
        .bind(cursor)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((anchor, digest, bytes)) = next else {
            return Ok(());
        };
        let rows = decode(&bytes, &digest, run, scope, anchor)?;
        let (ids, originals): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        let restored: i64 = sqlx::query_scalar(
            "with changed as (
                update application_run_trace_node_contents c
                set payload=m.body::jsonb,trace_anchor=null,trace_page=null,trace_digest=null
                from unnest($4::uuid[],$5::text[]) m(id,body), application_run_trace_nodes n
                where c.flow_run_id=$1 and c.scope_id=$2 and c.trace_anchor=$3 and c.trace_digest=$6
                  and c.trace_node_id=m.id and n.trace_node_id=m.id and n.flow_run_id=$1 and n.scope_id=$2
                returning c.payload::text=m.body as exact
             ) select count(*) from changed where exact")
            .bind(run).bind(scope).bind(anchor).bind(&ids).bind(&originals).bind(digest)
            .fetch_one(&mut **tx).await?;
        anyhow::ensure!(
            restored as usize == ids.len(),
            "incomplete trace page restore"
        );
        cursor = anchor;
    }
}

#[cfg(any(test, feature = "storage-maintenance"))]
impl PgControlPlaneStore {
    /// Explicit maintenance only. Returns changed content rows, not page count.
    pub async fn compact_idle_trace_pages(&self, run: Uuid) -> Result<u64> {
        let Some(mut tx) = self.retained_batch(Some(run)).await? else {
            return Ok(0);
        };
        // A parent FK can cascade across runs in malformed historical data.
        let scope: Option<Uuid> = sqlx::query_scalar(
            "select scope_id from flow_runs where id=$1 and not exists (
                select from application_run_trace_nodes n join application_run_trace_nodes p
                  on p.trace_node_id=n.parent_trace_node_id
                where n.flow_run_id=$1 and p.flow_run_id<>$1)",
        )
        .bind(run)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(scope) = scope else {
            tx.rollback().await?;
            return Ok(0);
        };
        let mut cursor = None::<Uuid>;
        let mut changed = 0;
        loop {
            // Stable group boundaries even on retry. No sidecars or canonical
            // references move. Keep both inline slots below historical repack.
            let batch = sqlx::query_as::<_, (Uuid, Option<String>, i32)>(
                "select c.trace_node_id, case when c.trace_anchor is null and c.raw_json_payloads='{}'
                      and octet_length(c.payload::text)<1024 and octet_length(c.source_refs::text)<1024
                    then c.payload::text end, pg_column_size(c.payload)
                 from application_run_trace_node_contents c join application_run_trace_nodes n
                   on n.trace_node_id=c.trace_node_id and n.flow_run_id=$1 and n.scope_id=$2
                 where c.flow_run_id=$1 and c.scope_id=$2
                   and c.trace_node_id>=coalesce($3::uuid,$4) and c.trace_node_id is distinct from $3
                 order by c.trace_node_id limit 64 for update of c",
            )
            .bind(run).bind(scope).bind(cursor).bind(Uuid::nil())
            .fetch_all(&mut *tx).await?;
            let Some(last) = batch.last() else { break };
            cursor = Some(last.0);
            let mut before = 0;
            let mut rows = Entries::new();
            for (id, raw, size) in batch {
                if let Some(raw) = raw {
                    before += size as usize;
                    rows.push((id, raw));
                }
            }
            let Some(&(anchor, _)) = rows.first() else {
                continue;
            };
            let raw = serde_json::to_vec(&(1u8, run, scope, &rows))?;
            let bytes = zstd::bulk::compress(&raw, 3)?;
            // Include placeholder, UUID, digest, alignment and membership index
            // allowance; don't rewrite pages for marginal savings.
            if (bytes.len() + 4 + rows.len() * 96) * 2 >= before {
                continue;
            }
            let digest = Sha256::digest(&bytes);
            anyhow::ensure!(
                decode(&bytes, &digest, run, scope, anchor)? == rows,
                "trace page round trip failed"
            );
            let ids: Vec<_> = rows.iter().map(|r| r.0).collect();
            let n = sqlx::query("update application_run_trace_node_contents
                set payload='{}',trace_anchor=$3,trace_digest=$4,trace_page=case when trace_node_id=$3 then $5::bytea end
                where flow_run_id=$1 and scope_id=$2 and trace_node_id=any($6) and trace_anchor is null and raw_json_payloads='{}'")
                .bind(run).bind(scope).bind(anchor).bind(&digest[..]).bind(&bytes).bind(&ids)
                .execute(&mut *tx).await?.rows_affected();
            anyhow::ensure!(n as usize == ids.len(), "incomplete trace page write");
            changed += n;
        }
        tx.commit().await?;
        Ok(changed)
    }
}
