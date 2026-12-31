'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const { collisionMatrix, tool, policy } = require('../oracle.cjs');
const { exercise } = require('../run.cjs');

async function simulate(callback, fault) {
  const run = `chatcmpl-${'a'.repeat(36)}`;
  let rejected;
  const mock = { async exchange(slot, request) {
    const { trace, call } = slot;
    if (trace.kind === 'collision') {
      rejected = structuredClone(request);
      assert.deepEqual(request.body.tools, [tool('T', ['green'])]);
      assert.deepEqual(request.body.tool_choice, { type: 'function', function: { name: 'T' } });
      if (fault === 'leak') trace.requests++;
      const error = { message: fault === 'unrelated' ? 'bad session' : 'ambiguous tool_choice T' };
      return Response.json(fault === 'mixed' ? { error, choices: [] } : { error },
        { status: fault === 'success' ? 200 : fault === 'server' ? 500 : 400 });
    }
    const seed = trace.kind === 'same';
    if (!seed) {
      Object.assign(rejected.body, policy('force'));
      assert.deepEqual(request, rejected);
    }
    trace.requests += !seed && fault === 'twice' ? 2 : 1;
    slot.wire = { tools: [tool('T'), ...request.body.tools], tool_choice: request.body.tool_choice,
      messages: request.body.messages };
    const delivered = { ...call, id: `calltask_${'b'.repeat(32)}_${call.id}` };
    return { id: seed || fault === 'restart' ? run : `${run}-bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb`,
      choices: [{ finish_reason: 'tool_calls', message: { tool_calls: [delivered] } }] };
  } };
  const row = { turns: [] };
  await exercise(collisionMatrix().find(c => c.callback === callback), {}, mock, row);
  assert.equal(row.stage, 'passed');
  assert.deepEqual(row.turns.map(t => t.requests), callback ? [1, 0, 1] : [0]);
  if (callback) assert.equal(row.turns.at(-1).delivered, 'C');
}

test('collision requires explicit rejection before outbound, then corrects the original B receipt once', async () => {
  assert.deepEqual(collisionMatrix().map(c => [c.code, c.callback, c.historical, c.stream]),
    ['deepseek', 'openai_compatible'].flatMap(code => [false, true].map(cb => [code, cb, true, false])));
  for (const callback of [false, true]) {
    await simulate(callback);
    for (const fault of ['leak', 'success', 'mixed', 'server', 'unrelated']) {
      await assert.rejects(simulate(callback, fault), /collision/);
    }
  }
  await assert.rejects(simulate(true, 'restart'), /original run\/task/);
  await assert.rejects(simulate(true, 'twice'), /outbound count/);
});
