create or replace function lock_runtime_canonical_hashes(app uuid, hashes text[]) returns void
language plpgsql volatile as $$
declare
    k text;
    h bigint;
    last_key text;
    advanced boolean := false;
begin
    if coalesce(cardinality(hashes), 0) = 0 then return; end if;
    if exists (select 1 from applications where id = app and application_type = 'agent_logs') then
        perform pg_advisory_xact_lock_shared(hashtextextended('canonical-runtime-application:' || app::text, 0));
        return;
    end if;

    last_key := nullif(current_setting('oneflowbase.max_canonical_lock_key', true), '');
    for k in select distinct (app::text || ':' || v) collate "C" as k
             from unnest(hashes) v where v is not null order by 1 loop
        h := hashtextextended('canonical-runtime:' || k, 0);
        if last_key is not null and k collate "C" <= last_key collate "C" then
            -- For a bigint advisory key pg_locks exposes the high and low 32 bits.
            if exists (
                select 1 from pg_locks l
                where l.pid = pg_backend_pid()
                  and l.locktype = 'advisory'
                  and l.objsubid = 1
                  and l.granted
                  and l.classid = ((h >> 32) & 4294967295)::oid
                  and l.objid = (h & 4294967295)::oid
            ) then
                continue;
            end if;
            if coalesce(current_setting('oneflowbase.strict_canonical_lock_order', true), 'off') = 'on' then
                raise exception 'canonical lock order violation: requested % after %', k, last_key;
            end if;
            perform pg_advisory_xact_lock_shared(h);
            continue;
        end if;
        perform pg_advisory_xact_lock_shared(h);
        last_key := k;
        advanced := true;
    end loop;
    if advanced then
        perform set_config('oneflowbase.max_canonical_lock_key', last_key, true);
    end if;
end $$;

create or replace function lock_runtime_canonical_hashes_exclusive(app uuid, hashes text[]) returns void
language plpgsql volatile as $$
declare
    k text;
    h bigint;
    last_key text;
    advanced boolean := false;
begin
    if coalesce(cardinality(hashes), 0) = 0 then return; end if;
    if exists (select 1 from applications where id = app and application_type = 'agent_logs') then
        perform pg_advisory_xact_lock(hashtextextended('canonical-runtime-application:' || app::text, 0));
        return;
    end if;

    last_key := nullif(current_setting('oneflowbase.max_canonical_lock_key', true), '');
    for k in select distinct (app::text || ':' || v) collate "C" as k
             from unnest(hashes) v where v is not null order by 1 loop
        h := hashtextextended('canonical-runtime:' || k, 0);
        if last_key is not null and k collate "C" <= last_key collate "C" then
            -- For a bigint advisory key pg_locks exposes the high and low 32 bits.
            if exists (
                select 1 from pg_locks l
                where l.pid = pg_backend_pid()
                  and l.locktype = 'advisory'
                  and l.objsubid = 1
                  and l.granted
                  and l.mode = 'ExclusiveLock'
                  and l.classid = ((h >> 32) & 4294967295)::oid
                  and l.objid = (h & 4294967295)::oid
            ) then
                continue;
            end if;
            if coalesce(current_setting('oneflowbase.strict_canonical_lock_order', true), 'off') = 'on' then
                raise exception 'canonical lock order violation: requested % after %', k, last_key;
            end if;
            perform pg_advisory_xact_lock(h);
            continue;
        end if;
        perform pg_advisory_xact_lock(h);
        last_key := k;
        advanced := true;
    end loop;
    if advanced then
        perform set_config('oneflowbase.max_canonical_lock_key', last_key, true);
    end if;
end $$;

create or replace function lock_deleted_run_canonical_contents() returns trigger language plpgsql as $$
declare owners record;
begin
    if old.id <> (select id from deleted_runs limit 1) then return null; end if;
    for owners in with roots(id) as (
        select content_id from flow_run_canonical_content_refs join deleted_runs d on flow_run_id=d.id
        union all select actual_content_id from runtime_context_projections join deleted_runs d on flow_run_id=d.id
        union all select recovery_content_id from flow_run_recovery_history join deleted_runs d on flow_run_id=d.id
        union all select canonical_content_id from runtime_legacy_shadow_rows join deleted_runs d on flow_run_id=d.id
        union all select observation_body_content_id from runtime_events join deleted_runs d on flow_run_id=d.id
        union all select content_id from client_trajectory_sections join deleted_runs d on flow_run_id=d.id
        union all select unnest(packed_content_ids) from client_trajectory_captures join deleted_runs d on flow_run_id=d.id
    ) select application_id,array_agg(content_hash) hashes from runtime_canonical_contents
        where id in (select runtime_merkle_closure(array(select id from roots where id is not null)))
        group by application_id order by application_id loop
        perform lock_runtime_canonical_hashes_exclusive(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;

create or replace function lock_deleted_merkle_refs() returns trigger language plpgsql as $$
declare owners record;
begin
    for owners in select c.application_id,array_agg(c.content_hash) hashes from
        runtime_merkle_closure(array(select content_id from deleted_refs)) d join runtime_canonical_contents c on c.id=d
        group by c.application_id order by c.application_id loop
        perform lock_runtime_canonical_hashes_exclusive(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;

create or replace function reclaim_client_content(candidate uuid) returns void language plpgsql as $$
declare application uuid; hash text; application_kind text;
begin
    if candidate is null or not exists(select 1 from runtime_observation_body_ownership where content_id=candidate) then return; end if;
    select c.application_id,c.content_hash,a.application_type into application,hash,application_kind
      from runtime_canonical_contents c left join applications a on a.id=c.application_id where c.id=candidate;
    if not found then return; end if;
    perform lock_runtime_canonical_hashes_exclusive(application,array[hash]);
    perform 1 from runtime_canonical_contents where id=candidate for update;
    delete from runtime_canonical_contents c where c.id=candidate
      and not exists(select 1 from runtime_canonical_content_edges e where e.child_content_id=c.id)
      and not exists(select 1 from flow_run_canonical_content_refs r where r.content_id=c.id)
      and not exists(select 1 from runtime_events e where e.observation_body_content_id=c.id)
      and not exists(select 1 from client_trajectory_captures cap where cardinality(cap.packed_content_ids)>0 and cap.packed_content_ids @> array[c.id])
      and not exists(select 1 from client_trajectory_sections s where s.content_id=c.id)
      and not exists(select 1 from runtime_context_projections p where p.actual_content_id=c.id)
      and not exists(select 1 from flow_run_recovery_history h where h.recovery_content_id=c.id)
      and not exists(select 1 from runtime_legacy_shadow_rows s where s.canonical_content_id=c.id)
      and not exists(select 1 from runtime_internal_compaction_contents a where a.content_id=c.id)
      and not exists(select 1 from runtime_internal_compaction_heads h where h.source_content_id=c.id or h.checkpoint_content_id=c.id);
    return;
end;
$$;
