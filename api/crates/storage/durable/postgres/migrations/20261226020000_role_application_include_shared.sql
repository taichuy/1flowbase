-- Sharing is an explicit, per-kind opt-in. Never infer it from a role code.
ALTER TABLE role_application_scopes ADD COLUMN include_shared boolean NOT NULL DEFAULT false;
