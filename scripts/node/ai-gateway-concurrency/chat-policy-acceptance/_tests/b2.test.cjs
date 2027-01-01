'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { b2Matrix, policy, checkWire, tool } = require('../oracle.cjs');
const { exercise, historicalClient } = require('../run.cjs');

test('B2 publishes T only through the historical item and rejects a discarded draft', async () => {
  const url = '/orchestration/draft';
  const document = { graph: { nodes: [{ type: 'llm', config: {} }] } };
  let saved;
  const client = historicalClient({
    async write(path, method, body) { saved = structuredClone(body.document); },
    async read(path) {
      assert.equal(path, '/orchestration');
      return { data: { draft: { document: saved } } };
    },
  });
  await client.write(url, 'PUT', { document });
  assert.deepEqual(saved.graph.nodes[0].config, {
    llm_parameters: { items: { tools: { enabled: true, value: [tool('T')] } } },
  });
  const dropping = historicalClient({ write: async () => {}, read: async () => {
    delete saved.graph.nodes[0].config.llm_parameters.items.tools;
    return { data: { draft: { document: saved } } };
  } });
  await assert.rejects(dropping.write(url, 'PUT', { document }), /historical tools/);
});

test('B2 preserves T, not stale client tools or choice', () => {
  const rows = b2Matrix();
  assert.equal(new Set(rows.map(r => r.id)).size, 14);
  assert.equal(rows.reduce((n, r) => n + 1 + Number(r.callback), 0), 20);
  assert.deepEqual([...new Set(rows.map(r => r.code))], ['deepseek', 'openai_compatible']);
  for (const { scenario, callback, historical } of rows) {
    assert.equal(historical, true);
    const names = { omit: 'T', clear: 'T', replace: 'TAC', disable: 'TAC', 'force-t-only': 'TAB' }[scenario];
    const wire = { tools: [...names].map(n => tool(n)), tool_choice: policy(scenario).tool_choice };
    const check = w => checkWire(scenario, callback, w, historical);
    check(wire);
    assert.throws(() => check({ ...wire, tools: wire.tools.slice(1) }), /definitions/);
    assert.throws(() => check({ ...wire, tools: [...wire.tools, tool('B')] }), /definitions/);
    assert.throws(() => check({ ...wire, tool_choice: 'required' }), /choice/);
  }
});

test('B2 corrects only C to T on the same B receipt; reject leaks and new tasks', async () => {
  const scenario = b2Matrix().find(r => r.scenario === 'force-t-only');
  const run = `chatcmpl-${'a'.repeat(36)}`;
  async function simulate(fault) {
    let rejected;
    const mock = { async exchange(slot, request) {
      const { trace, call } = slot;
      if (trace.kind === 'force-c-only') {
        rejected = structuredClone(request);
        assert.deepEqual(request.body.tool_choice, { type: 'function', function: { name: 'C' } });
        assert.ok(!('tools' in request.body));
        if (fault === 'leak') trace.requests++;
        throw Object.assign(new Error(), { stage: 'HTTP 400 rejected' });
      }
      trace.requests++;
      const seed = trace.kind === 'same';
      if (!seed) {
        rejected.body.tool_choice.function.name = 'T';
        assert.deepEqual(request, rejected);
      }
      slot.wire = { tools: [tool('T'), ...policy('same').tools], messages: request.body.messages,
        tool_choice: request.body.tool_choice };
      const delivered = { ...call, id: `calltask_${'b'.repeat(32)}_${call.id}` };
      return { id: seed || fault === 'restart' ? run : `${run}-bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb`,
        choices: [{ finish_reason: 'tool_calls', message: { tool_calls: [delivered] } }] };
    } };
    const row = { turns: [] };
    await exercise(scenario, {}, mock, row);
    assert.equal(row.stage, 'passed');
    assert.equal(row.turns.at(-1).delivered, 'T');
    assert.deepEqual(row.turns.map(t => t.requests), [1, 0, 1]);
  }
  await simulate();
  await assert.rejects(simulate('leak'), /unknown choice reached model/);
  await assert.rejects(simulate('restart'), /original run\/task/);
});
