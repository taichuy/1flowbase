const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { spawnSync } = require('node:child_process');

const dataTable = 'web/app/src/shared/ui/data-table/DataTable.tsx';
const tableGrid = 'web/app/src/features/frontstage/components/data-blocks/table/view/TableGrid.tsx';
const guarded = 'api/crates/storage/src/management_queries.rs';
const sql = 'sqlx::query(r#"SELECT COUNT(*) OVER () FROM records LIMIT $1 OFFSET $2"#)';

function run(t, files, status) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'pagination-gate-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  for (const [file, text] of Object.entries({
    [dataTable]: 'type DataTableCursorPagination = { total?: number | null };',
    [tableGrid]: 'const pagination = records.data?.total === null ? slice : numbered;',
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
    [dataTable]: 'type DataTableCursorPagination = Omit<Props, "page"> & { currentPage: number };\ntype Counted = { total: number };',
  }, 0);
  assert.deepEqual(summary, { total: 0, errors: 0, warnings: 0 });
  assert.deepEqual(findings, []);
});

test('legacy unchecked offset is advisory', t => {
  const { summary } = run(t, { 'api/crates/storage/src/legacy.rs': '(page - 1) * page_size' }, 0);
  assert.deepEqual(summary, { total: 1, errors: 0, warnings: 1 });
});
