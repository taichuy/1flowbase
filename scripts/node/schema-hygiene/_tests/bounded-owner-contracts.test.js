const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { collectSchemaInventory, evaluateSchemaHygiene, loadConfig } = require('../core.js');

const repoRoot = path.resolve(__dirname, '..', '..', '..', '..');
const names = ['plugin_contribution_authorization_revisions',
  'plugin_contribution_authorizations', 'provider_protocol_capsules'];

test('global branding keeps its singleton identity without exempting unrelated managed tables', () => {
  const config = loadConfig(repoRoot);
  const inventory = collectSchemaInventory({ repoRoot });
  const report = evaluateSchemaHygiene({ inventory, config });
  const branding = report.tables.find((table) => table.name === 'system_branding');
  assert.ok(branding);
  assert.deepEqual(branding.findings, []);
  assert.deepEqual(branding.primaryKey.columns, ['singleton']);

  const oldConfig = structuredClone(config);
  delete oldConfig.exemptions.system_branding;
  delete oldConfig.ownedTableContracts.system_branding;
  const before = evaluateSchemaHygiene({ inventory, config: oldConfig });
  assert.deepEqual(before.findings.filter(({ table }) => table !== 'system_branding'),
    report.findings.filter(({ table }) => table !== 'system_branding'));
  const expectedRules = config.exemptions.system_branding.skip.toSorted();
  assert.deepEqual(before.findings.filter(({ table }) => table === 'system_branding')
    .map(({ rule }) => rule).toSorted(), expectedRules);

  const source = inventory.tables.find((table) => table.name === 'system_branding');
  const unrelated = { ...structuredClone(source), name: 'unrelated_business_settings' };
  const malformed = evaluateSchemaHygiene({
    inventory: { ...inventory, tables: [...inventory.tables, unrelated] }, config,
  });
  assert.deepEqual(malformed.findings.filter(({ table }) => table === unrelated.name)
    .map(({ rule }) => rule).toSorted(), expectedRules);
  const brokenKey = evaluateSchemaHygiene({
    inventory: { ...inventory, tables: inventory.tables.map((table) => table.name === source.name
      ? { ...table, primaryKey: { ...table.primaryKey, columns: ['unrelated_id'] } } : table) }, config,
  });
  assert.ok(brokenKey.findings.some(({ table, rule }) => table === source.name && rule === 'owned-table-primary-key'));
});

// Exercise the actual migration projection, not a separate idealized schema.
// Shared ownership.test.js also removes every declared PK, FK, owner column,
// required lifecycle column and lookup index from these three contracts.
test('authority and capsule declarations retain mixed-scope and run ownership', () => {
  const config = loadConfig(repoRoot);
  const inventory = collectSchemaInventory({ repoRoot });
  const report = evaluateSchemaHygiene({ inventory, config });
  for (const name of names) {
    const table = report.tables.find((candidate) => candidate.name === name);
    assert.ok(table, name);
    assert.deepEqual(table.findings, [], name);
    assert.equal(table.platformReadiness.severity, 'ok', name);
    assert.equal(config.needsOwnerReviewTables[name], undefined);
  }
  assert.deepEqual(config.ownedTableContracts.plugin_contribution_authorization_revisions.primaryKey,
    ['installation_id', 'workspace_id']);
  assert.deepEqual(config.ownedTableContracts.provider_protocol_capsules.primaryKey,
    ['flow_run_id', 'capsule_kind', 'slot_key']);
  assert.equal(config.tableProfiles.provider_protocol_capsules, 'flow_run_owned_table');
  for (const name of names.slice(0, 2)) {
    assert.equal(config.systemScopeTables.includes(name), false, 'authority includes business workspaces');
    const readiness = report.tables.find((table) => table.name === name).platformReadiness;
    assert.equal(readiness.requiredScopeId, false);
    assert.equal(readiness.routingKeyStatus, 'installation_id+workspace_id');
    assert.deepEqual(config.exemptions[name].skip.filter((skip) => !skip.startsWith('managed-table-')), []);
  }
});

