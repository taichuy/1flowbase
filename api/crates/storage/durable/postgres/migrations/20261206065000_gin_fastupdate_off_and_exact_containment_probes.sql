alter index client_trajectory_captures_step_ids_gin set (fastupdate = off);
alter index client_trajectory_captures_packed_contents_gin set (fastupdate = off);
alter index client_trajectory_captures_response_ids_gin set (fastupdate = off);
alter index client_archive_segment_part_identity set (fastupdate = off);
alter index runtime_native_snapshot_manifests_item_ids_gin set (fastupdate = off);

select
    gin_clean_pending_list('client_trajectory_captures_step_ids_gin'::regclass),
    gin_clean_pending_list('client_trajectory_captures_packed_contents_gin'::regclass),
    gin_clean_pending_list('client_trajectory_captures_response_ids_gin'::regclass),
    gin_clean_pending_list('client_archive_segment_part_identity'::regclass),
    gin_clean_pending_list('runtime_native_snapshot_manifests_item_ids_gin'::regclass);

create or replace function reclaim_client_content(candidate uuid) returns void language plpgsql as $$
declare application uuid; hash text; application_kind text;
begin
    if candidate is null or not exists(select 1 from runtime_observation_body_ownership where content_id=candidate) then return; end if;
    select c.application_id,c.content_hash,a.application_type into application,hash,application_kind
      from runtime_canonical_contents c left join applications a on a.id=c.application_id where c.id=candidate;
    if not found then return; end if;
    perform lock_runtime_canonical_hashes_exclusive(application,array[hash]);
    perform 1 from runtime_canonical_contents where id=candidate for update;
    delete from runtime_canonical_contents c where c.id=candidate
      and not exists(select 1 from runtime_canonical_content_edges e where e.child_content_id=c.id)
      and not exists(select 1 from flow_run_canonical_content_refs r where r.content_id=c.id)
      and not exists(select 1 from runtime_events e where e.observation_body_content_id=c.id)
      and (select count(*) from client_trajectory_captures cap where cardinality(cap.packed_content_ids)>0 and cap.packed_content_ids @> array[c.id]) = 0
      and not exists(select 1 from client_trajectory_sections s where s.content_id=c.id)
      and not exists(select 1 from runtime_context_projections p where p.actual_content_id=c.id)
      and not exists(select 1 from flow_run_recovery_history h where h.recovery_content_id=c.id)
      and not exists(select 1 from runtime_legacy_shadow_rows s where s.canonical_content_id=c.id)
      and not exists(select 1 from runtime_internal_compaction_contents a where a.content_id=c.id)
      and not exists(select 1 from runtime_internal_compaction_heads h where h.source_content_id=c.id or h.checkpoint_content_id=c.id);
    return;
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
      and (select count(*) from runtime_native_snapshot_manifests m where m.item_ids is not null and m.item_ids @> array[i.id]) = 0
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
      and (select count(*) from runtime_native_snapshot_manifests m where m.item_ids is not null and m.item_ids @> array[i.id]) = 0
      and not exists(select 1 from runtime_native_snapshot_references r where r.item_id=i.id);
    return null;
end;
$$;

create or replace function protect_manifest_item() returns trigger language plpgsql as $$
begin
    if (select count(*) from runtime_native_snapshot_manifests m where m.item_ids is not null and m.item_ids @> array[old.id]) > 0
       and not exists(select 1 from runtime_native_snapshot_items i where i.id=old.id) then
        raise exception 'native snapshot item is referenced';
    end if;
    return null;
end $$;

analyze client_trajectory_captures;
analyze client_trajectory_archive_segments;
analyze runtime_native_snapshot_manifests;
