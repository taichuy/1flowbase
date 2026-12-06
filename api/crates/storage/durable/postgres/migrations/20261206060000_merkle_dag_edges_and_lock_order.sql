create table runtime_canonical_content_edges (
    parent_content_id uuid not null references runtime_canonical_contents(id) on delete cascade,
    child_content_id uuid not null references runtime_canonical_contents(id),
    primary key (parent_content_id, child_content_id)
);
create index runtime_canonical_content_edges_child_idx on runtime_canonical_content_edges (child_content_id);

create or replace function runtime_merkle_json(node jsonb, owner_scope uuid, owner_app uuid) returns json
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
    elsif node ? 'c' then
        select coalesce(json_agg(elem order by n,m),'[]'::json) into result
        from jsonb_array_elements(node->'c') with ordinality c(part,n),
             lateral json_array_elements(runtime_merkle_json(part,owner_scope,owner_app)) with ordinality e(elem,m);
        return result;
    elsif node ? 'o' then
        select coalesce(json_object_agg(item->>0,runtime_merkle_json(item->1,owner_scope,owner_app) order by n),'{}'::json) into result
        from jsonb_array_elements(node->'o') with ordinality e(item,n);
        return result;
    end if;
    raise exception 'invalid Merkle JSON node';
end $$;

create function runtime_run_merkle_roots(owner_run uuid) returns setof uuid
language sql stable as $$
    with slots(raw) as (
        select raw_json_payloads from flow_runs where id=owner_run
        union all select d.raw_json_payloads from node_run_details d join node_runs n on n.id=d.node_run_id where n.flow_run_id=owner_run
        union all select raw_json_payloads from runtime_events where flow_run_id=owner_run
        union all select raw_json_payloads from flow_run_callback_tasks where flow_run_id=owner_run
        union all select raw_json_payloads from flow_run_resume_claims where flow_run_id=owner_run
        union all select raw_json_payloads from flow_run_callback_resume_attempts where flow_run_id=owner_run
        union all select raw_json_payloads from application_run_trace_node_contents where flow_run_id=owner_run
        union all select raw_json_payloads from application_run_conversation_message_items where flow_run_id=owner_run
    ) select distinct (ref #>> '{}')::uuid from slots, lateral jsonb_each(raw) s,
        lateral jsonb_path_query(s.value->'tree','$.**.r') ref where s.value->'v'='1'::jsonb
$$;

create function runtime_merkle_closure(roots uuid[]) returns setof uuid language sql stable as $$
    with recursive refs(id) as (
        select unnest(roots) union
        select e.child_content_id from refs r join runtime_canonical_content_edges e on e.parent_content_id=r.id
    ) select id from refs
$$;
create or replace function runtime_run_merkle_contents(owner_run uuid) returns setof uuid language sql stable as $$
    select runtime_merkle_closure(array(select runtime_run_merkle_roots(owner_run)))
$$;

-- Only adapter-tagged descriptors contain syntax. Never interpret a literal object's r key.
with descriptors as (
    select id, raw_json_payloads#>'{content,tree}' as tree from runtime_canonical_contents where raw_json_payloads#>'{content,v}'='1'::jsonb
    union all
    select p.id,p.content from runtime_canonical_contents i join runtime_canonical_contents p on p.id=(i.raw_json_payloads#>>'{content,tree,r}')::uuid
    where i.raw_json_payloads @> '{"_merkle_descriptor_page":true}'
) insert into runtime_canonical_content_edges(parent_content_id,child_content_id)
select id,(ref #>> '{}')::uuid from descriptors, lateral jsonb_path_query(tree,'$.**.r') ref on conflict do nothing;

create or replace function lock_runtime_canonical_hashes(app uuid, hashes text[]) returns void
language plpgsql volatile as $$
declare known jsonb; k text; last_key text; additions jsonb;
begin
    if coalesce(cardinality(hashes),0)=0 then return; end if;
    if exists(select 1 from applications where id=app and application_type='agent_logs') then
        perform pg_advisory_xact_lock(hashtextextended('canonical-runtime-application:'||app::text,0));
        return;
    end if;
    known := coalesce(nullif(current_setting('oneflowbase.locked_canonical_keys',true),'' )::jsonb,'{}');
    last_key := known->>'max';
    select jsonb_object_agg(key,true) into additions from (select app::text||':'||v as key from unnest(hashes) v) s where not (known ? key);
    if additions is null then return; end if;
    for k in select key from jsonb_object_keys(additions) key order by key collate "C" loop
        if k collate "C" < last_key collate "C" then raise exception 'canonical lock order violation: requested % after %',k,last_key; end if;
        perform pg_advisory_xact_lock(hashtextextended('canonical-runtime:'||k,0));
        last_key := k;
    end loop;
    perform set_config('oneflowbase.locked_canonical_keys',(known||additions||jsonb_build_object('max',last_key))::text,true);
end $$;

-- An AFTER ROW transition table contains the whole DELETE statement's OLD set.
-- Sort once before the RI cascade triggers (PostgreSQL fires triggers by name),
-- not once per run or once per child table. The first transition tuple is
-- also the first row event, independently of the executor's visit order.
create function lock_deleted_run_canonical_contents() returns trigger language plpgsql as $$
declare owners record;
begin
    if old.id <> (select id from deleted_runs limit 1) then return null; end if;
    for owners in with roots(id) as (
        select content_id from flow_run_canonical_content_refs join deleted_runs d on flow_run_id=d.id
        union all select actual_content_id from runtime_context_projections join deleted_runs d on flow_run_id=d.id
        union all select recovery_content_id from flow_run_recovery_history join deleted_runs d on flow_run_id=d.id
        union all select canonical_content_id from runtime_legacy_shadow_rows join deleted_runs d on flow_run_id=d.id
        union all select observation_body_content_id from runtime_events join deleted_runs d on flow_run_id=d.id
        union all select content_id from client_trajectory_sections join deleted_runs d on flow_run_id=d.id
        union all select unnest(packed_content_ids) from client_trajectory_captures join deleted_runs d on flow_run_id=d.id
    ) select application_id,array_agg(content_hash) hashes from runtime_canonical_contents
        where id in (select runtime_merkle_closure(array(select id from roots where id is not null)))
        group by application_id order by application_id loop
        perform lock_runtime_canonical_hashes(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;
create trigger "A_lock_deleted_run_contents" after delete on flow_runs referencing old table as deleted_runs
    for each row execute function lock_deleted_run_canonical_contents();

create or replace function lock_deleted_merkle_refs() returns trigger language plpgsql as $$
declare owners record;
begin
    for owners in select c.application_id,array_agg(c.content_hash) hashes from
        runtime_merkle_closure(array(select content_id from deleted_refs)) d join runtime_canonical_contents c on c.id=d
        group by c.application_id order by c.application_id loop
        perform lock_runtime_canonical_hashes(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;
create or replace function reclaim_client_content(candidate uuid) returns void language plpgsql as $$
declare application uuid; hash text; application_kind text;
begin
    if candidate is null or not exists(select 1 from runtime_observation_body_ownership where content_id=candidate) then return; end if;
    select c.application_id,c.content_hash,a.application_type into application,hash,application_kind
      from runtime_canonical_contents c left join applications a on a.id=c.application_id where c.id=candidate;
    if not found then return; end if;
    perform lock_runtime_canonical_hashes(application,array[hash]);
    perform 1 from runtime_canonical_contents where id=candidate for update;
    delete from runtime_canonical_contents c where c.id=candidate
      and not exists(select 1 from runtime_canonical_content_edges e where e.child_content_id=c.id)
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
-- Rewriting unrelated metadata never releases an ownership edge.
-- Avoid scheduling a collector (and a fresh lock) for unchanged references.
drop trigger reclaim_replaced_observation_body on runtime_events;
create constraint trigger reclaim_replaced_observation_body after update on runtime_events deferrable initially deferred
    for each row when (old.observation_body_content_id is distinct from new.observation_body_content_id)
    execute function reclaim_observation_body('observation_body_content_id');
drop trigger reclaim_replaced_client_section_body on client_trajectory_sections;
create constraint trigger reclaim_replaced_client_section_body after update on client_trajectory_sections deferrable initially deferred
    for each row when (old.content_id is distinct from new.content_id) execute function reclaim_observation_body('content_id');
create constraint trigger reclaim_canonical_content_edge after delete on runtime_canonical_content_edges
    deferrable initially deferred for each row execute function reclaim_observation_body('child_content_id');

with roots as materialized (
    select f.id as run_id, r as content_id from (select distinct flow_run_id as id from flow_run_canonical_content_refs) f
    cross join lateral runtime_run_merkle_roots(f.id) r
) delete from flow_run_canonical_content_refs o where not exists
    (select 1 from roots where run_id=o.flow_run_id and roots.content_id=o.content_id);
