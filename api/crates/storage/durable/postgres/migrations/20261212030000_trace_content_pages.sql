-- Opt-in only, after all trace readers/writers have been upgraded. Keep page
-- bytes in the existing backup/retention domain, never in shared JSON roots.
alter table application_run_trace_node_contents
    add column trace_anchor uuid,
    add column trace_digest bytea,
    add column trace_page bytea,
    add constraint trace_page_shape check (
        case when trace_anchor is null then trace_page is null and trace_digest is null
        else payload = '{}'::jsonb and raw_json_payloads = '{}'::jsonb
            and trace_digest is not null and octet_length(trace_digest) = 32
            and (trace_node_id = trace_anchor) = (trace_page is not null)
        end
    ) not valid;

-- A selective merge can overwrite only part of an existing projection. Never
-- strand members or retain deleted originals inside a surviving anchor. Whole
-- run cascades and complete page replacements are safe in either row order.
create index trace_page_members on application_run_trace_node_contents (flow_run_id, trace_anchor)
    where trace_anchor is not null;

create function check_trace_page_removal() returns trigger language plpgsql as $$
begin
    if exists (select from application_run_trace_node_contents
               where flow_run_id=old.flow_run_id and trace_anchor=old.trace_anchor and trace_digest=old.trace_digest)
       and not exists (select from application_run_trace_node_contents
               where trace_node_id=old.trace_node_id and flow_run_id=old.flow_run_id
                 and scope_id=old.scope_id and trace_anchor=old.trace_anchor and trace_digest=old.trace_digest)
    then raise exception 'partial trace page replacement'; end if;
    return null;
end $$;

create constraint trigger trace_page_removal after delete or update on application_run_trace_node_contents
    deferrable initially deferred for each row when (old.trace_anchor is not null)
    execute function check_trace_page_removal();
