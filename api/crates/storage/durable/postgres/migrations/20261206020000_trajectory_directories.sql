alter table runtime_native_snapshot_manifests add column item_ids uuid[];
create index runtime_native_snapshot_manifests_item_ids_gin on runtime_native_snapshot_manifests using gin (item_ids) where item_ids is not null;
alter table client_trajectory_steps add column timing_sequence bigint;
alter table client_trajectory_captures add column directory_packed boolean not null default false;
alter table client_trajectory_captures add column packed_directory bytea;
alter table client_trajectory_captures alter column packed_directory set storage external;
alter table client_trajectory_captures add column packed_content_ids uuid[] not null default '{}'::uuid[];
-- Keep the logical step primary key discoverable after its physical row is retired.
alter table client_trajectory_captures add column packed_step_ids uuid[] not null default '{}'::uuid[];
create index client_trajectory_captures_step_ids_gin on client_trajectory_captures using gin (packed_step_ids) where directory_packed;
alter table client_trajectory_captures add column emitted_response_ids text[] not null default '{}'::text[];
alter table client_trajectory_captures add column last_emitted_assistant_text text;
alter table client_trajectory_captures add column last_emitted_assistant_sequence bigint;
-- Only historical runtime events with a SQL-readable semantic reference need this locator.
-- No canonical bytes (or rows for ordinary captures) are duplicated.
alter table client_trajectory_captures add column legacy_section_locators jsonb;
alter table client_trajectory_captures add constraint client_directory_storage_shape check (
    directory_packed = (packed_directory is not null) and
    (not directory_packed or (flow_run_id is not null and record_id is null))
);
create index client_trajectory_captures_packed_contents_gin on client_trajectory_captures using gin (packed_content_ids) where cardinality(packed_content_ids)>0;
create index client_trajectory_captures_response_ids_gin on client_trajectory_captures using gin (emitted_response_ids) where directory_packed;

create or replace function runtime_native_snapshot_body(manifest uuid,owner_run uuid) returns json
language plpgsql stable as $$
declare m runtime_native_snapshot_manifests; total bigint; valid bigint; restored text;
begin
    select s.* into m from runtime_native_snapshot_manifests s join flow_runs f
      on f.scope_id=s.scope_id and f.application_id=s.application_id
      where s.id=manifest and f.id=owner_run;
    if not found then raise exception 'native snapshot owner unavailable'; end if;
    select count(*),count(piece),string_agg(piece,'' order by position) into total,valid,restored
    from (
      select p.position,case
        when jsonb_array_length(p.part)=2 and p.part->>0='literal' and jsonb_typeof(p.part->1)='string' then p.part->>1
        when jsonb_array_length(p.part)=2 and p.part->>0='item' then i.body
      end piece
      from jsonb_array_elements(m.layout) with ordinality p(part,position)
      left join runtime_native_snapshot_references r on r.manifest_id=m.id
        and r.item_id=case when p.part->>0='item' then (p.part->>1)::uuid end
      left join runtime_native_snapshot_items i on i.id=case when p.part->>0='item' then (p.part->>1)::uuid end
        and (m.item_ids @> array[i.id] or (m.item_ids is null and r.item_id=i.id))
        and i.scope_id=m.scope_id and i.application_id=m.application_id
    ) pieces;
    if total=0 or total<>valid or octet_length(restored)<>m.byte_size
       or 'sha256:'||encode(sha256(convert_to(restored,'UTF8')),'hex')<>m.content_hash then
      raise exception 'native snapshot integrity mismatch';
    end if;
    return to_json(restored);
end;
$$;

create or replace function reclaim_native_snapshot() returns trigger language plpgsql as $$
declare candidate uuid := OLD.observation_body_manifest_id; application uuid; items uuid[];
begin
    if candidate is null then return null; end if;
    select application_id into application from runtime_native_snapshot_manifests where id=candidate;
    if not found then return null; end if;
    perform pg_advisory_xact_lock(hashtextextended('native-snapshots:'||application::text,0));
    delete from runtime_native_snapshot_manifests m where m.id=candidate
      and not exists(select 1 from runtime_events e where e.observation_body_manifest_id=m.id) returning m.item_ids into items;
    delete from runtime_native_snapshot_items i where i.id=any(items)
      and not exists(select 1 from runtime_native_snapshot_manifests m where m.item_ids @> array[i.id])
      and not exists(select 1 from runtime_native_snapshot_references r where r.item_id=i.id);
    return null;
end;
$$;
create or replace function reclaim_native_snapshot_item() returns trigger language plpgsql as $$
declare application uuid;
begin
    select application_id into application from runtime_native_snapshot_items where id=OLD.item_id;
    if not found then return null; end if;
    perform pg_advisory_xact_lock(hashtextextended('native-snapshots:'||application::text,0));
    delete from runtime_native_snapshot_items i where i.id=OLD.item_id
      and not exists(select 1 from runtime_native_snapshot_manifests m where m.item_ids @> array[i.id])
      and not exists(select 1 from runtime_native_snapshot_references r where r.item_id=i.id);
    return null;
end;
$$;

create function reclaim_client_content(candidate uuid) returns void language plpgsql as $$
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
create function reclaim_packed_client_contents() returns trigger language plpgsql as $$
declare candidate uuid;
begin
    for candidate in select id from runtime_canonical_contents where id=any(old.packed_content_ids) order by content_hash,id loop
        perform reclaim_client_content(candidate);
    end loop;
    return null;
