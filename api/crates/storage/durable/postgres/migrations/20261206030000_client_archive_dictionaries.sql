create table client_trajectory_archive_dictionaries (
    id uuid primary key,
    scope_id uuid not null references workspaces(id) on delete cascade,
    application_id uuid not null,
    conversation_key text,
    content_hash text not null check (content_hash ~ '^sha256:[0-9a-f]{64}$'),
    bytes bytea not null,
    raw_byte_length bigint not null check (raw_byte_length > 0),
    raw_checksum bytea not null check (octet_length(raw_checksum) = 32),
    created_at timestamptz not null default now(),
    unique (application_id, content_hash),
    foreign key (application_id, scope_id) references applications(id, scope_id) on delete cascade
);
alter table client_trajectory_archive_dictionaries alter column bytes set storage external;
create index client_archive_dictionary_recent on client_trajectory_archive_dictionaries
    (application_id, conversation_key, created_at desc, id desc) where conversation_key is not null;
create index client_archive_dictionary_scope on client_trajectory_archive_dictionaries (scope_id, created_at, id);
create function reject_client_archive_dictionary_update() returns trigger language plpgsql as $$
begin raise exception 'archive dictionary is immutable'; end $$;
create trigger immutable_dictionary before update on client_trajectory_archive_dictionaries
    for each row execute function reject_client_archive_dictionary_update();

alter table client_trajectory_archive_blocks
    add column dictionary_id uuid references client_trajectory_archive_dictionaries(id) on delete restrict,
    drop constraint client_trajectory_archive_blocks_codec_version_check,
    add constraint client_trajectory_archive_blocks_codec_version_check check (
        (codec_version in (1,2) and dictionary_id is null) or (codec_version=3 and dictionary_id is not null));
create index client_trajectory_archive_blocks_dictionary_idx on client_trajectory_archive_blocks(dictionary_id) where dictionary_id is not null;

create function reclaim_client_archive_dictionary() returns trigger language plpgsql as $$
declare candidate uuid := coalesce(old.dictionary_id,old.block_id);
begin
    perform pg_advisory_xact_lock(hashtextextended('client-archive-dict:' || application_id::text || ':' || content_hash, 0))
        from client_trajectory_archive_dictionaries where id=candidate;
    if not found then return null; end if;
    -- Serialize with sealers holding FOR KEY SHARE, then test ownership in a fresh snapshot.
    perform 1 from client_trajectory_archive_dictionaries where id=candidate for update;
    delete from client_trajectory_archive_dictionaries d where d.id=candidate
        and not exists(select 1 from client_trajectory_archive_blocks b where b.dictionary_id=d.id);
    return null;
end $$;
create constraint trigger reclaim_client_archive_dictionary after delete or update of dictionary_id on client_trajectory_archive_blocks
    deferrable initially deferred for each row when (old.dictionary_id is not null) execute function reclaim_client_archive_dictionary();

-- Standalone seeds may never receive a second turn. Their ID is their block ID.
create constraint trigger reclaim_unused_client_archive_seed after delete on client_trajectory_archive_blocks
    deferrable initially deferred for each row when (old.dictionary_id is null) execute function reclaim_client_archive_dictionary();
