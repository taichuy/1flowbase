//! Offline only. A transaction owns one run and at most two standalone blocks.
//! Other runs may supply immutable dictionaries, never mutable source rows.
use super::*;

type Tx<'a> = sqlx::Transaction<'a, Postgres>;
type Cursor = (Uuid, Uuid);

#[derive(sqlx::FromRow)]
struct Owner {
    application_id: Uuid,
    scope_id: Uuid,
    conversation_key: String,
}

#[derive(sqlx::FromRow)]
struct Block {
    request_id: Uuid,
    block_id: Uuid,
    bytes: Vec<u8>,
    raw_byte_length: i64,
    raw_checksum: Vec<u8>,
}

impl PgControlPlaneStore {
    /// Explicit historical maintenance. Each successful pair is independently
    /// durable; on interruption a retry skips already committed v3 blocks.
    pub async fn repack_idle_archive_blocks(&self, run: Uuid) -> Result<u64> {
        let mut converted = 0;
        let mut cursor = None;
        let mut pass_start = 0;
        loop {
            let Some(mut tx) = self.retained_batch(Some(run)).await? else {
                break;
            };
            let owner: Option<Owner> = sqlx::query_as(r#"
                select f.application_id,a.scope_id,
                       coalesce(s.log_conversation_id::text,f.external_conversation_id) as conversation_key
                from flow_runs f join applications a on a.id=f.application_id and a.scope_id=f.scope_id
                left join lateral (select log_conversation_id from application_run_log_summaries
                    where flow_run_id=f.id and application_id=f.application_id for share) s on true
                where f.id=$1 and a.lifecycle_state='active'
                  and coalesce(s.log_conversation_id::text,f.external_conversation_id,'')<>''
                for share of a"#).bind(run).fetch_optional(&mut *tx).await?;
            let Some(owner) = owner else {
                tx.rollback().await?;
                break;
            };
            let Some(block) = next_block(&mut tx, run, cursor, false).await? else {
                tx.rollback().await?;
                // A new seed or newly adjacent pair can help an earlier skip.
                // Every extra pass strictly decreases the remaining v2 count.
                if cursor.is_some() && converted > pass_start {
                    pass_start = converted;
                    cursor = None;
                    continue;
                }
                break;
            };
            cursor = Some((block.request_id, block.block_id));
            let raw = block.decode()?;
            let count = if block.reuse(&mut tx, &owner, &raw).await? {
                1
            } else if let Some(other) = next_block(&mut tx, run, cursor, true).await? {
                block.seed_pair(&mut tx, &owner, &raw, &other).await?
            } else {
                0
            };
            tx.commit().await?;
            converted += count;
        }
        Ok(converted)
    }
}

async fn next_block(
    tx: &mut Tx<'_>,
    run: Uuid,
    after: Option<Cursor>,
    neighbor: bool,
) -> Result<Option<Block>> {
    // Keyset progress also skips incompressible sources. Never collect a
    // conversation, and never lock a second run to fund a dictionary.
    Ok(sqlx::query_as(
        r#"
        select b.request_id,b.block_id,b.bytes,b.raw_byte_length,b.raw_checksum
        from client_trajectory_captures c
        join client_trajectory_archive_heads h using(request_id,flow_run_id)
        join client_trajectory_archive_blocks b using(request_id)
        where c.flow_run_id=$1 and c.status in ('complete','incomplete')
          and b.codec_version=2 and b.dictionary_id is null
          and ($2::uuid is null or (b.request_id,b.block_id)>($2,$3))
          and (not $4 or b.request_id<>$2)
        order by b.request_id,b.block_id limit 1 for update of h,c,b"#,
    )
    .bind(run)
    .bind(after.map(|p| p.0))
    .bind(after.map(|p| p.1))
    .bind(neighbor)
    .fetch_optional(&mut **tx)
    .await?)
}

impl Block {
    fn decode(&self) -> Result<Vec<u8>> {
        codec::decode(
            codec::PACKED_VERSION,
            &self.bytes,
            self.raw_byte_length,
            &self.raw_checksum,
        )
    }

    fn candidate(&self, raw: &[u8], dict: &[u8]) -> Result<Option<Vec<u8>>> {
        let bytes = zstd::bulk::Compressor::with_dictionary(3, dict)?.compress(raw)?;
        // Same conservative allowance as the online encoder, but compare to
        // actual retained bytes, not a newly encoded standalone estimate.
        if bytes.len() as u128 + 256 >= self.bytes.len() as u128 * 4 / 5 {
            return Ok(None);
        }
        anyhow::ensure!(
            codec::decode_with_dictionary(&bytes, self.raw_byte_length, &self.raw_checksum, dict)?
                == raw,
            "historical dictionary block original mismatch"
        );
        Ok(Some(bytes))
    }

