//! A keyframe is always standalone; neither lookup nor decoding follows a chain.
use super::*;

pub(super) struct Encoded {
    pub version: i16,
    pub dictionary: Option<Uuid>,
    pub bytes: Vec<u8>,
    pub length: i64,
    pub checksum: Vec<u8>,
}

pub(super) async fn encode(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    request: Uuid,
    block: Uuid,
    raw: &[u8],
) -> Result<Encoded> {
    let standalone = codec::encode(raw)?;
    let length = i64::try_from(raw.len())?;
    let checksum = codec::checksum(raw);
    let owner: Option<(Uuid, Uuid, String)> = sqlx::query_as(r#"select a.id, a.scope_id, coalesce(s.log_conversation_id::text, f.external_conversation_id)
        from client_trajectory_archive_heads h join flow_runs f on f.id=h.flow_run_id
        join applications a on a.lifecycle_state = 'active' and a.id=f.application_id and a.scope_id=f.scope_id
        left join application_run_log_summaries s on s.flow_run_id=f.id and s.application_id=f.application_id
        where h.request_id=$1 and coalesce(s.log_conversation_id::text,f.external_conversation_id,'')<>''"#)
        .bind(request).fetch_optional(&mut **tx).await?;
    let mut full_seed = false;
    if let Some((app, scope, key)) = owner {
        let anchor = sqlx::query("select id,bytes,raw_checksum,raw_byte_length from client_trajectory_archive_dictionaries
             where application_id=$1 and conversation_key=$2 and conversation_key is not null and scope_id=$3
             order by created_at desc,id desc limit 1 for key share")
            .bind(app).bind(&key).bind(scope).fetch_optional(&mut **tx).await?;
        if let Some(row) = &anchor {
            let dict = codec::decode(
                codec::VERSION,
                &row.try_get::<Vec<u8>, _>("bytes")?,
                row.try_get("raw_byte_length")?,
                &row.try_get::<Vec<u8>, _>("raw_checksum")?,
            )?;
            if let Some(compressed) = delta(raw, &dict, standalone.len(), length, &checksum)? {
                return Ok(Encoded {
                    version: codec::DICTIONARY_VERSION,
                    dictionary: Some(row.try_get("id")?),
                    bytes: compressed,
                    length,
                    checksum,
                });
            }
        }
        if anchor.is_some() || raw.len() >= 4096 {
            let sample = &raw[..raw.len().min(codec::TARGET_RAW_BYTES)];
            // The full seed and standalone are the same immutable bytes. Reuse
            // their encoding and checksum; the standalone check below precedes
            // commit. Only a proper prefix needs a second independent proof.
            let prefix;
            let prefix_sum;
            let (bytes, sum, size) = if sample.len() == raw.len() {
                (&standalone, &checksum, length)
            } else {
                prefix = codec::encode(sample)?;
                prefix_sum = codec::checksum(sample);
                let size = i64::try_from(sample.len())?;
                anyhow::ensure!(
                    codec::decode(codec::VERSION, &prefix, size, &prefix_sum)? == sample,
                    "archive dictionary sample mismatch"
                );
                (&prefix, &prefix_sum, size)
            };
            // A seed uses its block ID, so deletion can reclaim it even if no successor ever referenced it.
            let inserted = sqlx::query("insert into client_trajectory_archive_dictionaries
                 (id,scope_id,application_id,conversation_key,content_hash,bytes,raw_byte_length,raw_checksum)
                 values($1,$2,$3,$4,'sha256:'||encode($7,'hex'),$5,$6,$7)
                 on conflict(application_id,content_hash) do nothing")
                .bind(block).bind(scope).bind(app).bind(key).bind(bytes).bind(size).bind(sum).execute(&mut **tx).await?.rows_affected();
            full_seed = inserted == 1 && sample.len() == raw.len();
        }
    }
    anyhow::ensure!(
        codec::decode(codec::PACKED_VERSION, &standalone, length, &checksum)? == raw,
        "archive packed block original mismatch"
    );
    // A full standalone seed is already stored and verified. Encode its
    // source against the independent dictionary, not another block. Only a
    // successful insert proves ownership; an app-wide hash conflict may be
    // another conversation and must not become a cross-thread reference.
    if full_seed {
        if let Some(bytes) = delta(raw, raw, standalone.len(), length, &checksum)? {
            return Ok(Encoded {
                version: codec::DICTIONARY_VERSION,
                dictionary: Some(block),
                bytes,
                length,
                checksum,
            });
        }
    }
    Ok(Encoded {
        version: codec::PACKED_VERSION,
        dictionary: None,
        bytes: standalone,
        length,
        checksum,
    })
}

// Always compare against the actual standalone stored cost. Never persist a
// delta unless it decodes byte-for-byte, including the packed CAD1 directory.
pub(super) fn delta(
    raw: &[u8],
    dictionary: &[u8],
    standalone: usize,
    length: i64,
    checksum: &[u8],
) -> Result<Option<Vec<u8>>> {
    let bytes = zstd::bulk::Compressor::with_dictionary(3, dictionary)?.compress(raw)?;
    if !worthwhile(bytes.len(), standalone) {
        return Ok(None);
    }
    anyhow::ensure!(
        codec::decode_with_dictionary(&bytes, length, checksum, dictionary)? == raw,
        "archive dictionary block original mismatch"
    );
    Ok(Some(bytes))
}

fn worthwhile(candidate: usize, standalone: usize) -> bool {
    candidate as u128 + 256 < standalone as u128 * 4 / 5
}

#[cfg(test)]
mod tests {
    #[test]
    fn strict_savings_boundary() {
        for (candidate, standalone, accepted) in [
            (543, 1000, true),
            (544, 1000, false),
            (545, 1000, false),
            (0, 320, false),
        ] {
            assert_eq!(super::worthwhile(candidate, standalone), accepted);
        }
    }
}
