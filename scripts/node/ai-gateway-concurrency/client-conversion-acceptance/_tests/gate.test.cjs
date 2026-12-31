'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { cases, checkWire, checkStream } = require('../conversion.cjs');
const { duration, iterate } = require('../run.cjs');
const { createProviderInstance, configureDraft } = require('../../gateway-fixture/bootstrap.js');

test('DeepSeek publication keeps alias separate and does not select OpenAI transport', async () => {
  let body;
  const provider = await createProviderInstance({ write: async (_, method, value) => {
    body = value;
    return { data: { id: 'owned' } };
  } }, { provider_code: 'deepseek' }, 'http://127.0.0.1:1111', 'fixture', 1, 'synthetic');
  assert.deepEqual(body.config, { api_key: 'synthetic', base_url: 'http://127.0.0.1:1111', validate_model: false });
  const nodes = ['start', 'llm'].map(type => ({ type, config: {} }));
  configureDraft({ graph: { nodes } }, provider, 'deepseek-4.1f');
  assert.equal(nodes[0].config.model_list[0].id, 'deepseek-4.1f');
  assert.equal(nodes[1].config.model_provider.model_id, 'fixture');
  assert.equal(nodes[1].config.llm_parameters, undefined);
});

test('visible tools are exact before and after addition', () => {
  const [before, after] = cases('seed');
  const wire = { model: 'real', stream: true, reasoning_effort: 'high', messages: [before.body.messages[0]],
    tools: [{ type: 'function', function: { name: 'ToolSearch' } }] };
  checkWire(before, wire, 'real');
  assert.throws(() => checkWire(after, wire, 'real'));
  wire.tools.push({ type: 'function', function: { name: 'Glob' } });
  checkWire(after, wire, 'real');
  wire.tools.push({ type: 'function', function: { name: 'DeferredToolPlaceholder' } });
  assert.throws(() => checkWire(after, wire, 'real'));
});

test('tool history, explicit empty reasoning, inline ids and effort cannot silently disappear', () => {
  for (const c of cases('seed').filter(c => !c.session && !c.visible)) {
    const wire = structuredClone(c.body);
    wire.model = 'real';
    if (wire.input) {
      const [dev, user, trace, call, result, update] = wire.input;
      assert.ok(result.id && result.id !== result.call_id, "tool result delivery ID must exercise compact replay");
      for (const item of [dev, user]) assert.ok(item.id && item.content[0].type === 'input_text');
      wire.messages = [{ role: 'system', content: dev.content[0].text }, { role: 'user', content: user.content[0].text },
        { role: 'assistant', reasoning_content: trace.content[0].text, tool_calls: [{ type: 'function', id: call.call_id, function: { name: call.name, arguments: call.arguments } }] },
        { role: 'tool', tool_call_id: result.call_id, content: result.output },
        { role: 'system', content: update.content[0].text }];
      wire.reasoning_effort = wire.reasoning.effort;
      delete wire.input;
      delete wire.reasoning;
    }
    checkWire(c, wire, 'real');
    if (c.body.input) {
      const changed = structuredClone(wire);
      changed.messages.at(-1).role = 'user';
      assert.throws(() => checkWire(c, changed, 'real'), /instruction role/);
      changed.messages.unshift(wire.messages.at(-1));
      changed.messages.pop();
      assert.throws(() => checkWire(c, changed, 'real'), /instruction role/);
      changed.messages = [...wire.messages, wire.messages.at(-1)];
      assert.throws(() => checkWire(c, changed, 'real'), /duplicated/);
    }
    const tool = wire.messages.find(m => m.role === 'tool');
    tool.tool_call_id += 'wrong';
    assert.throws(() => checkWire(c, wire, 'real'));
    tool.tool_call_id = tool.tool_call_id.slice(0, -5);
    if (c.body.input) wire.reasoning_effort = 'low';
    else delete wire.messages[1].reasoning_content;
    assert.throws(() => checkWire(c, wire, 'real'));
  }
});

test('stream must carry this turn and a unique successful terminal', () => {
  const c = cases('seed').find(c => c.ws);
  const events = [{ type: 'response.created' }, { type: 'response.output_text.delta', delta: 'ok' },
    { type: 'response.completed', response: { status: 'completed', output: [{ type: 'message', content: [{ type: 'output_text', text: 'ok' }] }] } }];
  checkStream(c, events, 'ok');
  for (const bad of [events.slice(0,-1), [...events, events.at(-1)], [{ type: 'error' }, ...events]]) {
    assert.throws(() => checkStream(c, bad, 'ok'));
  }
  assert.throws(() => checkStream(c, events, 'stale'));
});

function predecessor(c) {
  const call = { type: 'function_call', call_id: c.toolRound?.id };
  return { id: 'resp', answer: 'reply', call, output: [call] };
}

test('tool recovery binds the actual call and keeps instructions after its result', () => {
  const { bindPredecessor } = require('../conversion.cjs');
  for (const c of cases('seed').filter(c => c.toolRound && c.resume)) {
    assert.throws(() => bindPredecessor(c, { id: 'resp', call: { call_id: 'unowned' } }));
    const { body } = bindPredecessor(c, predecessor(c));
    assert.equal(body.previous_response_id, c.ws ? undefined : 'resp');
    if (c.toolRound.nested) {
      assert.match(c.toolRound.id, /^calltask_[0-9a-f]{32}_call_/);
      assert.equal(body.input.length, c.ws ? 3 : 1);
      const result = body.input.at(-1);
      assert.equal(result.type, 'function_call_output');
      assert.equal(result.call_id, c.toolRound.id);
      assert.deepEqual(result.output, c.ws ? [{ type: 'input_text', text: c.toolRound.output }] : c.toolRound.output);
      continue;
    }
    assert.equal(body.input.length, c.ws ? 4 : 2);
    assert.equal(body.input.at(-2).call_id, c.toolRound.id);
    assert.equal(body.input.at(-1).role, 'developer');
  }
});

