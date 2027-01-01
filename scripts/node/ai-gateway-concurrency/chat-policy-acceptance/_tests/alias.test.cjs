'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const { aliasMatrix, checkWire, policy, tool } = require('../oracle.cjs');
const { aliasCall, exercise } = require('../run.cjs');

const choice = name => ({ type: 'function', function: { name } });
const tools = [tool('other', ['blue']), tool('T'), tool('T_run_0', ['green'])];

test('H1 resolves the actual forced schema, independent of alias spelling and catalog order', () => {
  assert.deepEqual(policy('alias'), {
    tools: [tool('T', ['green']), tool('T_run_0', ['blue'])], tool_choice: choice('T_run_0'),
  });
  const check = (name, catalog = tools) => checkWire('alias', false, { tools: catalog, tool_choice: choice(name) }, true);
  check('other');
  check('T_run_0', [tool('T'), tool('renamed', ['green']), tool('T_run_0', ['blue'])]);
  for (const wrong of ['T_run_0', 'T', 'missing']) assert.throws(() => check(wrong));
  assert.throws(() => check('other', tools.slice(0, 2)));
  assert.throws(() => check('other', [...tools.slice(0, 2), tool('other', ['green'])]));
  assert.throws(() => check('other', [...tools.slice(0, 2), tool('lost', ['blue'])]));
});

test('alias covers three providers, fresh and B receipt, JSON and SSE', async () => {
  const rows = aliasMatrix();
  assert.equal(rows.length, 12);
  const run = `chatcmpl-${'a'.repeat(36)}`;
  for (const code of ['deepseek', 'openai', 'openai_compatible']) for (const callback of [false, true]) {
    for (const stream of [false, true]) {
      const id = `${code}/${callback ? 'callback' : 'fresh'}/${stream ? 'sse' : 'json'}/alias`;
      const c = rows.find(r => r.id === id);
      assert.deepEqual(c, { id, code, callback, stream, scenario: 'alias', historical: true });
      const row = { turns: [] };
      await exercise(c, {}, { async exchange(slot, { body }) {
        const seed = slot.trace.kind === 'same';
        assert.equal(body.stream, stream);
        assert.deepEqual(body.tools, policy(seed ? 'same' : 'alias').tools);
        slot.trace.requests++;
        slot.wire = { messages: body.messages, tools: seed ? [tool('T'), ...body.tools] : tools,
          tool_choice: seed ? undefined : choice('other') };
        if (!seed) {
          const upstream = aliasCall(slot);
          assert.equal(upstream.function.name, 'other');
          assert.deepEqual(JSON.parse(upstream.function.arguments), { mode: 'blue' });
        }
        const call = { ...slot.call, index: 0, id: `calltask_${'b'.repeat(32)}_${slot.call.id}` };
        const message = { tool_calls: [call] };
        const frame = { id: seed || !callback ? run : `${run}-bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb`,
          choices: [{ finish_reason: 'tool_calls', [stream ? 'delta' : 'message']: message }] };
        return stream ? [frame, { type: '[DONE]' }] : frame;
      } }, row);
      assert.equal(row.stage, 'passed');
      assert.deepEqual(row.turns.map(t => t.delivered), callback ? ['B', 'T_run_0'] : ['T_run_0']);
      assert.deepEqual(row.turns.at(-1).selectedSchema, tools[0].function.parameters);
    }
  }
});
