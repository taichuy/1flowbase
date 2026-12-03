-- SQLx runs this migration in a transaction. Keep legacy writers out while
-- changing both keys: a flat allowlist must never temporarily become a grant.
lock table role_application_scopes, role_application_scope_items in access exclusive mode;
delete from role_application_scopes where mode = 'unrestricted';

alter table role_application_scope_items
    drop constraint role_application_scope_items_role_id_fkey,
    drop constraint role_application_scope_items_pkey,
    add column application_kind text;
alter table role_application_scopes
    drop constraint role_application_scopes_pkey,
    drop constraint role_application_scopes_mode_check,
    add column application_kind text;

-- Reuse the original header for the first kind; retain empty headers too.
update role_application_scopes set application_kind = 'agent_flow';
insert into role_application_scopes
    (role_id, application_kind, mode, created_by, created_at, updated_by, updated_at)
select role_id, kind, mode, created_by, created_at, updated_by, updated_at
from role_application_scopes
cross join (values ('workflow_extension'), ('workflow_schedule'), ('workflow_event'), ('agent_logs')) as remaining(kind);

update role_application_scope_items i
set application_kind = case when a.application_type = 'workflow'
    then 'workflow_' || a.workflow_trigger_type else a.application_type end
from applications a where a.id = i.application_id;

alter table role_application_scopes
    alter column application_kind set not null,
    add check (application_kind in ('agent_flow','workflow_extension','workflow_schedule','workflow_event','agent_logs')),
    add check (mode in ('unrestricted','own_plus_allowlist','allowlist')),
    add primary key (role_id, application_kind);
alter table role_application_scope_items
    alter column application_kind set not null,
    add primary key (role_id, application_kind, application_id),
    add foreign key (role_id, application_kind) references role_application_scopes(role_id, application_kind) on delete cascade;
-- The application FK (ON DELETE CASCADE) and application_id index remain intact.
