'use strict';

const assert = require('node:assert/strict');

const model = 'gpt-6.1-terra';
const cases = [
  { id: 'idle_developer', developer: true, idle: true, reissue: true },
  { id: 'idle_developer_sse', developer: true, idle: true, reissue: true, fallback: true },
  { id: 'stale_ws', stale: true, reissue: true },
  { id: 'stale_sse', stale: true, reissue: true, fallback: true },
  { id: 'stale_auto', stale: true },
  { id: 'stale_committed', stale: true, committed: true },
  { id: 'client_ws', reissue: true },
  { id: 'client_committed', reissue: true, partial: true },
  { id: 'client_parallel', reissue: true, parallel: true },
  { id: 'client_twice', reissue: true, repeatFailure: true },
  { id: 'client_sse', reissue: true, fallback: true },
  { id: 'client_full', reissue: true, full: true, zeroRetries: true },
  { id: 'delta_ws', replay: true },
  { id: 'full_ws', full: true },
  { id: 'delta_sse', sse: true },
  { id: 'full_sse', full: true, sse: true },
  { id: 'developer', developer: true },
  { id: 'next_tool', nextTool: true },
  { id: 'new_user', newUser: true },
  { id: 'parallel', parallel: true },
  { id: 'committed', committed: true },
  { id: 'double_close', double: true },
  { id: 'exhausted', double: true, exhausted: true },
];

function assertInventory(rows) {
  assert.ok(cases.length > 0);
  assert.deepEqual(rows.map(({ id, verdict }) => [id, verdict]), cases.map(({ id }) => [id, 'PASS']));
}

function assertAttempts({ id, developer, committed, nextTool, newUser, double, repeatFailure, exhausted }, attempts) {
  const count = committed ? 2 : exhausted ? 5 : (double || repeatFailure || nextTool || newUser) ? 4 : 3;
  assert.equal(attempts.length, count, 'physical response.create count including tool seed');
  const [seed, delta, retry, followup] = attempts;
  const user = { role: 'user', content: 'fixture ' + id };
  const call = { type: 'function_call', call_id: 'call_' + id, name: 'fixture', arguments: '{}' };
  const result = { type: 'function_call_output', call_id: call.call_id, output: 'ok' };
  const full = [user, call, result];
  if (developer) full.push({ role: 'developer', content: 'additional context' });

  // The semantic projection strips type:message. Native passthrough cannot satisfy this vector.
  assert.deepEqual(seed.input, [user]);
  assert.ok(seed.tools.some((tool) => tool.name === 'fixture'));
  for (const attempt of attempts) {
    assert.equal(attempt.model, model);
    assert.deepEqual(attempt.tools, seed.tools);
    assert.deepEqual(attempt.reasoning, seed.reasoning);
    if (attempt === delta && !developer) {
      assert.equal(attempt.previous_response_id, 'resp_' + id + '_1');
      assert.deepEqual(attempt.input, [result]);
    } else if (attempt === followup && nextTool) {
      assert.equal(attempt.previous_response_id, 'resp_' + id + '_3');
      assert.deepEqual(attempt.input, [{ ...result, call_id: 'call_next', output: 'second' }]);
    } else {
      assert.ok(!Object.hasOwn(attempt, 'previous_response_id'), 'unexpected provider cursor');
    }
  }
  if (developer) assert.deepEqual(delta.input, full);
  if (!committed) assert.deepEqual(retry.input, full);
  if (double || repeatFailure) for (const attempt of attempts.slice(3)) assert.deepEqual(attempt.input, full);
  if (newUser) assert.deepEqual(followup.input, [...full, { role: 'user', content: 'please continue' }]);
}

function terminal(events, expected) {
  const terminals = events.filter((event) =>
    ['error', 'response.completed', 'response.failed', 'response.cancelled', 'response.incomplete'].includes(event.type));
  assert.deepEqual(terminals.map((event) => event.type), [expected]);
  assert.equal(events.at(-1), terminals[0]);
  return terminals[0].response;
}

function assertCompletion(events, seed = false) {
  const response = terminal(events, 'response.completed');
  assert.ok(response.id);
  assert.equal(response.status, 'completed');
  if (!seed) {
    const text = response.output.filter((item) => item.role === 'assistant')
      .flatMap((item) => item.content).filter((part) => part.type === 'output_text').map((part) => part.text);
    assert.deepEqual(text, ['OK']);
    assert.ok(!response.output.some((item) => item.type === 'function_call'));
    const deltas = events.filter((event) => event.type === 'response.output_text.delta');
    if (deltas.length) assert.equal(deltas.map((event) => event.delta).join(''), 'OK');
  }
  return response;
}

module.exports = { assertAttempts, assertCompletion, assertInventory, cases, model, terminal };
