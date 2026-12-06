with sections as (
    select * from client_trajectory_sections where flow_run_id=$1 and request_id=$2 and step_id=$3
    union all select * from jsonb_populate_recordset(null::client_trajectory_sections,$7)
)
select p.event_sequence,p.body_kind,p.content_path,
    coalesce(p.value_hash,'sha256:'||encode(p.value_digest,'hex')) as value_hash,p.value_byte_size,
    runtime_original_json(to_jsonb(p.observed_at),p.raw_json_payloads,'observed_at') as observed_at,
    case when p.body_kind='content' then runtime_original_json(c.content,c.raw_json_payloads,'content') end as body
from sections p join flow_runs f on f.id=p.flow_run_id
left join runtime_canonical_contents c on c.id=p.content_id and c.scope_id=f.scope_id and c.application_id=f.application_id
where p.flow_run_id=$1 and p.request_id=$2 and p.step_id=$3 and p.section=$4 and p.event_sequence>$5
union all
select s.timing_sequence,'step_timing','{}'::text[],null::text,null::bigint,
    runtime_original_json(to_jsonb(s.observed_at),s.raw_json_payloads,'observed_at'),null::json
from client_directory_steps($1,$8) s
where s.request_id=$2 and s.id=$3 and $4='timing' and s.timing_sequence>$5
order by event_sequence limit $6
