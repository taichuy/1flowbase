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
        join applications a on a.lifecycle_state = 'active' and a.id=f.application_id
        left join application_run_log_summaries s on s.flow_run_id=f.id
        where h.request_id=$1 and coalesce(s.log_conversation_id::text,f.external_conversation_id,'')<>''"#)
        .bind(request).fetch_optional(&mut **tx).await?;
    if let Some((app, scope, key)) = owner {
        let anchor = sqlx::query("select id,bytes,raw_checksum,raw_byte_length from client_trajectory_archive_dictionaries
             where application_id=$1 and conversation_key=$2 and conversation_key is not null
             order by created_at desc,id desc limit 1 for key share")
            .bind(app).bind(&key).fetch_optional(&mut **tx).await?;
        if let Some(row) = &anchor {
            let dict = codec::decode(
                codec::VERSION,
                &row.try_get::<Vec<u8>, _>("bytes")?,
                row.try_get("raw_byte_length")?,
                &row.try_get::<Vec<u8>, _>("raw_checksum")?,
            )?;
            let compressed = zstd::bulk::Compressor::with_dictionary(3, &dict)?.compress(raw)?;
            if worthwhile(compressed.len(), standalone.len()) {
                anyhow::ensure!(
                    codec::decode_with_dictionary(&compressed, length, &checksum, &dict)? == raw,
                    "archive dictionary block original mismatch"
                );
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
            let bytes = codec::encode(sample)?;
            let sum = codec::checksum(sample);
            let size = i64::try_from(sample.len())?;
            anyhow::ensure!(
                codec::decode(codec::VERSION, &bytes, size, &sum)? == sample,
                "archive dictionary sample mismatch"
            );
            // A seed uses its block ID, so deletion can reclaim it even if no successor ever referenced it.
            sqlx::query("insert into client_trajectory_archive_dictionaries
                 (id,scope_id,application_id,conversation_key,content_hash,bytes,raw_byte_length,raw_checksum)
                 values($1,$2,$3,$4,'sha256:'||encode($7,'hex'),$5,$6,$7)
                 on conflict(application_id,content_hash) do nothing")
                .bind(block).bind(scope).bind(app).bind(key).bind(bytes).bind(size).bind(sum).execute(&mut **tx).await?;
        }
    }
    anyhow::ensure!(
        codec::decode(codec::PACKED_VERSION, &standalone, length, &checksum)? == raw,
        "archive packed block original mismatch"
    );
    Ok(Encoded {
        version: codec::PACKED_VERSION,
        dictionary: None,
        bytes: standalone,
        length,
        checksum,
    })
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
