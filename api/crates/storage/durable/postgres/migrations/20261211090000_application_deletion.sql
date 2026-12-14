alter table applications
    add column lifecycle_state text not null default 'active'
        check (lifecycle_state in ('active', 'deleting', 'delete_paused')),
    add column deletion_requested_at timestamptz,
    add column deletion_total_units bigint not null default 0 check (deletion_total_units >= 0),
    add column deletion_completed_units bigint not null default 0
        check (deletion_completed_units between 0 and deletion_total_units),
    add constraint applications_deletion_state_consistent check (
        (lifecycle_state = 'active' and deletion_requested_at is null
         and deletion_total_units = 0 and deletion_completed_units = 0)
        or (lifecycle_state in ('deleting', 'delete_paused') and deletion_requested_at is not null)
    );
create index applications_deleting_queue_idx on applications (deletion_requested_at, id)
    where lifecycle_state = 'deleting';

create function reject_application_lifecycle_transition() returns trigger language plpgsql as $$
begin
    raise exception 'Invalid application lifecycle transition: % -> %', old.lifecycle_state, new.lifecycle_state
        using errcode = '23514';
end $$;
create trigger application_lifecycle_transition before update of lifecycle_state on applications
    for each row when ((old.lifecycle_state <> 'active' and new.lifecycle_state = 'active')
                    or (old.lifecycle_state = 'active' and new.lifecycle_state = 'delete_paused'))
    execute function reject_application_lifecycle_transition();

-- SHARE locks coexist between writers, but conflict with the freeze UPDATE.
-- Hold through commit so an in-flight insert cannot appear after the freeze.
create function require_active_application() returns trigger language plpgsql as $$
begin
    perform 1 from applications where id = new.application_id and lifecycle_state = 'active' for share;
    if not found then
        raise exception 'Application % is missing or frozen', new.application_id using errcode = '23503';
    end if;
    return new;
end $$;
create trigger require_active_application before insert on flow_runs
    for each row execute function require_active_application();
create trigger require_active_application before insert on application_conversations
    for each row execute function require_active_application();
create trigger require_active_application before insert on application_run_log_tasks
    for each row execute function require_active_application();
create trigger require_active_application before insert on runtime_canonical_contents
    for each row execute function require_active_application();

-- Deleting each application_conversations row triggers SET NULL in both
-- tables. The source-key unique index excludes rows with a NULL source key.
create index application_run_message_log_conversation_fk_idx
    on application_run_conversation_message_items (log_conversation_id)
    where log_conversation_id is not null;
create index application_run_task_log_conversation_fk_idx
    on application_run_log_tasks (log_conversation_id)
    where log_conversation_id is not null;

-- Cover the remaining referential-action probes in the cascade closure.
create index application_conversation_messages_application_fk_idx
    on application_conversation_messages (application_id);
create index application_js_dependency_selections_application_fk_idx
    on application_js_dependency_selections (application_id);
create index application_publication_versions_compiled_plan_fk_idx
    on application_publication_versions (compiled_plan_id);
create index application_publication_versions_flow_fk_idx
    on application_publication_versions (flow_id);
create index application_publication_versions_flow_version_fk_idx
    on application_publication_versions (flow_version_id);
create index client_trajectory_archive_dictionaries_application_scope_fk_idx
    on client_trajectory_archive_dictionaries (application_id, scope_id);
create index client_trajectory_archive_parts_request_block_fk_idx
    on client_trajectory_archive_parts (request_id, block_id) where block_id is not null;
create index client_trajectory_archive_segments_request_block_fk_idx
    on client_trajectory_archive_segments (request_id, block_id);
create index compaction_contents_content_owner_fk_idx
    on runtime_internal_compaction_contents (content_id, scope_id, application_id);
create index compaction_heads_checkpoint_content_owner_fk_idx
    on runtime_internal_compaction_heads (checkpoint_content_id, scope_id, application_id) where checkpoint_content_id is not null;
create index compaction_heads_source_content_owner_fk_idx
    on runtime_internal_compaction_heads (source_content_id, scope_id, application_id);
create index context_proj_actual_content_owner_fk_idx
    on runtime_context_projections (actual_content_id, scope_id, application_id) where actual_content_id is not null;
create index context_proj_application_flow_run_scope_fk_idx
    on runtime_context_projections (application_id, flow_run_id, scope_id) where application_id is not null;
create index context_proj_previous_projection_owner_flow_run_fk_idx
    on runtime_context_projections (previous_projection_id, scope_id, application_id, flow_run_id) where previous_projection_id is not null;
create index data_model_side_effect_receipts_application_fk_idx
    on data_model_side_effect_receipts (application_id);
create index data_model_side_effect_receipts_draft_fk_idx
    on data_model_side_effect_receipts (draft_id);
create index debug_variable_cache_entries_flow_draft_fk_idx
    on debug_variable_cache_entries (flow_draft_id);
create index flow_compiled_plans_flow_fk_idx
    on flow_compiled_plans (flow_id);
create index flow_run_resume_claims_application_fk_idx
    on flow_run_resume_claims (application_id);
create index flow_run_resume_claims_callback_task_flow_run_fk_idx
    on flow_run_resume_claims (callback_task_id, flow_run_id) where callback_task_id is not null;
create index flow_run_resume_claims_checkpoint_flow_run_fk_idx
    on flow_run_resume_claims (checkpoint_id, flow_run_id);
create index flow_run_tool_callback_inbox_application_fk_idx
    on flow_run_tool_callback_inbox (application_id);