    async fn replace(&self, tx: &mut Tx<'_>, seed: Uuid, bytes: Vec<u8>) -> Result<()> {
        let affected = sqlx::query(
            r#"update client_trajectory_archive_blocks
            set codec_version=3,dictionary_id=$3,bytes=$4
            where request_id=$1 and block_id=$2 and codec_version=2 and dictionary_id is null
              and raw_byte_length=$5 and raw_checksum=$6 and bytes=$7"#,
        )
        .bind(self.request_id)
        .bind(self.block_id)
        .bind(seed)
        .bind(bytes)
        .bind(self.raw_byte_length)
        .bind(&self.raw_checksum)
        .bind(&self.bytes)
        .execute(&mut **tx)
        .await?
        .rows_affected();
        anyhow::ensure!(affected == 1, "historical archive source changed");
        Ok(())
    }

    async fn reuse(&self, tx: &mut Tx<'_>, owner: &Owner, raw: &[u8]) -> Result<bool> {
        // Prefer an existing seed owned by this block (GC follows the old
        // block ID on standalone deletion), then exact content, then recent.
        let row = sqlx::query(
            r#"select id,bytes,raw_byte_length,raw_checksum
            from client_trajectory_archive_dictionaries d
            where application_id=$1 and scope_id=$2 and conversation_key=$3
              and id=coalesce(
                (select id from client_trajectory_archive_dictionaries where id=$4),
                (select id from client_trajectory_archive_dictionaries
                 where application_id=$1 and scope_id=$2 and conversation_key=$3
                   and content_hash='sha256:'||encode($5,'hex')),
                (select id from client_trajectory_archive_dictionaries
                 where application_id=$1 and scope_id=$2 and conversation_key=$3
                 order by created_at desc,id desc limit 1))
            for key share"#,
        )
        .bind(owner.application_id)
        .bind(owner.scope_id)
        .bind(&owner.conversation_key)
        .bind(self.block_id)
        .bind(&self.raw_checksum)
        .fetch_optional(&mut **tx)
        .await?;
        let Some(row) = row else { return Ok(false) };
        let dict = codec::decode(
            codec::VERSION,
            &row.try_get::<Vec<u8>, _>("bytes")?,
            row.try_get("raw_byte_length")?,
            &row.try_get::<Vec<u8>, _>("raw_checksum")?,
        )?;
        let Some(bytes) = self.candidate(raw, &dict)? else {
            return Ok(false);
        };
        self.replace(tx, row.try_get("id")?, bytes).await?;
        Ok(true)
    }

    async fn seed_pair(
        &self,
        tx: &mut Tx<'_>,
        owner: &Owner,
        raw: &[u8],
        other: &Block,
    ) -> Result<u64> {
        let other_raw = other.decode()?;
        if other.reuse(tx, owner, &other_raw).await? {
            return Ok(1);
        }
        let Some(second) = other.candidate(&other_raw, raw)? else {
            return Ok(0);
        };
        let Some(first) = self.candidate(raw, raw)? else {
            return Ok(0);
        };
        // Copy the verified full v2 frame as the standalone dictionary. Its
        // cost cancels the first original. Budget two references, seed row
        // and indexes (including the conversation key) before inserting.
        let metadata = 2 * 256 + 1024 + 2 * owner.conversation_key.len();
        if first.len() + second.len() + metadata >= other.bytes.len() {
            return Ok(0);
        }
        let inserted=sqlx::query(r#"insert into client_trajectory_archive_dictionaries
            (id,scope_id,application_id,conversation_key,content_hash,bytes,raw_byte_length,raw_checksum)
            select $1,$2,$3,$4,'sha256:'||encode($5,'hex'),$6,$7,$5
            where not exists(select 1 from client_trajectory_archive_dictionaries where id=$8)
            on conflict do nothing"#)
            .bind(self.block_id).bind(owner.scope_id).bind(owner.application_id).bind(&owner.conversation_key)
            .bind(&self.raw_checksum).bind(&self.bytes).bind(self.raw_byte_length).bind(other.block_id)
            .execute(&mut **tx).await?.rows_affected();
        if inserted == 0 {
            return Ok(0);
        }
        self.replace(tx, self.block_id, first).await?;
        other.replace(tx, self.block_id, second).await?;
        Ok(2)
    }
}
