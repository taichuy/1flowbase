-- The family, not a particular installed version, owns the provisioning decision.
create table plugin_workflow_bindings (
    workspace_id uuid not null references workspaces(id) on delete cascade,
    publisher text not null,
    plugin_code text not null,
    contribution_code text not null,
    application_id uuid unique references applications(id) on delete set null,
    allowed_paths text[] not null check (
        cardinality(allowed_paths) > 0 and array_ndims(allowed_paths) = 1
        and array_position(allowed_paths, null) is null and not ('' = any(allowed_paths))
    ),
    primary key (workspace_id, publisher, plugin_code, contribution_code)
);

create view active_plugin_workflow_owners as
select organization as publisher, artifact_id as plugin_code,
       metadata_json #> '{managed_service,application_contributions}' as contributions
from extension_installations
where desired_state = 'active_requested' and signature_status = 'verified'
  and verification_status = 'valid' and metadata_json #>> '{managed_service,scope}' = 'system';

create view active_plugin_workflows as
select b.application_id, b.allowed_paths
from plugin_workflow_bindings b
join active_plugin_workflow_owners o using (publisher, plugin_code)
where b.application_id is not null
  and o.contributions @> jsonb_build_array(jsonb_build_object('code', b.contribution_code));

-- Check the final state, not the disabled half of an atomic version switch.
create function disable_unowned_plugin_workflows() returns trigger language plpgsql as $$
begin
    update workflow_schedule_triggers s set enabled = false, updated_at = now()
    from plugin_workflow_bindings b
    where b.publisher = old.organization and b.plugin_code = old.artifact_id
      and s.application_id = b.application_id and s.enabled
      and not exists (select from active_plugin_workflows a where a.application_id = b.application_id);
    return null;
end $$;
create constraint trigger reconcile_plugin_workflows
    after update or delete on extension_installations deferrable initially deferred
    for each row when (old.desired_state = 'active_requested' and old.metadata_json #> '{managed_service,application_contributions}' is not null)
    execute function disable_unowned_plugin_workflows();

-- FOR SHARE serializes enabling with owner changes, including concurrent uninstall.
create function require_plugin_workflow_owner() returns trigger language plpgsql as $$
begin
    if exists (select from plugin_workflow_bindings where application_id = new.application_id) then
        perform 1 from active_plugin_workflows where application_id = new.application_id for share;
        if not found then
            raise exception 'Managed workflow has no active owner' using errcode = '23514';
        end if;
    end if;
    return new;
end $$;
create trigger check_plugin_workflow_owner before insert or update of enabled on workflow_schedule_triggers
    for each row when (new.enabled) execute function require_plugin_workflow_owner();

-- AFTER INSERT lets the existing idempotency conflict handler consume identical ticks.
-- Lock one schedule, then take a fresh READ COMMITTED snapshot for distinct ticks.
create function guard_plugin_schedule_run() returns trigger language plpgsql as $$
begin
    if exists (select from plugin_workflow_bindings where application_id = new.application_id) then
        perform 1 from workflow_schedule_triggers where application_id = new.application_id and enabled for update;
        if not found or exists (
            select from flow_runs where application_id = new.application_id and id <> new.id
              and run_mode = 'workflow_schedule_run' and status in ('queued', 'running')
        ) then
            raise exception 'Managed schedule disabled or already running' using errcode = '23514';
        end if;
    end if;
    return null;
end $$;
create trigger prevent_plugin_schedule_overlap after insert on flow_runs
    for each row when (new.run_mode = 'workflow_schedule_run' and new.status in ('queued', 'running'))
    execute function guard_plugin_schedule_run();