create index flow_runs_assistant_conversation_application_fk_idx
    on flow_runs (assistant_conversation_id, application_id) where assistant_conversation_id is not null;
create index flow_runs_compiled_plan_fk_idx
    on flow_runs (compiled_plan_id) where compiled_plan_id is not null;
create index flow_runs_flow_draft_fk_idx
    on flow_runs (flow_draft_id);
create index flow_runs_flow_fk_idx
    on flow_runs (flow_id);
create index invocation_bindings_app_context_owner_fk_idx
    on runtime_invocation_context_bindings (application_id, context_version_id, scope_id, flow_run_id);
create index invocation_bindings_invocation_span_flow_run_fk_idx
    on runtime_invocation_context_bindings (invocation_span_id, flow_run_id);
create index recovery_hist_app_context_owner_fk_idx
    on flow_run_recovery_history (application_id, context_version_id, scope_id, flow_run_id);
create index recovery_hist_node_run_flow_run_fk_idx
    on flow_run_recovery_history (node_run_id, flow_run_id) where node_run_id is not null;
create index recovery_hist_recovery_content_owner_fk_idx
    on flow_run_recovery_history (recovery_content_id, scope_id, application_id) where recovery_content_id is not null;
create index run_archive_import_jobs_application_fk_idx
    on run_archive_import_jobs (application_id);
create index run_archive_import_jobs_upload_session_fk_idx
    on run_archive_import_jobs (upload_session_id);
create index run_archive_upload_sessions_application_fk_idx
    on run_archive_upload_sessions (application_id);
create index runtime_credit_ledger_application_fk_idx
    on runtime_credit_ledger (application_id) where application_id is not null;
create index runtime_native_snapshot_items_application_scope_fk_idx
    on runtime_native_snapshot_items (application_id, scope_id);
create index runtime_native_snapshot_manifests_application_scope_fk_idx
    on runtime_native_snapshot_manifests (application_id, scope_id);
create index shadow_rows_application_canonical_content_scope_fk_idx
    on runtime_legacy_shadow_rows (application_id, canonical_content_id, scope_id);
create index shadow_rows_context_version_owner_flow_run_fk_idx
    on runtime_legacy_shadow_rows (context_version_id, scope_id, application_id, flow_run_id) where context_version_id is not null;
create index workflow_event_triggers_application_fk_idx
    on workflow_event_triggers (application_id);

-- Only bypass collection for the owner being purged. Deferred reference rows
-- need not carry application_id; resolve ownership from the retained object.

create or replace function lock_deleted_run_canonical_contents() returns trigger language plpgsql as $$
declare owners record;
begin
    if old.id <> (select id from deleted_runs limit 1) then return null; end if;
    if current_setting('oneflowbase.purging_application_id', true) = old.application_id::text
       and not exists (select 1 from deleted_runs where application_id <> old.application_id) then
        return null;
    end if;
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
        perform lock_runtime_canonical_hashes_exclusive(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;

create or replace function reclaim_observation_body() returns trigger language plpgsql as $$
declare candidate uuid := (to_jsonb(old)->>tg_argv[0])::uuid;
begin
    if nullif(current_setting('oneflowbase.purging_application_id', true), '') is not null then
        if exists (select 1 from runtime_canonical_contents where id = candidate
                   and application_id::text = current_setting('oneflowbase.purging_application_id', true)) then return null; end if;
    end if;
    perform reclaim_client_content(candidate);
    return null;
end $$;

create or replace function reclaim_native_snapshot() returns trigger language plpgsql as $$
declare candidate uuid := OLD.observation_body_manifest_id; application uuid; items uuid[];
begin
    if candidate is null then return null; end if;
    select application_id into application from runtime_native_snapshot_manifests where id=candidate;
    if not found or application::text = current_setting('oneflowbase.purging_application_id', true) then return null; end if;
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
    if not found or application::text = current_setting('oneflowbase.purging_application_id', true) then return null; end if;
    perform pg_advisory_xact_lock(hashtextextended('native-snapshots:'||application::text,0));
    delete from runtime_native_snapshot_items i where i.id=OLD.item_id
      and (select count(*) from runtime_native_snapshot_manifests m where m.item_ids is not null and m.item_ids @> array[i.id]) = 0
      and not exists(select 1 from runtime_native_snapshot_references r where r.item_id=i.id);
    return null;
end;
$$;

create or replace function lock_deleted_merkle_refs() returns trigger language plpgsql as $$
declare owners record;
begin
    if nullif(current_setting('oneflowbase.purging_application_id', true), '') is not null then
        if not exists (select 1 from deleted_refs r join runtime_canonical_contents c on c.id = r.content_id
                       where c.application_id::text <> current_setting('oneflowbase.purging_application_id', true)) then return null; end if;
    end if;
    for owners in select c.application_id,array_agg(c.content_hash) hashes from
        runtime_merkle_closure(array(select content_id from deleted_refs)) d join runtime_canonical_contents c on c.id=d
        group by c.application_id order by c.application_id loop
        perform lock_runtime_canonical_hashes_exclusive(owners.application_id,owners.hashes);
    end loop;
    return null;
end $$;

create or replace function reclaim_packed_client_contents() returns trigger language plpgsql as $$
declare candidate uuid;
begin
    for candidate in select id from runtime_canonical_contents where id=any(old.packed_content_ids)
        and application_id::text is distinct from current_setting('oneflowbase.purging_application_id', true) order by content_hash,id loop
        perform reclaim_client_content(candidate);
    end loop;
    return null;
end $$;
