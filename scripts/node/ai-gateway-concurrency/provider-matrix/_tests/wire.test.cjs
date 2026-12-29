'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { serveWire } = require('../wire.cjs');

const expected = [
  { role: 'user', content: 'one' },
  { role: 'assistant', content: 'two' },
  { role: 'user', content: 'one more' },
];
const base = {
  method: 'POST', headers: { 'Content-Type': 'application/json; charset=utf-8' },
  model: 'upstream', responseId: 'resp_1', reply: ' answer\n🙂 " ', expected,
};
const stream = { model: base.model, stream: true };
const tool = { name: 'lookup', id: 'call_1', output: 'result' };
const block = text => ({ type: 'text', text });
const chat = { ...base, code: 'deepseek', url: '/v1/chat/completions', body: { ...stream, messages: expected } };

function reject(request) {
  assert.throws(() => serveWire(request), error => {
    assert.equal(error.code, 'ERR_ASSERTION');
    assert.doesNotMatch(error.stack + JSON.stringify(error), /PRIVATE/);
    return true;
  });
}

function events(request) {
  const result = serveWire(request);
  assert.equal(result.status, 200);
  assert.match(result.headers['content-type'], /^text\/event-stream/);
  assert.equal(typeof result.body, 'string');
  assert.ok(result.body.endsWith('\n\n'));
  return result.body.slice(0, -2).split('\n\n').map(frame => {
    const lines = frame.split('\n');
    const data = lines.pop();
    assert.match(data, /^data: /);
    if (data === 'data: [DONE]') return 'done';
    const event = JSON.parse(data.slice(6));
    if (event.type) assert.deepEqual(lines, [`event: ${event.type}`]);
    return event;
  });
}

for (const [codes, url, key, encode, tools] of [
  [['openai', 'chatgpt-codex'], '/v1/responses', 'input', ({ role, content }) => ({
    role, type: 'message', content: [{ type: role === 'assistant' ? 'output_text' : 'input_text', text: content }],
  }), [
    { type: 'function_call', name: tool.name, call_id: tool.id, arguments: '{}' },
    { type: 'function_call_output', call_id: tool.id, output: tool.output },
  ]],
  [['deepseek', 'openai_compatible', 'aliyun_bailian'], chat.url, 'messages', m => m, [
    { role: 'assistant', content: null, tool_calls: [{ id: tool.id, type: 'function', function: { name: tool.name, arguments: '{}' } }] },
    { role: 'tool', tool_call_id: tool.id, content: tool.output },
  ]],
  [['anthropic'], '/v1/messages', 'messages', m => ({ role: m.role, content: [block(m.content)] }), [
    { role: 'assistant', content: [{ type: 'tool_use', id: tool.id, name: tool.name, input: {} }] },
    { role: 'user', content: [{ type: 'tool_result', tool_use_id: tool.id, content: [block(tool.output)] }] },
  ]],
  [['gemini'], '/v1beta/models/upstream:streamGenerateContent?alt=sse', 'contents', m => ({
    role: m.role === 'assistant' ? 'model' : 'user', parts: [{ text: m.content }],
  }), [
    { role: 'model', parts: [{ functionCall: { id: tool.id, name: tool.name, args: {} } }] },
    { role: 'user', parts: [{ functionResponse: { id: tool.id, name: tool.name, response: { content: tool.output } } }] },
  ]],
]) {
  for (const code of codes) test(`${code}: ordered dialogue, paired history and provider SSE`, () => {
    const [first, second, last] = expected.map(encode);
    const request = items => ({ ...base, code, url, tool, body: { ...(code === 'gemini' ? {} : stream), [key]: items } });
    const valid = request([first, ...tools, second, last]);
    const frames = events(valid);
    const end = frames.at(-1);
    if (key === 'input') {
      assert.equal(end.type, 'response.completed');
      assert.equal(end.response.id, base.responseId);
      assert.equal(end.response.output[0].content[0].text, base.reply);
      assert.equal(frames.filter(e => e.type === 'response.output_text.delta').map(e => e.delta).join(''), base.reply);
    } else if (code === 'gemini') {
      assert.equal(end.responseId, base.responseId);
      assert.equal(end.candidates[0].content.parts[0].text, base.reply);
      assert.equal(end.candidates[0].finishReason, 'STOP');
    } else if (code === 'anthropic') {
      assert.equal(frames[0].message.id, base.responseId);
      assert.equal(frames.find(e => e.type === 'content_block_delta').delta.text, base.reply);
      assert.equal(end.type, 'message_stop');
    } else {
      assert.equal(end, 'done');
      assert.equal(frames[0].id, base.responseId);
      assert.equal(frames.slice(0, -1).flatMap(e => e.choices.map(c => c.delta.content)).join(''), base.reply);
      assert.ok(frames.some(e => e.choices?.[0]?.finish_reason === 'stop'));
    }
    for (const items of [[second, ...tools, first, last], [first, ...tools, second],
      [first, ...tools, second, second, last], [first, tools[1], tools[0], second, last],
      [first, ...tools, tools[1], second, last], [first, tools[0], second, last]]) reject(request(items));
    for (const field of ['id', 'name', 'output']) reject({ ...valid, tool: { ...tool, [field]: 'PRIVATE' } });
    reject({ ...valid, model: 'PRIVATE' });
    reject({ ...valid, url: '/wrong?key=PRIVATE' });
  });
}

