with recursive scoped as materialized (
    select f.raw_json_payloads->'input_payload' as slot,
           f.raw_json_payloads,
           f.input_payload as projection,
           string_to_array(p.mapping_snapshot #>> '{input,query_target}', '.') as path
    from flow_runs f
    join applications a on a.id = f.application_id and a.lifecycle_state = 'active'
    join application_publication_versions p on p.id = f.publication_version_id
        and p.application_id = f.application_id and p.compiled_plan_id = f.compiled_plan_id
        and p.created_at <= f.created_at
    where f.id = $5 and a.workspace_id = $1 and f.application_id = $2
        and f.api_key_id = $3 and f.created_by = $4 and f.run_mode = 'published_api_run'
        and ((f.raw_json_payloads #> '{input_payload,v}') is distinct from '1'::jsonb or (
            (f.raw_json_payloads #>> '{input_payload,scope_id}')::uuid = f.scope_id and
            (f.raw_json_payloads #>> '{input_payload,application_id}')::uuid = f.application_id))
        and f.status in ('succeeded', 'incomplete')
        and f.input_payload #> '{sys,responses_input_history}' is not null
        and f.output_payload #>> '{responses_round,response_id}' = $6
        and f.output_payload #> '{responses_round,history}' = $7::jsonb
        and (f.import_job_id is null or exists (
            select 1 from run_archive_import_jobs j where j.id = f.import_job_id and j.status = 'succeeded'))
), walk(label, rest, node, tenant, app) as (
    select label, rest, slot->'tree', (slot->>'scope_id')::uuid, (slot->>'application_id')::uuid
    from scoped cross join lateral (values
        ('query', path), ('messages', array['__native_model_prompt_context','messages'])
    ) selectors(label, rest)
    where slot->'v' = '1'::jsonb and rest is not null
    union all
    -- Each step consumes one object key. Only peel direct object pages;
    -- array indices, legacy representations and indirect pages use the
    -- canonical reader on the remaining subtree, including NUL escapes.
    select w.label, w.rest[2:], field->1, w.tenant, w.app
    from walk w
    left join runtime_canonical_contents c on c.id=(w.node->>'r')::uuid
        and c.scope_id=w.tenant and c.application_id=w.app
    cross join lateral (select case
        when jsonb_typeof(c.raw_json_payloads->'content') = 'array'
         and c.raw_json_payloads #>> '{content,0}' = 'm2'
         and c.raw_json_payloads #>> '{content,1}' = w.tenant::text
         and c.raw_json_payloads #>> '{content,2}' = w.app::text
        then (c.raw_json_payloads #>> '{content,3}')::jsonb
        else w.node end as tree) page
    cross join lateral jsonb_array_elements(page.tree->'o') field
    where cardinality(w.rest)>0 and field->>0=w.rest[1]
), selected as (
    select distinct on (label) label, rest, node, tenant, app
    from walk order by label, cardinality(rest)
), resolved as (
    -- If either selector stopped early, fall back once to the canonical reader
    -- and let serde select both fields. JSON operators on lossless originals
    -- reject escaped NULs, even those outside the selected field.
    select *, (slot->'v' = '1'::jsonb and path is not null and not exists (
        select 1 from selected where cardinality(rest) > 0
    )) as direct from scoped
)
select case when direct is not true and slot is not null
            then runtime_original_json(projection,raw_json_payloads,'input_payload')::text end as original,
       array_to_string(path, '.') as target,
       case when direct then (select runtime_merkle_json(node,tenant,app) from selected where label='query')
            when slot is null or slot='null'::jsonb then (projection #> path)::json end as query,
       case when direct then (select runtime_merkle_json(node,tenant,app) from selected where label='messages')
            when slot is null or slot='null'::jsonb then (projection #> '{__native_model_prompt_context,messages}')::json end as messages
from resolved
