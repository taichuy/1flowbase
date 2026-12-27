const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { collectSchemaInventory, evaluateSchemaHygiene, loadConfig } = require('../core.js');

const repoRoot = path.resolve(__dirname, '../../../..');
const config = loadConfig(repoRoot);
const source = collectSchemaInventory({ repoRoot }).tables.find(({ name }) => name === 'workspace_mobile_navigation');
function inspect(table) {
  return evaluateSchemaHygiene({ inventory: { tables: [table], parseErrors: [] }, config }).tables[0];
}

test('mobile navigation is one settings object per workspace, not a managed listing', () => {
  const result = inspect(source);
  assert.equal(result.exemption, null);
  assert.deepEqual(result.findings, []);
  assert.equal(result.platformReadiness.routingKeyStatus, 'workspace_id');
  assert.deepEqual(result.platformReadiness.recommendedActions, ['no_action']);
  const unrelated = inspect({ ...source, name: 'workspace_other_settings' });
  assert.deepEqual(unrelated.findings.map(({ rule }) => rule).sort(), [
    'managed-table-created-at', 'managed-table-id', 'managed-table-scope-column',
    'managed-table-scope-time-index', 'managed-table-updated-at-or-append-only',
  ]);
});

test('workspace settings reject weakened ownership, cardinality and payload', () => {
  for (const [rule, mutate] of [
    ['owned-table-primary-key', t => { t.primaryKey = null; }],
    ['owned-table-primary-key', t => t.primaryKey.columns.push('settings')],
    ['owned-table-owner-column', t => { t.columns.find(c => c.name === 'workspace_id').nullable = true; }],
    ['owned-table-foreign-key', t => { t.foreignKeys = []; }],
    ['owned-table-foreign-key', t => { t.foreignKeys[0].references.table = 'users'; }],
    ['owned-table-foreign-key', t => { t.foreignKeys[0].onDelete = 'restrict'; }],
    ['workspace-settings-object', t => { t.columns = t.columns.filter(c => c.name !== 'settings'); }],
    ['workspace-settings-object', t => { t.columns.find(c => c.name === 'settings').nullable = true; }],
    ['workspace-settings-object', t => { t.columns.find(c => c.name === 'settings').type = 'text'; }],
    ['workspace-settings-object', t => {
      const settings = t.columns.find(c => c.name === 'settings');
      settings.rawDefinition = settings.rawDefinition.replace("'object'", "'array'");
    }],
    ['workspace-settings-object', t => { t.columns.find(c => c.name === 'settings').rawDefinition = 'settings jsonb NOT NULL'; }],
  ]) {
    const table = structuredClone(source);
    mutate(table);
    const result = inspect(table);
    assert.ok(result.findings.some(f => f.rule === rule && f.severity === 'error'), String(mutate));
    assert.deepEqual(result.platformReadiness.recommendedActions, ['review_profile_contract']);
  }
});
