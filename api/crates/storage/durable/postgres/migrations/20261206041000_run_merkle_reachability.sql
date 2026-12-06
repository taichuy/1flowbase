-- Follow adapter-owned ASTs only. A descriptor page contains AST syntax as
-- its projection; a literal (even one with a user key named r) never does.
create function runtime_run_merkle_contents(owner_run uuid) returns setof uuid
language sql stable as $$
    with recursive slots(raw) as (
        select raw_json_payloads from flow_runs where id=owner_run
        union all select d.raw_json_payloads from node_run_details d join node_runs n on n.id=d.node_run_id where n.flow_run_id=owner_run
        union all select raw_json_payloads from runtime_events where flow_run_id=owner_run
        union all select raw_json_payloads from flow_run_callback_tasks where flow_run_id=owner_run
        union all select raw_json_payloads from flow_run_resume_claims where flow_run_id=owner_run
        union all select raw_json_payloads from flow_run_callback_resume_attempts where flow_run_id=owner_run
        union all select raw_json_payloads from application_run_trace_node_contents where flow_run_id=owner_run
        union all select raw_json_payloads from application_run_conversation_message_items where flow_run_id=owner_run
    ), refs(id,page) as (
        select distinct (ref #>> '{}')::uuid,false from slots, lateral jsonb_each(raw) s,
            lateral jsonb_path_query(s.value->'tree','$.**.r') ref where s.value->'v'='1'::jsonb
        union
        select (ref #>> '{}')::uuid,c.raw_json_payloads @> '{"_merkle_descriptor_page":true}'
        from refs join runtime_canonical_contents c on c.id=refs.id,
            lateral jsonb_path_query(case when refs.page then c.content else c.raw_json_payloads#>'{content,tree}' end,'$.**.r') ref
    ) select distinct id from refs
$$;

-- Preserve legacy explicit-null slots (SQL NULL, unlike the string "null").
create or replace function runtime_original_json(projection jsonb, originals jsonb, field_name text)
returns json language plpgsql stable as $$
declare slot jsonb; tree jsonb; owner_scope uuid; owner_app uuid;
begin
    if originals is null or not (originals ? field_name) then return projection::json; end if;
    slot := originals->field_name;
    if slot='null'::jsonb then return null; end if;
    if jsonb_typeof(slot)='string' then return (originals->>field_name)::json; end if;
    if slot->'v'='1'::jsonb then
        owner_scope := (slot->>'scope_id')::uuid; owner_app := (slot->>'application_id')::uuid;
        tree := slot->'tree';
        -- Wide canonical interiors keep their NUL-free AST syntax in a separate
        -- immutable data page. Only adapter metadata, never a user value, can
        -- request this extra dereference. Both lookups enforce the same tenant.
        if field_name='content' and originals->'_merkle_descriptor_page'='true'::jsonb then
            tree := runtime_merkle_json(tree,owner_scope,owner_app)::jsonb;
        end if;
        return runtime_merkle_json(tree,owner_scope,owner_app);
    end if;
    raise exception 'unsupported runtime JSON sidecar for %',field_name;
end $$;


-- Used only by legacy SQL consumers of known text paths. Escape actual JSON
-- NUL escapes, not a user's literal backslash-u0000. Never use this projection
-- to export a payload: runtime_original_json remains the lossless source.
create function runtime_search_projection(projection jsonb, originals jsonb, field text)
returns jsonb language sql stable as $$
    select case when originals->field->'v'='1' then
        regexp_replace(runtime_original_json(projection,originals,field)::text,
            $re$(?<!\\)((?:\\\\)*)\\u0000$re$,$to$\1\\\\u0000$to$,'g')::jsonb
        else projection end
$$;

create or replace function application_run_log_task_user_input_source(run_id uuid)
returns table(input_text text,input_original text,input_raw_source text,input_raw_path text[],input_raw_mode text)
language plpgsql stable as $$
declare source_run record; retained record; selected_text text;
begin
    return query
        select m.query,case when m.raw_json_payloads ? 'query' then runtime_original_json(to_jsonb(m.query),m.raw_json_payloads,'query')::text end,null::text,null::text[],null::text
        from application_run_conversation_message_items m
        where m.flow_run_id=$1 and m.is_current and m.query ~ '[^[:space:]]'
        order by m.display_sequence desc,m.id limit 1;
    if found then return; end if;
    return query
        select m.content,case when m.raw_json_payloads ? 'content' then runtime_original_json(to_jsonb(m.content),m.raw_json_payloads,'content')::text end,null::text,null::text[],null::text
        from application_run_conversation_message_items m
        where m.flow_run_id=$1 and m.is_current and m.role='user'
          and m.content ~ '[^[:space:]]'
        order by m.display_sequence,m.id limit 1;
    if found then return; end if;

    select runtime_search_projection(f.log_context,f.raw_json_payloads,'log_context') as log_context,
        runtime_search_projection(f.input_payload,f.raw_json_payloads,'input_payload') as input_payload,
        f.raw_json_payloads into source_run
        from flow_runs f where f.id=$1;
    if not found then return; end if;
    if source_run.log_context #> '{prompt,content_omitted}' is distinct from 'true'::jsonb then
        selected_text := source_run.log_context #>> '{prompt,content}';
        if jsonb_typeof(source_run.log_context #> '{prompt,content}')='string'
            and selected_text ~ '[^[:space:]]' then
            return query select selected_text,null::text,
                case when source_run.raw_json_payloads ? 'log_context' then runtime_original_json(source_run.log_context,source_run.raw_json_payloads,'log_context')::text end,array['prompt','content'],'string'::text;
            return;
        end if;
        if jsonb_typeof(source_run.log_context #> '{prompt,content}')='array' then
            select string_agg(part->>'text', E'\n' order by position) into selected_text
            from jsonb_array_elements(source_run.log_context #> '{prompt,content}')
                with ordinality blocks(part,position)
            where jsonb_typeof(part->'text')='string';
            if selected_text ~ '[^[:space:]]' then
                return query select selected_text,null::text,
                    case when source_run.raw_json_payloads ? 'log_context' then runtime_original_json(source_run.log_context,source_run.raw_json_payloads,'log_context')::text end,array['prompt','content'],'text_array'::text;
                return;
            end if;
        end if;
    end if;

    -- Only same-run current-input keys; history/system and other runs are excluded.
    select source,input_key,value #>> '{}' as value into retained from (
        select source,key_position,key as input_key,source_value->key as value
        from (values (0,source_run.input_payload),
            (1,coalesce(source_run.input_payload->'node-start',source_run.input_payload->'start')))
            inputs(source,source_value)
        cross join unnest(array['query','question','prompt','message','input','input_text'])
            with ordinality keys(key,key_position)
    ) candidates where jsonb_typeof(value)='string' and (value #>> '{}') ~ '[^[:space:]]'
    order by source,key_position limit 1;
    if found then
        return query select retained.value,null::text,case when source_run.raw_json_payloads ? 'input_payload' then runtime_original_json(source_run.input_payload,source_run.raw_json_payloads,'input_payload')::text end,
            case when retained.source=0 then array[retained.input_key]
                 when source_run.input_payload ? 'node-start' then array['node-start',retained.input_key]
                 else array['start',retained.input_key] end,'string'::text;
    end if;
end;
$$;

-- The task table retains searchable text only. Readers obtain an original
-- sidecar from the same primary-key-selected source without another stored copy.
