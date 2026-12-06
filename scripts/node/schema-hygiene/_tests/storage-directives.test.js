const test = require('node:test');
const assert = require('node:assert/strict');
const { parseSchemaStatement } = require('../ddl-parser.js');

const alter = 'ALTER TABLE ONLY public.logs ';
const create = 'CREATE TABLE logs (body text)';
const params = 'autovacuum_vacuum_scale_factor = 0.01, autovacuum_vacuum_threshold = 50, fillfactor = 70';
for (const [sql, rule] of [
  ...['PLAIN', 'EXTERNAL', 'extended', 'MAIN', 'DEFAULT'].map(mode => [alter + `ALTER COLUMN body SET STORAGE ${mode}`]),
  [alter + 'ALTER body SET STORAGE EXTERNAL'],
  [alter + `SET (${params})`],
  [alter + 'RESET (fillfactor)'],
  [create + ` WITH (${params})`],
  [create + ` WITH (toast.enabled = true, method = auto, "label" = 'it''s (a,b)')`],
  [alter + 'ALTER body SET STORAGE BOGUS', 'invalid-column-storage-mode'],
  [alter + 'ALTER missing SET STORAGE MAIN', 'unknown-storage-column'],
  [alter + 'SET ()', 'invalid-storage-parameters'],
  [alter + 'SET (autovacuum_vacuum_scale_factor = )', 'invalid-storage-parameters'],
  [alter + 'RESET (fillfactor = 70)', 'invalid-storage-parameters'],
  [create + ' WITH (fillfactor = 70,)', 'invalid-storage-parameters'],
  [create + ' WITH (a.b.c = 1)', 'invalid-storage-parameters'],
  ['ALTER TABLE missing SET (fillfactor = 70)', 'unknown-storage-table'],
]) {
  test(sql, () => {
    const context = { tables: new Map(), temporaryTables: new Set(), relativePath: 'fixture.sql', parseErrors: [] };
    if (!sql.startsWith('CREATE')) parseSchemaStatement(create, context);
    parseSchemaStatement(sql, context);
    assert.deepEqual(context.parseErrors.map(e => [e.severity, e.rule]), rule ? [['error', rule]] : []);
    assert.equal(context.tables.has('missing'), false);
    if (!rule) assert.equal(context.tables.get('logs').columns[0].type, 'text');
  });
}