test('native delta binds the exact previous ID and excludes replay', () => {
  const req = { ...base, code: 'openai', url: '/v1/responses', previousId: 'old', expected: expected.slice(-1) };
  const body = { ...stream, input: 'one more', previous_response_id: 'old' };
  events({ ...req, body: JSON.stringify(body) });
  reject({ ...req, body, previousId: undefined });
  reject({ ...req, body: { ...body, previous_response_id: 'PRIVATE' } });
  reject({ ...req, body: { ...body, input: expected } });
});

test('system is separate, empty reasoning must be present, exact text is not trimmed', () => {
  const request = assistant => ({ ...chat, reasoning: '', body: { ...stream, messages: [
    { role: 'system', content: 'instructions' }, expected[0], assistant, expected[2],
  ] } });
  const assistant = { ...expected[1], reasoning_content: '' };
  events(request(assistant));
  reject(request(expected[1]));
  reject(request({ ...assistant, reasoning_content: 'PRIVATE' }));
  reject(request({ ...assistant, content: 'two ' }));
  reject(request({ ...assistant, role: 'system' }));
});

test('malformed transport and JSON fail without echoing input', () => {
  for (const patch of [{ code: 'PRIVATE' }, { method: 'GET' }, { headers: { authorization: 'PRIVATE' } },
    { body: 'PRIVATE' }, { body: null }, { body: { ...chat.body, stream: false } },
    { body: { ...chat.body, messages: [null] } }]) reject({ ...chat, ...patch });
});

test('mixed assistant text and tool history preserve both projections', () => {
  const assistant = {
    ...expected[1], reasoning_content: 'thought',
    tool_calls: [{ type: 'function', id: tool.id, function: { name: tool.name, arguments: '{}' } }],
  };
  const output = { role: 'tool', tool_call_id: tool.id, content: tool.output };
  const messages = [expected[0], assistant, output, expected[2]];
  const request = { ...chat, tool, reasoning: 'thought', body: { ...stream, messages } };
  events(request);
  reject({ ...request, tool: undefined });
  reject({ ...request, body: { ...stream, messages: [expected[0], assistant, expected[2], output] } });
  reject({ ...request, body: { ...stream, messages: [expected[0], assistant, output, assistant, output, expected[2]] } });
});

test('Gemini promotes JSON object tool outputs without losing fields', () => {
  const req = {
    ...base, code: 'gemini', url: '/models/upstream:streamGenerateContent?alt=sse',
    expected: expected.slice(-1), tool: { ...tool, output: '{"ok":true,"count":2}' },
    body: { contents: [
      { role: 'model', parts: [{ functionCall: { id: tool.id, name: tool.name } }] },
      { role: 'user', parts: [{ functionResponse: { id: tool.id, name: tool.name, response: { count: 2, ok: true } } }, { text: 'one more' }] },
    ] },
  };
  events(req);
  reject({ ...req, tool: { ...tool, output: '{"ok":true}' } });
  reject({ ...req, url: req.url.replace('sse', 'json') });
});

test('Responses sockets reject HTTP-only options even when false', () => {
  for (const code of ['openai', 'chatgpt-codex']) {
    const body = { type: 'response.create', model: base.model, input: expected };
    const req = { ...base, code, url: '/v1/responses', method: 'GET', body };
    events(req);
    for (const flags of [{ stream: true }, { stream: false }, { background: false }, { background: true }]) {
      reject({ ...req, body: { ...body, ...flags } });
    }
  }
});

test('Responses replay keeps mid-turn instructions exactly once immediately after the receipt', () => {
  const { cells, scenario } = require('../matrix.cjs');
  const cell = cells.find(c => c.name === 'openai:responses');
  const replay = scenario(cell, base.model, 'sample', 2, { reply: 'answer' });
  const input = replay.body.input;
  assert.equal(input.at(-2).role, 'developer');
  const request = { ...base, ...replay, model: base.model, url: '/v1/responses' };
  serveWire(request);
  const update = input.at(-2);
  for (const changed of [input.filter(x => x !== update),
    [update, ...input.filter(x => x !== update)], [update, ...input],
    input.map(x => x === update ? { ...x, role: 'user' } : x)]) {
    reject({ ...request, body: { ...replay.body, input: changed } });
  }
});
