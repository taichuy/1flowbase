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
