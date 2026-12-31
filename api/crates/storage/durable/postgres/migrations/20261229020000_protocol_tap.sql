-- Subscription survives restart, never survives installation removal or a changed grant set.
create sequence protocol_tap_policy_epoch;
create table protocol_tap_subscriptions (
 installation_id uuid primary key,
 workspace_id uuid not null,
 authority_revision bigint not null,
 policy_epoch bigint not null default nextval('protocol_tap_policy_epoch'),
 subscription jsonb not null,
 foreign key (installation_id,workspace_id) references plugin_contribution_authorization_revisions on delete cascade
);
create function invalidate_protocol_tap() returns trigger language plpgsql as $$
begin
 if tg_table_name = 'plugin_contribution_authorization_revisions' then
    delete from protocol_tap_subscriptions where installation_id=new.installation_id and workspace_id=new.workspace_id;
 else
    perform pg_notify('protocol_tap_policy', '');
 end if;
 return null;
end $$;
create trigger protocol_tap_revision after update of revision on plugin_contribution_authorization_revisions
 for each row when (old.revision <> new.revision) execute function invalidate_protocol_tap();
create trigger protocol_tap_changed after insert or update or delete on protocol_tap_subscriptions
 for each row execute function invalidate_protocol_tap();
