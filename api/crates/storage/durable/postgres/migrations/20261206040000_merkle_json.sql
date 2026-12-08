create table flow_run_canonical_content_refs (
    flow_run_id uuid not null references flow_runs(id) on delete cascade,
    content_id uuid not null references runtime_canonical_contents(id),
    primary key (flow_run_id, content_id)
);
create index flow_run_canonical_content_refs_content_idx on flow_run_canonical_content_refs (content_id);

-- A cascading deletion need not visit the reference PK in hash order. Lock the
-- whole transition set before the deferred per-row collector starts. Writers
-- and native batch deletions use this same lock domain and bytewise ordering.
create function lock_runtime_canonical_hashes(app uuid, hashes text[]) returns void
language plpgsql volatile as $$
declare kind text; h text;
begin
    if cardinality(hashes)=0 then return; end if;
    select application_type into kind from applications where id=app;
    if kind='agent_logs' then
        perform pg_advisory_xact_lock(hashtextextended('canonical-runtime-application:'||app::text,0));
    else
        for h in select distinct hash collate "C" from unnest(hashes) hash order by 1 loop
            perform pg_advisory_xact_lock(hashtextextended('canonical-runtime:'||app::text||':'||h,0));
        end loop;
    end if;
end $$;
create function lock_deleted_merkle_refs() returns trigger language plpgsql as $$
declare owners record;
begin
    for owners in select c.application_id,array_agg(distinct c.content_hash) as hashes
        from deleted_refs d join runtime_canonical_contents c on c.id=d.content_id
        group by c.application_id order by c.application_id loop
        perform lock_runtime_canonical_hashes(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;
create trigger lock_deleted_merkle_refs after delete on flow_run_canonical_content_refs
    referencing old table as deleted_refs for each statement execute function lock_deleted_merkle_refs();

create function runtime_merkle_json(node jsonb, owner_scope uuid, owner_app uuid) returns json
language plpgsql stable as $$
declare result json;
begin
    if node ? 'l' then return (node->'l')::json; end if;
    if node ? 'r' then
        select runtime_original_json(c.content,c.raw_json_payloads,'content') into result
          from runtime_canonical_contents c where c.id=(node->>'r')::uuid
            and c.scope_id=owner_scope and c.application_id=owner_app;
        if not found then raise exception 'missing Merkle content % for application % scope %',node->>'r',owner_app,owner_scope; end if;
        return result;
    elsif node ? 'a' then
        select coalesce(json_agg(runtime_merkle_json(item,owner_scope,owner_app) order by n),'[]'::json) into result
        from jsonb_array_elements(node->'a') with ordinality e(item,n);
        return result;
    elsif node ? 'o' then
        select coalesce(json_object_agg(item->>0,runtime_merkle_json(item->1,owner_scope,owner_app) order by n),'{}'::json) into result
        from jsonb_array_elements(node->'o') with ordinality e(item,n);
        return result;
    end if;
    raise exception 'invalid Merkle JSON node';
end $$;

create or replace function runtime_original_json(projection jsonb, originals jsonb, field_name text)
returns json language plpgsql stable as $$
declare slot jsonb; tree jsonb; owner_scope uuid; owner_app uuid;
begin
    if originals is null or not (originals ? field_name) then return projection::json; end if;
    slot := originals->field_name;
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

create or replace function reclaim_client_content(candidate uuid) returns void language plpgsql as $$
declare application uuid; hash text; application_kind text;
begin
    if candidate is null or not exists(select 1 from runtime_observation_body_ownership where content_id=candidate) then return; end if;
    select c.application_id,c.content_hash,a.application_type into application,hash,application_kind
      from runtime_canonical_contents c left join applications a on a.id=c.application_id where c.id=candidate;
    if not found then return; end if;
    perform pg_advisory_xact_lock(hashtextextended(
      case when application_kind='agent_logs' then 'canonical-runtime-application:'||application::text
      else 'canonical-runtime:'||application::text||':'||hash end,0));
    perform 1 from runtime_canonical_contents where id=candidate for update;
    delete from runtime_canonical_contents c where c.id=candidate
      and not exists(select 1 from flow_run_canonical_content_refs r where r.content_id=c.id)
      and not exists(select 1 from runtime_events e where e.observation_body_content_id=c.id)
      and not exists(select 1 from client_trajectory_captures cap where cardinality(cap.packed_content_ids)>0 and cap.packed_content_ids @> array[c.id])
      and not exists(select 1 from client_trajectory_sections s where s.content_id=c.id)
      and not exists(select 1 from runtime_context_projections p where p.actual_content_id=c.id)
      and not exists(select 1 from flow_run_recovery_history h where h.recovery_content_id=c.id)
      and not exists(select 1 from runtime_legacy_shadow_rows s where s.canonical_content_id=c.id)
      and not exists(select 1 from runtime_internal_compaction_contents a where a.content_id=c.id)
      and not exists(select 1 from runtime_internal_compaction_heads h where h.source_content_id=c.id or h.checkpoint_content_id=c.id);
    return;
end;
$$;
create or replace function reclaim_observation_body() returns trigger language plpgsql as $$
begin
    perform reclaim_client_content((to_jsonb(OLD)->>TG_ARGV[0])::uuid);
    return null;
end $$;
create constraint trigger reclaim_flow_run_canonical_content_ref after delete on flow_run_canonical_content_refs
    deferrable initially deferred for each row execute function reclaim_observation_body('content_id');

-- Select searchable input and its lossless source from the same branch. Fast
-- message paths never load retained raw input/media. Retained JSON stays opaque
-- until Rust: even PostgreSQL JSON path extraction rejects encoded U+0000.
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

    select f.log_context,f.input_payload,f.raw_json_payloads into source_run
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