test('positive duration, serial whole cycles and sticky failure', async () => {
  assert.equal(duration(), 1800000);
  for (const bad of ['0', '-1', 'NaN', 'Infinity', '']) assert.throws(() => duration(bad));
  let now = 0, active = false;
  const stats = {};
  await iterate(stats, cases("seed").length + 1, async c => {
    assert.equal(active, false);
    active = true;
    await Promise.resolve();
    active = false;
    if (++now === 1) throw new Error('synthetic failure');
    return predecessor(c);
  }, () => now);
  assert.equal(stats.cycles, 2);
  assert.equal(stats.failed, 1);
  assert.equal(stats.passed, 2 * cases("seed").length - 1);
});

test('aggregation rejects missing evidence, extra upstream calls and incomplete cleanup', async () => {
  const { passed } = require('../run.cjs');
  let clock = 0;
  const stats = { durationMs: 1, cleanup: { owner: true, mock: true }, upstream: { requests: cases("seed").length, rejected: 0 } };
  await iterate(stats, 1, async c => ({ ...predecessor(c), id: `resp-${++clock}` }), () => clock);
  assert.equal(passed(stats), true);
  for (const patch of [{ scenarios: {} }, { interrupted: true }, { elapsedMs: 0 }, { failed: 1 },
    { cleanup: { mock: true } }, { upstream: { requests: 10, rejected: 0 } }]) {
    assert.equal(passed({ ...stats, ...patch }), false);
  }
});

test('Messages and Chat require both streamed answer and protocol-specific stop', () => {
  for (const [route, events] of [
    ['messages', [{ type: 'message_start' }, { type: 'content_block_delta', delta: { type: 'text_delta', text: 'ok' } },
      { type: 'message_delta', delta: { stop_reason: 'end_turn' } }, { type: 'message_stop' }]],
    ['chat/completions', [{ choices: [{ delta: { content: 'ok' } }] },
      { choices: [{ delta: {}, finish_reason: 'stop' }] }, { type: '[DONE]' }]],
  ]) {
    checkStream({ route }, events, 'ok');
    assert.throws(() => checkStream({ route }, events.slice(0, -1), 'ok'));
    assert.throws(() => checkStream({ route }, events, 'stale'));
  }
});

test('latest client shapes cover Claude high and Codex plaintext reasoning replay', () => {
  const [claude, , , , codex] = cases('seed');
  assert.equal(claude.body.output_config?.effort, 'high');
  assert.equal(claude.body.thinking?.type, 'adaptive');
  assert.equal(claude.body.tools.at(-1).defer_loading, true);
  assert.equal(codex.body.input[0].status, undefined);
  assert.equal(codex.body.input[2].type, 'reasoning');
  assert.ok(codex.body.input[2].id);
  assert.equal(codex.body.input[2].content[0].type, 'reasoning_text');
});

test('incremental replay requires the previous user, answer, and new query in order', async () => {
  const [start, next] = cases('abc').filter(c => c.session === 'abc');
  assert.ok(start && next);
  const { bindPredecessor } = require('../conversion.cjs');
  assert.throws(() => bindPredecessor(next, undefined));
  const reply = { id: 'resp_abc', answer: 'ack-abc' };
  const bound = bindPredecessor(next, reply);
  assert.equal(bound.body.previous_response_id, reply.id);
  assert.equal(bound.body.input.length, 1);
  const messages = [start.body.input[0], { role: 'assistant', content: reply.answer }, next.body.input[0]];
  const wire = { model: 'real', stream: true, reasoning_effort: 'high', messages };
  checkWire(bound, wire, 'real');
  for (const bad of [messages.slice(1), messages.toReversed(), [messages[0], ...messages],
    [messages[0], { role: 'assistant', content: 'stale' }, messages[2]]]) {
    assert.throws(() => checkWire(bound, { ...wire, messages: bad }, 'real'));
  }
  const observed = [];
  await iterate({}, 1, async c => {
    if (c.toolRound) return predecessor(c);
    if (c.session) observed.push(c);
    return c.session ? reply : undefined;
  }, () => observed.length);
  assert.equal(observed.length, 2);
  assert.equal(observed[0].body.previous_response_id, undefined);
  assert.equal(observed[1].body.previous_response_id, reply.id);
});

test('Claude non-stream retry requires a complete Messages JSON answer for this turn', () => {
  const c = cases('seed').find(c => c.route === 'messages' && c.body.stream === false);
  assert.ok(c);
  const { checkReply } = require('../conversion.cjs');
  const reply = { type: 'message', role: 'assistant', content: [{ type: 'text', text: 'ok' }], stop_reason: 'end_turn' };
  checkReply(c, reply, 'ok');
  for (const bad of [[reply], { ...reply, stop_reason: null }, { ...reply, role: 'user' },
    { ...reply, content: [{ type: 'thinking', thinking: 'ok' }] }]) {
    assert.throws(() => checkReply(c, bad, 'ok'));
  }
  assert.throws(() => checkReply(c, reply, 'stale'));
});

test('Responses WebSocket creation uses only the delta, without HTTP flags or mutating SSE retry', () => {
  const { websocketCreate } = require('../run.cjs');
  const input = [{ role: 'user', content: 'What is the next number?' }];
  const body = Object.freeze({ model: 'fixture', stream: true, background: false,
    store: false, previous_response_id: 'resp_first', input });
  assert.deepEqual(websocketCreate(body), { type: 'response.create', model: 'fixture',
    store: false, previous_response_id: 'resp_first', input });
  assert.equal(body.stream, true);
});