test('owner contracts reject changed routing identities and foreign-key targets or cascades', () => {
  const config = loadConfig(repoRoot);
  const inventory = collectSchemaInventory({ repoRoot });
  function rejected(name, change, rule) {
    const tables = inventory.tables.map((table) => table.name === name ? change(structuredClone(table)) : table);
    const report = evaluateSchemaHygiene({ inventory: { ...inventory, tables }, config });
    assert.ok(report.findings.some((finding) => finding.table === name
      && finding.rule === rule && finding.severity === 'error'), `${name}: ${rule}`);
  }
  for (const name of names) {
    rejected(name, (table) => ({ ...table, primaryKey: { ...table.primaryKey,
      columns: [...table.primaryKey.columns, 'unrelated_id'] } }), 'owned-table-primary-key');
    for (const reference of config.ownedTableContracts[name].foreignKeys) {
      const isReference = (key) => key.references.table === reference.table;
      rejected(name, (table) => ({ ...table, foreignKeys: table.foreignKeys.map((key) => isReference(key)
        ? { ...key, references: { ...key.references, table: 'unrelated_owner' } } : key) }), 'owned-table-foreign-key');
      rejected(name, (table) => ({ ...table, foreignKeys: table.foreignKeys.map((key) => isReference(key)
        ? { ...key, onDelete: 'no action' } : key) }), 'owned-table-foreign-key');
    }
  }
});

test('mixed authority ownership fails closed if validation or cleanup trigger is lost or weakened', () => {
  const config = loadConfig(repoRoot);
  const inventory = collectSchemaInventory({ repoRoot });
  const owner = 'plugin_contribution_authorization_revisions';
  const contract = config.ownedTableContracts[owner];
  assert.equal(contract.triggers.length, 2);
  function rejected(required, change) {
    const tables = inventory.tables.map((table) => table.name === required.table
      ? { ...table, triggers: change(structuredClone(table.triggers)) } : table);
    const report = evaluateSchemaHygiene({ inventory: { ...inventory, tables }, config });
    assert.ok(report.findings.some((finding) => finding.table === owner
      && finding.rule === 'owned-table-validation-trigger' && finding.severity === 'error'), required.name);
  }
  for (const required of contract.triggers) {
    rejected(required, (triggers) => triggers.filter((trigger) => trigger.name !== required.name));
    for (const patch of [{ function: 'unrelated_validator' }, { timing: 'instead of' }, { forEach: 'statement' }, { events: [] }]) {
      rejected(required, (triggers) => triggers.map((trigger) => trigger.name === required.name ? { ...trigger, ...patch } : trigger));
    }
    if (required.events.some((event) => event.columns?.length)) {
      rejected(required, (triggers) => triggers.map((trigger) => trigger.name === required.name
        ? { ...trigger, events: trigger.events.map((event) => event.event === 'update'
          ? { ...event, columns: ['workspace_id'] } : event) } : trigger));
    }
  }
});

test('communication tables keep physical scope and mutable audit times without a second binding identity', () => {
  const config = loadConfig(repoRoot);
  const inventory = collectSchemaInventory({ repoRoot });
  const report = evaluateSchemaHygiene({ inventory, config });
  const names = ['communication_bindings', 'communication_conversations', 'communication_inputs', 'communication_messages'];
  for (const name of names) {
    const table = report.tables.find((candidate) => candidate.name === name);
    assert.ok(table, name);
    assert.deepEqual(table.findings, [], name);
    for (const column of ['scope_id', 'created_at', 'updated_at']) {
      assert.ok(table.columns.some((candidate) => candidate.name === column), `${name}.${column}`);
      const broken = structuredClone(inventory);
      broken.tables.find((candidate) => candidate.name === name).columns = table.columns.filter((candidate) => candidate.name !== column);
      const failed = evaluateSchemaHygiene({ inventory: broken, config });
      assert.ok(failed.findings.some((finding) => finding.table === name && finding.column === column && finding.severity === 'error'), `${name} missing ${column}`);
    }
  }
  const binding = inventory.tables.find((table) => table.name === 'communication_bindings');
  assert.deepEqual(binding.primaryKey.columns, ['instance_id']);
  assert.equal(binding.columns.some((column) => column.name === 'id'), false);
  assert.deepEqual(config.exemptions.communication_bindings.skip.toSorted(), ['managed-table-id', 'managed-table-scope-time-index']);
  for (const name of names.slice(1)) assert.equal(config.exemptions[name], undefined);
});

const bindings = 'plugin_workflow_bindings';
const taps = 'protocol_tap_subscriptions';
const revisions = 'plugin_contribution_authorization_revisions';

