-- The unique (flow_run_id, sequence) key already supplies the same btree.
-- Fail closed if a customized installation no longer has the original key.
do $$
begin
    if exists (
        select 1 from pg_index a join pg_index b on b.indrelid=a.indrelid and b.indexrelid<>a.indexrelid
        where a.indexrelid=to_regclass('flow_run_events_flow_sequence_idx')
          and a.indrelid='flow_run_events'::regclass and not a.indisunique and a.indpred is null
          and b.indisunique and b.indisvalid and b.indisready and b.indpred is null
          and a.indexprs is null and b.indexprs is null and a.indkey=b.indkey
          and a.indclass=b.indclass and a.indoption=b.indoption and a.indcollation=b.indcollation
    ) then
        drop index flow_run_events_flow_sequence_idx;
    end if;
end $$;

create index client_captures_pending_seal on client_trajectory_captures(flow_run_id,request_id)
    where record_id is null and status in ('complete','incomplete') and not directory_packed;
