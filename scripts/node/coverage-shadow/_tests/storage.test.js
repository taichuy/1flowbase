const test = require('node:test');
const assert = require('node:assert/strict');
const { storageSelection, validateStorageInventory, INTEGRATIONS } = require('../storage.js');
const packages = [{name:'storage-durable-postgres', targets:[{name:'storage_durable_postgres', kind:['lib'],test:true},
  {name:'migration',kind:['test'],test:true},{name:'skipped_example',kind:['example'],test:false}]}];
test('storage selection covers default storage tests plus only the historical control-plane targets', () => {
  const selection = storageSelection({packages});
  assert.ok(selection.args.includes('migration'));
  assert.ok(!selection.args.includes('skipped_example'));
  assert.equal(INTEGRATIONS.length, 10);
  const suites = Object.fromEntries(selection.suites.map(id => [id, {testcases:{proof:{ignored:false}}}]));
  validateStorageInventory({'rust-suites': suites}, selection.suites);
  for (const id of selection.suites) {
    const minus = {...suites}; delete minus[id];
    assert.throws(() => validateStorageInventory({'rust-suites':minus}, selection.suites));
  }
  assert.throws(() => validateStorageInventory({'rust-suites':{...suites, extra:{}}}, selection.suites));
});

test('storage merge enforces the existing report total, not API 60% or a new subset denominator', () => {
  const { validateCoverageSummary } = require('../core.js');
  const { backendThresholds } = require('../../testing/coverage-thresholds.js');
  const threshold = backendThresholds.find((entry) => entry.key === 'storage-postgres').line;
  const marker = '/api/crates/storage/durable/postgres/';
  const summary = (percent) => ({data:[{totals:{lines:{percent,count:100,covered:percent}},
    files:[{filename:marker+'src/lib.rs',summary:{lines:{count:10,covered:10}}}]}]});
  assert.throws(() => validateCoverageSummary(summary(64), [marker], threshold, true), /below 65/);
  assert.equal(validateCoverageSummary(summary(65), [marker], threshold, true).lineCoveragePercent, 65);
});
