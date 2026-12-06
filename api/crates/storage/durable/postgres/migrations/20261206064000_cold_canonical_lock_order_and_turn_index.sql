create or replace function lock_runtime_canonical_hashes(app uuid, hashes text[]) returns void
language plpgsql volatile as $$
declare
    r record;
    warm boolean;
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
    for r in select distinct (app::text || ':' || v) collate "C" as k, v
             from unnest(hashes) v where v is not null order by 1 loop
        h := hashtextextended('canonical-runtime:' || r.k, 0);
        warm := exists (select 1 from runtime_canonical_contents c
                        where c.application_id = app and c.content_hash = r.v);
        if last_key is not null and r.k collate "C" <= last_key collate "C" then
            -- For a bigint advisory key pg_locks exposes the high and low 32 bits.
            if exists (
                select 1 from pg_locks l
                where l.pid = pg_backend_pid()
                  and l.locktype = 'advisory'
                  and l.objsubid = 1
                  and l.granted
                  and (warm or l.mode = 'ExclusiveLock')
                  and l.classid = ((h >> 32) & 4294967295)::oid
                  and l.objid = (h & 4294967295)::oid
            ) then
                continue;
            end if;
            if coalesce(current_setting('oneflowbase.strict_canonical_lock_order', true), 'off') = 'on' then
                raise exception 'canonical lock order violation: requested % after %', r.k, last_key;
            end if;
        end if;
        -- Reserve cold unique-index entries in transaction-wide key order, not slot order.
        if warm then
            perform pg_advisory_xact_lock_shared(h);
        else
            perform pg_advisory_xact_lock(h);
        end if;
        if last_key is null or r.k collate "C" > last_key collate "C" then
            last_key := r.k;
            advanced := true;
        end if;
    end loop;
    if advanced then
        perform set_config('oneflowbase.max_canonical_lock_key', last_key, true);
    end if;
end $$;

drop index flow_runs_log_conversation;
create index flow_runs_log_conversation on flow_runs (
    application_id, api_key_id, (log_context->>'log_conversation_id'),
    (log_context->>'turn_id'), id
) where log_context is not null;
