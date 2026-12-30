-- Merkle envelope v1 is independent of the native projection algorithm version ($3).
with sources as (
    select f.*, p.source_revision, p.result_count, p.output_sequence,
           p.flow_run_id is not null as valid, not exists (
               select 1 from application_run_conversation_message_items mi where mi.flow_run_id=f.id
                 and (mi.raw_json_payloads->'native_message'->'v') is distinct from '1'::jsonb
                 and octet_length(mi.native_message::text)>=128) as owned
    from flow_runs f left join application_run_native_projection_progress p
      on p.flow_run_id=f.id and p.projection_version=$3 and not p.invalidated
    where f.id=any($1)
), cursors as (
    select s.*, valid and (id<>$2 or not $4)
           and jsonb_array_length(coalesce(log_context->'tool_results','[]'))>=result_count
           and exists (select 1 from application_run_conversation_message_items where flow_run_id=s.id) as event_tail
    from sources s where id=$2 or not valid or not owned or source_revision<>message_projection_revision
), plans as (
    -- An unchanged sidecar still needs lossless context planning, but it
    -- doesn't invalidate the independent completed-output watermark.
    select *, event_tail and not (raw_json_payloads ? 'log_context') as tail from cursors
)
select id, valid, owned, case when event_tail then output_sequence end as event_cursor,
       case when tail and not (id=$2 and $5) then 'null'::json
            when raw_json_payloads ? 'input_payload' then runtime_original_json(input_payload,raw_json_payloads,'input_payload')
            else input_payload::json end as input,
       case when tail then ((log_context - 'tool_results') || jsonb_build_object(
                'tool_results',jsonb_path_query_array(log_context,'$.tool_results[$start to last]',jsonb_build_object('start',result_count))))::json
            when raw_json_payloads ? 'log_context' then runtime_original_json(log_context,raw_json_payloads,'log_context')
            else log_context::json end as context,
       case when tail and not (id=$2 and $6) and not (output_payload ?| array['answer','text','output','content','message','error']) then 'null'::json
            when raw_json_payloads ? 'output_payload' then runtime_original_json(output_payload,raw_json_payloads,'output_payload')
            else output_payload::json end as output
from plans
