const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { spawnSync } = require('node:child_process');

const dataTable = 'web/app/src/shared/ui/data-table/DataTable.tsx';
const countFreeBar = 'web/app/src/shared/ui/data-table/CountFreePaginationBar.tsx';
const tableGrid = 'web/app/src/features/frontstage/components/data-blocks/table/view/TableGrid.tsx';
const guarded = 'api/crates/storage/src/management_queries.rs';
const sql = 'sqlx::query(r#"SELECT COUNT(*) OVER () FROM records LIMIT $1 OFFSET $2"#)';

function run(t, files, status) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'pagination-gate-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  for (const [file, text] of Object.entries({
    [dataTable]: 'type DataTableCursorPagination = { total?: number | null };',
    [countFreeBar]: 'interface CountFreePaginationBarProps { total?: number | null }',
    [tableGrid]: 'const grid = <Table pagination={records.data?.total == null ? false : { total: records.data.total }} />;',
    [guarded]: '', ...files,
  })) {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    fs.writeFileSync(path.join(root, file), text);
  }
  const tooling = require.resolve('../../tooling/index.js');
  const result = spawnSync(process.execPath, ['-e',
    `require(${JSON.stringify(tooling)}).main(['pagination-hygiene'], {repoRoot:process.cwd()}).then(code => process.exitCode = code)`],
  { cwd: root, encoding: 'utf8' });
  assert.equal(result.status, status, result.stderr + result.stdout);
  return JSON.parse(fs.readFileSync(path.join(root, 'tmp/test-governance/pagination-hygiene.json')));
}

for (const [rule, file, text] of [
  ['forged-page-total', guarded, 'output.total_count.unwrap_or(output.rows.len() as u64)'],
  ['forged-page-total', guarded, 'output.total_count\n.unwrap_or_else(|| output.rows.len() as u64)'],
  ['unchecked-pagination-offset', guarded, '(page - 1) * page_size'],
  ['unchecked-pagination-offset', guarded, '(page.max(1) - 1) * page_size'],
  ['window-count-over-empty-page', guarded, `${sql}; if rows.is_empty() { return Ok(0); }`],
  ['datatable-cursor-required-total', dataTable, 'type DataTableCursorPagination = { total: number };'],
  ['datatable-cursor-required-total', tableGrid, 'const total = records.data?.total ?? 0; // total === null'],
]) {
  test(`${rule} blocks ${text.split('\n')[0]}`, t => {
    const { summary, findings } = run(t, { [file]: `\n${text}` }, 1);
    assert.deepEqual(summary, { total: 1, errors: 1, warnings: 0 });
    const [f] = findings;
    assert.deepEqual([f.rule, f.file, f.severity, f.line], [rule, file, 'error', 2]);
    assert.ok(f.message && f.snippet);
  });
}

test('checked offsets, explicit recount, unrelated SQL and test-only code pass', t => {
  const { summary, findings } = run(t, {
    [guarded]: `fn page() { let rows = ${sql}.fetch_all(pool).await?;
      if rows.is_empty() { return count_records(pool).await; } }
      fn other() { query("select count(*) over() from records"); query("select id from records offset 1"); }
      fn offset() { request.checked_offset() }\n#[cfg(test)] mod tests { fn bad() { (page - 1) * page_size; } }`,
    'api/crates/storage/src/_tests/x.rs': 'output.total_count.unwrap_or(rows.len())',
    'api/crates/domain/src/pagination.rs': '(page - 1) * page_size',
    [dataTable]: 'type DataTableCursorPagination = Omit<CountFreePaginationBarProps, "page"> & { currentPage: number };\ntype Counted = { total: number };',
  }, 0);
  assert.deepEqual(summary, { total: 0, errors: 0, warnings: 0 });
  assert.deepEqual(findings, []);
});

test('legacy unchecked offset is advisory', t => {
  const { summary } = run(t, { 'api/crates/storage/src/legacy.rs': '(page - 1) * page_size' }, 0);
  assert.deepEqual(summary, { total: 1, errors: 0, warnings: 1 });
});

const realComponents = Object.fromEntries([dataTable, countFreeBar, tableGrid].map(file =>
  [file, fs.readFileSync(path.resolve(__dirname, '../../../..', file), 'utf8')]));

for (const [description, file, before, after] of [
  ['required inherited total', countFreeBar, 'total?: number | null;', 'total: number;'],
  ['cursor no longer inherits optional total', dataTable, '  CountFreePaginationBarProps,', '  OtherProps,'],
  ['numbered pagination for unknown total', tableGrid, /records\.data\?\.total == null\s*\? false\s*:\s*\{/, '{'],
  ['zero fallback despite the guard', tableGrid, 'total: records.data.total,', 'total: records.data?.total ?? 0,'],
  ['QA ungated zero fallback', tableGrid, /records\.data\?\.total == null\s*\? false\s*:\s*\{([\s\S]*?)total: records\.data\.total,/, '{$1total: records.data?.total ?? 0,'],
]) {
  test(`real component blocks ${description}`, t => {
    const changed = realComponents[file].replace(before, after);
    assert.notEqual(changed, realComponents[file], 'mutation must alter the real component');
    const { findings } = run(t, { ...realComponents, [file]: changed }, 1);
    assert.ok(findings.some(f => f.file === file && f.severity === 'error' && f.rule === 'datatable-cursor-required-total'));
  });
}

for (const guard of [
  'isCountFree ? false : { total }',
  "typeof total === 'number' ? { total } : false",
]) {
  test(`accepts guarded Table pagination: ${guard}`, t => {
    run(t, { [tableGrid]: `const grid = <Table pagination={${guard}} />;` }, 0);
  });
}
