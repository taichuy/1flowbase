'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { cells, scenario, passed, versions } = require('../matrix.cjs');

test('all seven distinct providers require all four ingress lanes and exact turn coverage', () => {
  assert.equal(Object.keys(versions).length, 7);
  assert.equal(new Set(cells.map(c => c.name)).size, 28);
  const stats = { elapsedMs: 50, durationMs: 50, cycles: 1, completed: 84,
    upstream: 84, socketTurns: 6, rejected: 0, authorized: 1, disposed: true, durable: true,
    cells: Object.fromEntries(cells.map(c => [c.name, 3])) };
  assert.ok(passed(stats));
  for (const mutation of [{ disposed: false }, { durable: false }, { elapsedMs: 49 }, { failure: 'x' },
    { cells: {} }, { upstream: 85 }, { socketTurns: 5 }, { rejected: 1 }, { cycles: 0 }, { interrupted: true }, { authorized: 0 }]) {
    assert.ok(!passed({ ...stats, ...mutation }));
  }
});

test('continuation sends only delta, checks broker and upstream identifiers separately', () => {
  const first = { reply: 'answer', publicId: 'public', responseId: 'private' };
  for (const cell of cells) {
    const c = scenario(cell, 'alias', 'seed', 1, first);
    if (cell.route === 'responses') {
      assert.equal(c.body.previous_response_id, 'public');
      assert.equal(c.body.input.length, 1);
      assert.equal(c.previousId, cell.native ? 'private' : undefined);
      assert.equal(c.expected.length, cell.native ? 1 : 3);
    } else assert.equal(c.body.messages.length, 3);
    const replay = scenario(cell, 'alias', 'seed', 2, first);
    assert.ok(replay.tool);
    assert.equal(replay.body.previous_response_id, undefined);
  }
});
