'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { matrix, policy, checkWire, reply } = require('../oracle.cjs');

test('full Cartesian coverage; omission is not an empty array', () => {
  const rows = matrix();
  assert.equal(rows.length, 108);
  assert.equal(new Set(rows.map(r => r.id)).size, 108);
  assert.equal(matrix('openai').length, 36);
  assert.throws(() => matrix('other'));
  assert.deepEqual(policy('omit'), {});
  assert.deepEqual(policy('clear'), { tools: [] });
  for (const callback of [true, false]) {
    checkWire('omit', callback, callback ? policy('same') : {});
    assert.throws(() => checkWire('omit', callback, callback ? {} : policy('same')));
    assert.throws(() => checkWire('clear', callback, policy('same')));
  }
});

test('reject stale definitions, order, choice and missing explicit none', () => {
  for (const { scenario, callback } of matrix('deepseek')) {
    if (scenario === 'omit') continue;
    checkWire(scenario, callback, policy(scenario));
    if (scenario !== 'same') assert.throws(() => checkWire(scenario, callback, policy('same')));
  }
  const changed = policy('narrow');
  changed.tools[0].function.parameters.properties.mode.enum.push('blue');
  assert.throws(() => checkWire('narrow', true, changed));
  assert.throws(() => checkWire('same', false, { tools: policy('same').tools.reverse() }));
  assert.throws(() => checkWire('remove', true, { ...policy('remove'), tool_choice: policy('force').tool_choice }));
  assert.throws(() => checkWire('disable', true, policy('replace')));
});

test('SSE assembles one delivered callback, rejects missing terminal and duplicate calls', () => {
  const call = { id: 'calltask_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa_call_1', type: 'function',
    function: { name: 'B', arguments: '{"mode":"red"}' } };
  const frame = (delta, finish_reason = null) => ({ id: 'chatcmpl-run', choices: [{ delta, finish_reason }] });
  const events = [frame({ tool_calls: [{ ...call, index: 0, function: { name: 'B', arguments: '{' } }] }),
    frame({ tool_calls: [{ index: 0, function: { arguments: '"mode":"red"}' } }] }, 'tool_calls'), { type: '[DONE]' }];
  assert.deepEqual(reply(events, true).call, call);
  assert.throws(() => reply(events.slice(0, -1), true));
  assert.throws(() => reply([frame({ tool_calls: [{ ...call, index: 1 }] }), ...events], true));
});

test('B1 isolates six callbacks and corrects only the forced name, inheriting AB', () => {
  const { b1Matrix } = require('../oracle.cjs');
  const rows = b1Matrix();
  assert.equal(new Set(rows.map(r => `${r.code}/${r.stream}`)).size, 6);
  assert.ok(rows.every(r => r.callback && r.scenario === 'force-a-only'));
  for (const [kind, name] of [['force-c-only', 'C'], ['force-a-only', 'A']]) {
    assert.deepEqual(policy(kind), { tool_choice: { type: 'function', function: { name } } });
  }
  const corrected = { ...policy('same'), ...policy('force-a-only') };
  checkWire('force-a-only', true, corrected);
  for (const bad of [policy('same'), policy('force-a-only'), policy('force'),
    { ...corrected, ...policy('force-c-only') }]) {
    assert.throws(() => checkWire('force-a-only', true, bad));
  }
});
