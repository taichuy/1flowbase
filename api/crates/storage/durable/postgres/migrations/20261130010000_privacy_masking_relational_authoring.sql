-- Authoring belongs to a plugin family/workspace, not to an installed version.
-- Runtime policies remain installation-fenced, derived execution snapshots.
CREATE TABLE privacy_masking_authoring_policies (
    owner_id text NOT NULL,
    workspace_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    enabled boolean NOT NULL,
    allowlist text[] NOT NULL,
    PRIMARY KEY (owner_id, workspace_id)
);

CREATE TABLE privacy_masking_authoring_rules (
    owner_id text NOT NULL,
    workspace_id uuid NOT NULL,
    rule_id text NOT NULL CHECK (rule_id <> ''),
    definition jsonb NOT NULL CHECK (jsonb_typeof(definition) = 'object' AND (definition->>'rule_id') IS NOT DISTINCT FROM rule_id),
    PRIMARY KEY (owner_id, workspace_id, rule_id),
    FOREIGN KEY (owner_id, workspace_id) REFERENCES privacy_masking_authoring_policies ON DELETE CASCADE
);

CREATE TABLE privacy_masking_authoring_bindings (
    owner_id text NOT NULL,
    workspace_id uuid NOT NULL,
    binding_id text NOT NULL CHECK (binding_id <> ''),
    subject_kind text NOT NULL CHECK (subject_kind IN ('agent_flow', 'model_provider_instance')),
    subject_id uuid NOT NULL,
    subject_name text NOT NULL,
    enabled boolean NOT NULL,
    restore_output boolean NOT NULL,
    rule_mode text NOT NULL CHECK (rule_mode IN ('all_enabled', 'selected_rules')),
    PRIMARY KEY (owner_id, workspace_id, binding_id),
    UNIQUE (owner_id, workspace_id, subject_kind, subject_id),
    FOREIGN KEY (owner_id, workspace_id) REFERENCES privacy_masking_authoring_policies ON DELETE CASCADE
);

CREATE TABLE privacy_masking_authoring_rule_selections (
    owner_id text NOT NULL,
    workspace_id uuid NOT NULL,
    binding_id text NOT NULL,
    rule_id text NOT NULL,
    PRIMARY KEY (owner_id, workspace_id, binding_id, rule_id),
    FOREIGN KEY (owner_id, workspace_id, binding_id) REFERENCES privacy_masking_authoring_bindings ON DELETE CASCADE,
    FOREIGN KEY (owner_id, workspace_id, rule_id) REFERENCES privacy_masking_authoring_rules ON DELETE CASCADE
);

CREATE INDEX privacy_masking_authoring_selections_by_rule
    ON privacy_masking_authoring_rule_selections (owner_id, workspace_id, rule_id);

-- Resolve the legacy plugin-owned table through the ownership ledger. Keep it
-- untouched as migration evidence; the new plugin never writes to it.
DO $$
DECLARE legacy_table text;
BEGIN
    SELECT physical_table INTO STRICT legacy_table FROM plugin_schema_ownership
    WHERE owner_id='1flowbase/privacy-masking' AND logical_name='workspace_config' AND object_kind='owned_collection';
    EXECUTE format('CREATE TEMP TABLE privacy_masking_legacy_import ON COMMIT DROP AS
        SELECT workspace_id::uuid AS workspace_id, policy_json::jsonb AS policy FROM %I', legacy_table);
EXCEPTION WHEN no_data_found THEN
    CREATE TEMP TABLE privacy_masking_legacy_import (workspace_id uuid, policy jsonb) ON COMMIT DROP;
END $$;

INSERT INTO privacy_masking_authoring_policies
SELECT '1flowbase/privacy-masking', s.workspace_id,
    COALESCE((SELECT max(p.policy_version) FROM privacy_masking_runtime_policies p
        JOIN extension_installations i ON i.id=p.installation_id
        WHERE i.organization='1flowbase' AND i.artifact_id='privacy-masking' AND p.workspace_id=s.workspace_id),1),
    coalesce((s.policy->>'enabled')::boolean,true), ARRAY(SELECT jsonb_array_elements_text(s.policy->'allowlist'))
FROM privacy_masking_legacy_import s;

INSERT INTO privacy_masking_authoring_rules
SELECT '1flowbase/privacy-masking', s.workspace_id, j->>'rule_id', j
FROM privacy_masking_legacy_import s CROSS JOIN LATERAL jsonb_array_elements(s.policy->'rules') j;

INSERT INTO privacy_masking_authoring_bindings
SELECT '1flowbase/privacy-masking', s.workspace_id, j->>'binding_id', j->>'subject_kind', (j->>'subject_id')::uuid,
    coalesce(j->>'subject_name',''), coalesce((j->>'enabled')::boolean,true), coalesce((j->>'restore_output')::boolean,true), coalesce(j->>'rule_mode','all_enabled')
FROM privacy_masking_legacy_import s CROSS JOIN LATERAL jsonb_array_elements(s.policy->'subject_bindings') j;

-- A dangling selection in the old document was not a matching rule.
INSERT INTO privacy_masking_authoring_rule_selections
SELECT DISTINCT '1flowbase/privacy-masking', s.workspace_id, j->>'binding_id', r.rule_id
FROM privacy_masking_legacy_import s CROSS JOIN LATERAL jsonb_array_elements(s.policy->'subject_bindings') j
CROSS JOIN LATERAL jsonb_array_elements_text(j->'rule_ids') chosen(id)
JOIN privacy_masking_authoring_rules r ON r.owner_id='1flowbase/privacy-masking' AND r.workspace_id=s.workspace_id AND r.rule_id=chosen.id
WHERE j->>'rule_mode'='selected_rules';