end $$;
create constraint trigger reclaim_deleted_packed_client_contents after delete or update of packed_content_ids on client_trajectory_captures
    deferrable initially deferred for each row when (cardinality(old.packed_content_ids)>0) execute function reclaim_packed_client_contents();

create function unpacked_client_texts(owner_run uuid,request uuid) returns table(content text,event_sequence bigint) language sql stable as $$
    select body.content,p.event_sequence
    from client_trajectory_steps s
    join client_trajectory_sections p on p.flow_run_id=s.flow_run_id and p.step_id=s.id
        and p.section='result' and p.body_kind='content'
    join runtime_canonical_contents c on c.id=p.content_id
        and c.application_id=(select application_id from flow_runs where id=p.flow_run_id)
        and c.scope_id=(select scope_id from flow_runs where id=p.flow_run_id)
    cross join lateral (select case when cardinality(p.content_path)=0 then c.content else c.content#>p.content_path end as value) raw
    cross join lateral (select case jsonb_typeof(raw.value)
        when 'string' then raw.value#>>'{}'
        when 'array' then (select string_agg(case part->>'type'
            when 'output_text' then part->>'text' when 'text' then part->>'text'
            when 'refusal' then part->>'refusal' end,'' order by position)
            from jsonb_array_elements(raw.value) with ordinality item(part,position))
        end as content) body
    where s.metadata->>'category'='assistant' and s.metadata->>'origin'='emitted' and s.flow_run_id=owner_run and (request is null or s.request_id=request) and nullif(btrim(body.content),'') is not null
$$;
create or replace function application_run_log_task_last_client_text(members uuid[]) returns text language sql stable as $$
    select t.content from unnest(members) with ordinality member(run_id,position)
    cross join lateral (
        select * from unpacked_client_texts(member.run_id,null)
        union all select c.last_emitted_assistant_text,c.last_emitted_assistant_sequence from client_trajectory_captures c
        where c.flow_run_id=member.run_id and c.directory_packed and c.last_emitted_assistant_sequence is not null
    ) t order by member.position desc,t.event_sequence desc limit 1
$$;

create function client_directory_steps(owner_run uuid,packed jsonb) returns setof client_trajectory_steps language sql stable as $$
    select * from client_trajectory_steps where flow_run_id=owner_run
    union all select * from jsonb_populate_recordset(null::client_trajectory_steps,packed) where flow_run_id=owner_run
$$;
create function client_directory_body(s client_trajectory_steps) returns json language plpgsql immutable as $$
begin
    if not s.semantic_metadata_restored then raise exception 'legacy client trajectory step format is unsupported' using errcode='22023'; end if;
    return client_trajectory_step_dense_metadata(s.metadata,s.raw_json_payloads,s.id,s.request_id,s.flow_run_id,s.node_run_id,s.metadata_compact,s.observed_at,s.metadata_layout);
end $$;

create or replace function client_trajectory_section_original_value(section_id uuid,owner_run uuid)
returns json language plpgsql stable as $$
declare directory client_trajectory_sections; body json;
begin
    select * into directory from client_trajectory_sections where id=section_id and flow_run_id=owner_run;
    if not found then
        select p.* into directory from client_trajectory_captures c
        cross join lateral jsonb_populate_record(null::client_trajectory_sections,c.legacy_section_locators->section_id::text) p
        where c.flow_run_id=owner_run and c.directory_packed and c.legacy_section_locators ? section_id::text;
        if not found then raise exception 'client section owner unavailable'; end if;
    end if;
    if directory.body_kind='legacy' then
        raise exception 'legacy client trajectory section format is unsupported' using errcode='22023';
    elsif directory.body_kind='timing' then
        return json_build_object('observed_at',runtime_original_json(to_jsonb(directory.observed_at),directory.raw_json_payloads,'observed_at'));
    end if;
    select runtime_original_json(c.content,c.raw_json_payloads,'content') into body
    from runtime_canonical_contents c join flow_runs f on f.application_id=c.application_id and f.scope_id=c.scope_id
    where c.id=directory.content_id and f.id=owner_run;
    if not found then raise exception 'client section content owner unavailable'; end if;
    if cardinality(directory.content_path)=0 then return body; end if;
    body := body #> directory.content_path;
    if body is null then raise exception 'client section locator unavailable'; end if;
    return body;
end $$;

-- Keep the former FK's protection against out-of-band deletes and partial restores.
create function validate_native_manifest_items() returns trigger language plpgsql as $$
declare locked_count bigint;
begin
    if not exists(select 1 from runtime_native_snapshot_manifests where id=new.id) then return null; end if;
    select count(*) into locked_count from (
        select id from runtime_native_snapshot_items i where i.id=any(new.item_ids)
        and i.application_id=new.application_id and i.scope_id=new.scope_id order by i.id for key share
    ) items;
    if locked_count<>cardinality(new.item_ids) then raise exception 'native snapshot item owner unavailable'; end if;
    return null;
end $$;
create constraint trigger validate_native_manifest_items after insert on runtime_native_snapshot_manifests
    deferrable initially deferred for each row when (new.item_ids is not null) execute function validate_native_manifest_items();
create function protect_manifest_item() returns trigger language plpgsql as $$
begin
    if exists(select 1 from runtime_native_snapshot_manifests m where m.item_ids @> array[old.id])
       and not exists(select 1 from runtime_native_snapshot_items i where i.id=old.id) then
        raise exception 'native snapshot item is referenced';
    end if;
    return null;
end $$;
create constraint trigger protect_manifest_item after delete on runtime_native_snapshot_items
    deferrable initially deferred for each row execute function protect_manifest_item();
