const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { collectSchemaInventory, evaluateSchemaHygiene, loadConfig } = require('../core.js');

const repoRoot = path.resolve(__dirname, '../../../..');
const inventory = collectSchemaInventory({ repoRoot });
const config = loadConfig(repoRoot);
const scope = ['managed-table-scope-column', 'managed-table-scope-time-index'];
const partialize = (columns) => (t) => { t.indexes.find(i => i.columns.join() === columns).predicate = 'FALSE'; };
const detach = (parent, columns) => (t) => {
  t.foreignKeys.find(k => k.references.table === parent && k.columns.join() === columns).onDelete = 'no action';
};
const nullable = (name) => (t) => { t.columns.find(c => c.name === name).nullable = true; };
const drop = (name) => (t) => { t.columns = t.columns.filter(c => c.name !== name); };
const themeIndex = (change) => (t) => { Object.assign(t.indexes.find(i => i.name === 'system_theme_presets_single_active_idx'), change); };
const cases = {
  privacy_masking_logs: [['managed-table-updated-at-or-append-only', ...scope], [
    ['owner-column', nullable('workspace_id')], ['required-column', drop('matched_rules_json')],
    ['lookup-index', partialize('workspace_id,created_at,id')],
    ['lookup-index', partialize('workspace_id,subject_kind,subject_id,created_at,id')],
  ]],
  privacy_masking_runtime_policies: [['managed-table-id', ...scope], [
    ['foreign-key', detach('extension_installations', 'installation_id')], ['owner-column', nullable('workspace_id')],
    ['required-column', drop('policy_version')], ['lookup-index', partialize('workspace_id,updated_at')],
  ]],
  role_application_scopes: [['managed-table-id', ...scope], [
    ['foreign-key', detach('roles', 'role_id')], ['owner-column', nullable('application_kind')], ['required-column', drop('mode')],
  ]],
  role_application_scope_items: [['managed-table-id', ...scope], [
    ['foreign-key', detach('role_application_scopes', 'role_id,application_kind')], ['foreign-key', detach('applications', 'application_id')],
    ['lookup-index', partialize('application_id')],
  ]],
  system_theme_presets: [scope, [
    ['lookup-index', themeIndex({ unique: false })], ['lookup-index', themeIndex({ predicate: null })],
    ['lookup-index', themeIndex({ predicate: 'is_active = FALSE' })], ['lookup-index', themeIndex({ columns: ['id'] })],
    ['lookup-index', themeIndex({ columns: ['(true)', 'id'] })],
  ]],
};
for (const [name, [skip, defects]] of Object.entries(cases)) {
  test(`${name} accepts migrated schema and rejects owner defects`, () => {
    const original = inventory.tables.find(t => t.name === name);
    const errors = (table) => evaluateSchemaHygiene({ config, inventory: { tables: [table], parseErrors: [] } })
      .findings.filter(f => f.severity === 'error').map(f => f.rule);
    assert.deepEqual(errors(original), []);
    assert.deepEqual(config.exemptions[name].skip, skip);
    for (const [rule, mutate] of [['primary-key', t => { t.primaryKey = null; }], ...defects]) {
      const table = structuredClone(original);
      mutate(table);
      assert.ok(errors(table).includes(`owned-table-${rule}`), `${name}: ${rule}`);
    }
  });
}

test('theme singleton accepts parenthesized constants but not a same-named column', (t) => {
  const fs = require('node:fs');
  const { createRepoWithMigration } = require('./support');
  for (const [key, rejected] of [['( TRUE )', false], ['((TRUE))', false], ['"(true)"', true]]) {
    const root = createRepoWithMigration(`CREATE TABLE system_theme_presets (id UUID PRIMARY KEY, is_active BOOLEAN, "(true)" UUID);
      CREATE UNIQUE INDEX active_idx ON system_theme_presets (${key}) WHERE is_active = TRUE;`);
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const inventory = collectSchemaInventory({ repoRoot: root });
    assert.deepEqual(inventory.parseErrors, []);
    assert.equal(evaluateSchemaHygiene({ inventory, config }).findings.some(f =>
      f.table === 'system_theme_presets' && f.rule === 'owned-table-lookup-index'), rejected, key);
  }
});
