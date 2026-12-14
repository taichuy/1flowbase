-- Reader-first rollout: keep FLOWBASE_CLIENT_ARCHIVE_INLINE_VERSION=1 until
-- every reader and maintenance worker supports inline Zstd. 4 is reserved for
-- the synthetic segment page row, never a durable part codec.
-- The old validated check implies this superset. Replace it atomically without
-- scanning historical TOAST under ACCESS EXCLUSIVE. New writes are checked
-- immediately; VALIDATE CONSTRAINT separately after this transaction commits.
alter table client_trajectory_archive_parts
    drop constraint client_archive_codec_columns,
    add constraint client_archive_codec_columns check (
        (codec_version=0 and frame_directory is null and raw_byte_length is null and raw_checksum is null
            and block_id is null and block_offset is null)
        or (codec_version=1 and frame_directory is not null and raw_byte_length is not null and raw_checksum is not null
            and block_id is null and block_offset is null)
        or (codec_version in (2,3) and frame_directory is not null and raw_byte_length is not null and raw_checksum is not null
            and block_id is not null and block_offset>=0 and octet_length(bytes)=0)
        or (codec_version=5 and frame_directory is not null and raw_byte_length is not null and raw_checksum is not null
            and block_id is null and block_offset is null and frames='[]'::jsonb and octet_length(bytes)>0)
    ) not valid;
