-- Scope is owned by the role. Deleting an application removes only its item;
-- the explicit allowlist (even an empty one) never becomes unrestricted.
create table role_application_scopes (
    role_id uuid primary key references roles(id) on delete cascade,
    mode text not null check (mode in ('unrestricted', 'allowlist')),
    created_by uuid,
    created_at timestamptz default now(),
    updated_by uuid,
    updated_at timestamptz default now()
);

create table role_application_scope_items (
    role_id uuid not null references role_application_scopes(role_id) on delete cascade,
    application_id uuid not null references applications(id) on delete cascade,
    created_by uuid,
    created_at timestamptz default now(),
    updated_by uuid,
    updated_at timestamptz default now(),
    primary key (role_id, application_id)
);

create index role_application_scope_items_application_idx
    on role_application_scope_items (application_id);
