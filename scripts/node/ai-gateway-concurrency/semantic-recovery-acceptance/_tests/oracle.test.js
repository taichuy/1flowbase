'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { assertAttempts, assertInventory, assertCompletion, cases } = require('../oracle');

const message = { role: 'user', content: 'fixture delta_ws' };
const call = { type: 'function_call', name: 'fixture', arguments: '{}', call_id: 'call_delta_ws' };
const result = { type: 'function_call_output', call_id: call.call_id, output: 'ok' };
const common = { model: 'gpt-6.1-terra', tools: [{ type: 'function', name: 'fixture' }] };
const attempts = [
  { ...common, input: [message] },
  { ...common, previous_response_id: 'resp_delta_ws_1', input: [result] },
  { ...common, input: [message, call, result] },
];
const row = { id: 'delta_ws' };

test('cursor loss requires exactly one complete ordered semantic rebuild', () => {
  assertAttempts(row, attempts);
  for (const mutate of [
    (a) => a.pop(),
    (a) => a.push(a[2]),
    (a) => delete a[1].previous_response_id,
    (a) => { a[2].previous_response_id = null; },
    (a) => { a[2].input = [result]; },
    (a) => a[2].input.reverse(),
    (a) => { a[2].input[1].call_id = 'other'; },
    (a) => { a[2].input[2].output = 'different'; },
    (a) => { a[2].tools = []; },
    (a) => { a[0].input[0].type = 'message'; }, // native shape
  ]) {
    const copy = structuredClone(attempts);
    mutate(copy);
    assert.throws(() => assertAttempts(row, copy));
  }
});

test('semantic recovery gate rejects missing, duplicate and failed cases', () => {
  const rows = cases.map(({ id }) => ({ id, verdict: 'PASS' }));
  assertInventory(rows);
  for (const invalid of [[], rows.slice(1), rows.map(() => rows[0]), [...rows.slice(1), { ...rows[0], verdict: 'FAIL' }]]) {
    assert.throws(() => assertInventory(invalid));
  }
});

test('successful client stream has one terminal and never repeats output', () => {
  const delta = { type: 'response.output_text.delta', delta: 'OK' };
  const done = { type: 'response.completed', response: { id: 'response', status: 'completed',
    output: [{ role: 'assistant', content: [{ type: 'output_text', text: 'OK' }] }] } };
  assertCompletion([delta, done]);
  for (const events of [[delta], [delta, delta, done], [done, done], [{ type: 'response.failed' }, done]]) {
    assert.throws(() => assertCompletion(events));
  }
});

test('a subsequent tool uses only the recovered cursor, while a new user turn uses complete input', () => {
  const next = { ...common, previous_response_id: 'resp_delta_ws_3',
    input: [{ ...result, call_id: 'call_next', output: 'second' }] };
  const fresh = { ...common, input: [message, call, result, { role: 'user', content: 'please continue' }] };
  const nextTool = { ...row, nextTool: true };
  const newUser = { ...row, newUser: true };
  assertAttempts(nextTool, [...attempts, next]);
  assertAttempts(newUser, [...attempts, fresh]);
  assert.throws(() => assertAttempts(nextTool, [...attempts, { ...next, previous_response_id: 'resp_delta_ws_1' }]));
  assert.throws(() => assertAttempts(newUser, [...attempts, { ...fresh, previous_response_id: 'resp_delta_ws_3' }]));
  assert.throws(() => assertAttempts(newUser, [...attempts, { ...fresh, input: [fresh.input.at(-1)] }]));
});

test('each new client create after a proven failure gets one cursorless send', () => {
  const double = { ...row, double: true };
  const success = [...attempts, attempts[2]];
  assertAttempts(double, success);
  const exhausted = { ...double, exhausted: true };
  // Seed, cursor failure, failed automatic rebuild, failed client reissue,
  // then one successful reissue. A second automatic send would be a sixth call.
  const all = [...success, attempts[2]];
  assertAttempts(exhausted, all);
  assertAttempts({ ...row, repeatFailure: true }, success);
  assert.throws(() => assertAttempts(exhausted, success));
  assert.throws(() => assertAttempts(exhausted, [...success, attempts[1]]));
  assert.throws(() => assertAttempts(double, all));
  assert.throws(() => assertAttempts(exhausted, [...all, attempts[2]]));
  assert.throws(() => assertAttempts(double, [...attempts, attempts[1]]));
  assert.throws(() => assertAttempts(double, [...attempts, { ...attempts[2], input: [result] }]));
});


test('recovery node retries are explicit and scoped to their fixture', () => {
  const { configureDraft } = require('../../gateway-fixture/bootstrap');
  function config(provider) {
    const llm = { type: 'llm', config: {} };
    configureDraft({ graph: { nodes: [{type: 'start', config: {}}, llm] } }, provider, 'model');
    return llm.config;
  }
  const configured = config({ max_retries: 2 });
  assert.equal(configured.retry_enabled, true);
  assert.equal(configured.max_retries, 2);
  assert.equal(config({ max_retries: 2, retry_enabled: false }).retry_enabled, false);
  assert.equal(config({}).retry_enabled, undefined);
});
