-- Physical repacks must not enqueue an asynchronous legacy projection writer
-- or advance a business revision. The local hint only enables the expensive
-- proof: it never disables a trigger, constraint, or a real source change.
create function runtime_repack_unchanged(old_row jsonb,new_row jsonb,body_column text,slot text)
returns boolean language plpgsql stable as $$
declare before_body json; after_body json;
begin
    if slot is null or body_column is null or not (old_row ? body_column)
        or new_row->'raw_json_payloads'->slot->'v' is distinct from '1'::jsonb
        or jsonb_typeof(old_row->'raw_json_payloads'->slot)='object'
        or (old_row - body_column - 'raw_json_payloads') is distinct from (new_row - body_column - 'raw_json_payloads')
        or ((old_row->'raw_json_payloads') - slot) is distinct from ((new_row->'raw_json_payloads') - slot)
    then return false; end if;
    before_body:=runtime_original_json(old_row->body_column,old_row->'raw_json_payloads',slot);
    after_body:=runtime_original_json(new_row->body_column,new_row->'raw_json_payloads',slot);
    -- Compare exact ordered JSON tokens, ignoring only insignificant whitespace.
    -- Conservatively notify observers if token spellings differ. Never cast to
    -- jsonb: original strings and keys can contain JSON-escaped NUL.
    return regexp_replace(before_body::text,$re$("(?:[^"\\]|\\.)*")|[[:space:]]+$re$,'\1','g')
        is not distinct from regexp_replace(after_body::text,$re$("(?:[^"\\]|\\.)*")|[[:space:]]+$re$,'\1','g');
end $$;

drop trigger trace_refresh_flow on flow_runs;
create trigger trace_refresh_flow after update of application_id, flow_id, flow_draft_id, compiled_plan_id, run_mode, target_node_id, status, input_payload, output_payload, error_payload, created_by, started_at, finished_at, created_at, debug_session_id, flow_schema_version, document_hash, api_key_id, publication_version_id, external_user, external_conversation_id, external_trace_id, compatibility_mode, idempotency_key, updated_at, title, scope_id, updated_by, import_job_id, import_source_run_id, assistant_conversation_id, log_context, raw_json_payloads on flow_runs
for each row when (case when current_setting('oneflowbase.repack_slot', true) in ('input_payload', 'output_payload', 'error_payload', 'log_context')
    then not runtime_repack_unchanged(to_jsonb(old),to_jsonb(new),current_setting('oneflowbase.repack_slot', true),current_setting('oneflowbase.repack_slot', true))
    else true end) execute function enqueue_application_run_trace_refresh();

drop trigger flow_message_projection_revision on flow_runs;
create trigger flow_message_projection_revision_lifecycle before delete on flow_runs
for each row execute function revise_flow_message_projection();
create trigger flow_message_projection_revision before update of status, updated_at, finished_at, log_context, input_payload, output_payload, error_payload, raw_json_payloads, application_id, api_key_id, external_user on flow_runs
for each row when (case when current_setting('oneflowbase.repack_slot', true) in ('input_payload', 'output_payload', 'error_payload', 'log_context')
    then not runtime_repack_unchanged(to_jsonb(old),to_jsonb(new),current_setting('oneflowbase.repack_slot', true),current_setting('oneflowbase.repack_slot', true))
    else true end) execute function revise_flow_message_projection();

drop trigger node_detail_message_projection_revision on node_run_details;
create trigger node_detail_message_projection_revision_lifecycle after insert or delete on node_run_details
for each row execute function revise_node_detail_message_projection();
create trigger node_detail_message_projection_revision after update on node_run_details
for each row when (case when current_setting('oneflowbase.repack_slot', true) in ('input_payload', 'output_payload', 'error_payload', 'metrics_payload', 'debug_payload') and new.section=current_setting('oneflowbase.repack_slot', true)
    then not runtime_repack_unchanged(to_jsonb(old),to_jsonb(new),'payload',current_setting('oneflowbase.repack_slot', true))
    else true end) execute function revise_node_detail_message_projection();

drop trigger native_message_event_revision on runtime_events;
create trigger native_message_event_revision_lifecycle after insert or delete on runtime_events
for each row execute function revise_event_message_projection();
create trigger native_message_event_revision after update on runtime_events
for each row when (case when current_setting('oneflowbase.repack_slot', true) in ('payload')
    then not runtime_repack_unchanged(to_jsonb(old),to_jsonb(new),current_setting('oneflowbase.repack_slot', true),current_setting('oneflowbase.repack_slot', true))
    else true end) execute function revise_event_message_projection();

drop trigger trace_refresh_callback on flow_run_callback_tasks;
create trigger trace_refresh_callback_lifecycle after insert on flow_run_callback_tasks
for each row execute function enqueue_application_run_trace_refresh();
create trigger trace_refresh_callback after update on flow_run_callback_tasks
for each row when (case when current_setting('oneflowbase.repack_slot', true) in ('request_payload', 'response_payload', 'external_ref_payload')
    then not runtime_repack_unchanged(to_jsonb(old),to_jsonb(new),current_setting('oneflowbase.repack_slot', true),current_setting('oneflowbase.repack_slot', true))
    else true end) execute function enqueue_application_run_trace_refresh();