test('plugin bindings and taps use explicit cascading owners, never managed-table exemptions', () => {
  const config = loadConfig(repoRoot);
  const inventory = collectSchemaInventory({ repoRoot });
  const report = evaluateSchemaHygiene({ inventory, config });
  for (const [name, route] of [
    [bindings, 'workspace_id+publisher+plugin_code+contribution_code'],
    [taps, 'installation_id+workspace_id'],
  ]) {
    const table = report.tables.find(candidate => candidate.name === name);
    assert.deepEqual(table.findings.map(item => item.rule), [], name);
    assert.equal(table.exemption, null);
    assert.equal(table.profile, 'cascading_owner_table');
    assert.equal(table.platformReadiness.severity, 'ok');
    assert.equal(table.platformReadiness.routingKeyStatus, route);
    assert.equal(table.platformReadiness.requiredScopeId, false);

    const contract = config.ownedTableContracts[name];
    for (const incomplete of [undefined, { ...contract, routingColumns: [] }, { ...contract, foreignKeys: [] }]) {
      const policy = { ...config, ownedTableContracts: { ...config.ownedTableContracts, [name]: incomplete } };
      const result = evaluateSchemaHygiene({ inventory, config: policy });
      assert.ok(result.findings.some(item => item.table === name && item.rule === 'owned-table-contract'
        && item.severity === 'error'), name);
    }
  }
});

test('workflow tombstones and tap revision ownership reject single-point migration mutations', () => {
  const config = loadConfig(repoRoot);
  const { tables } = collectSchemaInventory({ repoRoot });
  const sources = tables.filter(table => [bindings, taps, revisions].includes(table.name));
  const inspect = (name, change) => {
    const inventory = { tables: structuredClone(sources), parseErrors: [] };
    const get = key => inventory.tables.find(table => table.name === key);
    change(get(name), get(revisions));
    return evaluateSchemaHygiene({ inventory, config }).tables.find(table => table.name === name);
  };
  const fk = (table, parent) => table.foreignKeys.find(key => key.references.table === parent);
  const nullable = column => table => { table.columns.find(c => c.name === column).nullable = true; };
  for (const [name, rule, change] of [
    [bindings, 'primary-key', t => { t.primaryKey.columns.pop(); }],
    [bindings, 'foreign-key', t => { fk(t, 'workspaces').onDelete = 'no action'; }],
    [bindings, 'foreign-key', t => { fk(t, 'applications').onDelete = 'cascade'; }],
    [bindings, 'owner-column', t => { t.columns.find(c => c.name === 'application_id').nullable = false; }],
    [bindings, 'lookup-index', t => { t.uniqueConstraints = []; }],
    [bindings, 'required-column', nullable('allowed_paths')],
    [taps, 'primary-key', t => { t.primaryKey.columns.push('workspace_id'); }],
    [taps, 'foreign-key', t => { fk(t, revisions).onDelete = 'restrict'; }],
    [taps, 'foreign-key', t => { fk(t, revisions).columns.reverse(); }],
    [taps, 'foreign-key', t => { fk(t, revisions).references.table = 'extension_installations'; }],
    [taps, 'foreign-key', t => { fk(t, revisions).references.columns = ['workspace_id', 'installation_id']; }],
    [taps, 'foreign-key', (_, parent) => { parent.primaryKey.columns.reverse(); }],
    [taps, 'foreign-key', (_, parent) => { parent.primaryKey = null; }],
    [taps, 'owner-column', nullable('workspace_id')],
    [taps, 'required-column', nullable('authority_revision')],
    [taps, 'required-column', nullable('policy_epoch')],
    [taps, 'required-column', nullable('subscription')],
    [taps, 'validation-trigger', (_, parent) => {
      parent.triggers.find(trigger => trigger.name === 'protocol_tap_revision').when = 'old.revision = new.revision';
    }],
    [taps, 'validation-trigger', t => { t.triggers = []; }],
  ]) {
    const result = inspect(name, change);
    assert.ok(result.findings.some(item => item.rule === `owned-table-${rule}` && item.severity === 'error'),
      `${name}: ${rule} / ${change}`);
    assert.equal(result.platformReadiness.severity, 'error');
  }
  // REFERENCES parent without a column list and its explicit PK are equivalent.
  const explicit = inspect(taps, t => { fk(t, revisions).references.columns = ['installation_id', 'workspace_id']; });
  assert.deepEqual(explicit.findings, []);
});
