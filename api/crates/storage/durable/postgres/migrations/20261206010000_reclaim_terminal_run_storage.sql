alter table client_trajectory_archive_blocks alter column bytes set storage external;
alter table client_trajectory_archive_parts alter column bytes set storage external;
alter table flow_container_checkpoints set (autovacuum_vacuum_scale_factor = 0.01,
    autovacuum_vacuum_threshold = 50, autovacuum_analyze_scale_factor = 0.02, fillfactor = 70);
alter table flow_run_resume_claims set (autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 100, fillfactor = 80);
alter table application_run_conversation_message_items set (autovacuum_vacuum_scale_factor = 0.02,
    autovacuum_vacuum_threshold = 200);

-- A received receipt outlives its payload. Pending receipts still cannot carry results.
alter table flow_run_tool_callback_inbox drop constraint flow_run_tool_callback_inbox_check,
    add constraint flow_run_tool_callback_inbox_receipt check (
        (status = 'pending' and result_payload is null and result_fingerprint is null and received_at is null)
        or (status = 'received' and result_fingerprint is not null and received_at is not null)
    );

create function reclaim_terminal_flow_run_storage() returns trigger language plpgsql as $$
begin
    -- Debug inspection and failed agent-flow forks both read the recovery head.
    if new.run_mode not in ('debug_node_preview', 'debug_flow_run') and not (
        new.status = 'failed' and exists (
            select 1 from applications where id = new.application_id and application_type = 'agent_flow'
        )
    ) then
        delete from flow_container_checkpoints where flow_run_id = new.id;
    end if;
    if not exists (select 1 from flow_run_resume_claims where flow_run_id = new.id
                   and status = 'processing' and lease_expires_at > clock_timestamp()) then
        update flow_run_tool_callback_inbox
        set result_payload = null, raw_json_payloads = '{}'::jsonb, updated_at = now()
        where flow_run_id = new.id and (result_payload is not null or raw_json_payloads <> '{}'::jsonb);
    end if;
    return new;
end;
$$;
create trigger reclaim_terminal_flow_run_storage after update of status on flow_runs
for each row when (new.status is distinct from old.status and new.status in ('succeeded','failed','cancelled','incomplete'))
execute function reclaim_terminal_flow_run_storage();

-- Status rows are per version and can record failed attempts after publication.
-- Only an actual replacement advances the public generation of retained nodes.
alter table application_run_trace_projection_statuses
    add column published_watermark text,
    add column published_at timestamptz;

drop index application_run_trace_nodes_owner_idx;
drop index application_run_trace_nodes_projection_idx;
drop index application_run_trace_nodes_scope_flow_parent_order_idx;
drop index application_run_trace_nodes_scope_flow_owner_idx;
drop index application_run_trace_nodes_trace_relation_idx;
-- Use the original migration spelling; PostgreSQL applies identical name truncation.
drop index application_run_trace_node_contents_scope_flow_created_trace_idx;
create index application_run_trace_node_contents_flow_trace_idx on application_run_trace_node_contents (flow_run_id, trace_node_id);
