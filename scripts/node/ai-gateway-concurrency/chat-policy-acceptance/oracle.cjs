'use strict';
const assert = require('node:assert/strict');
const providers = ['deepseek', 'openai', 'openai_compatible'];
const scenarios = ['same', 'remove', 'replace', 'clear', 'omit', 'narrow', 'disable', 'add', 'force'];

function matrix(only) {
  if (only) assert.ok(providers.includes(only));
  const rows = [];
  for (const code of only ? [only] : providers) for (const callback of [false, true]) {
    for (const stream of [false, true]) for (const scenario of scenarios) {
      const id = [code, callback ? 'callback' : 'fresh', stream ? 'sse' : 'json', scenario].join('/');
      rows.push({ id, code, callback, stream, scenario });
    }
  }
  return rows;
}

function b1Matrix() {
  return providers.flatMap(code => [false, true].map(stream => ({
    id: `${code}/callback/${stream ? 'sse' : 'json'}/force-a-only`,
    code, callback: true, stream, scenario: 'force-a-only',
  })));
}

function b2Matrix() {
  return ['deepseek', 'openai_compatible'].flatMap(code => {
    const rows = matrix(code).filter(({ callback, stream, scenario }) => !stream &&
      (callback ? ['clear', 'replace'] : ['omit', 'clear', 'disable', 'replace']).includes(scenario));
    rows.push({ id: `${code}/callback/json/force-t-only`, code, callback: true, stream: false, scenario: 'force-t-only' });
    return rows.map(row => ({ ...row, historical: true }));
  });
}

function aliasMatrix() {
  return matrix().filter(row => row.scenario === 'replace').map(row => ({
    ...row, historical: true, scenario: 'alias', id: row.id.replace(/replace$/, 'alias'),
  }));
}

function collisionMatrix() {
  return b2Matrix().filter(row => row.scenario === 'replace').map(row => ({
    ...row, scenario: 'collision', id: row.id.replace(/replace$/, 'collision'),
  }));
}

function tool(name, modes = ['red', 'blue']) {
  return { type: 'function', function: { name, description: `Select ${name}`, strict: true,
    parameters: { type: 'object', additionalProperties: false, required: ['mode'],
      properties: { mode: { type: 'string', enum: modes } } } } };
}

function policy(scenario) {
  const a = tool('A'), b = tool('B'), c = tool('C');
  switch (scenario) {
    case 'same': return { tools: [a, b] };
    case 'remove': return { tools: [a] };
    case 'replace': return { tools: [a, c] };
    case 'clear': return { tools: [] };
    case 'omit': return {};
    case 'narrow': return { tools: [tool('A', ['red']), b] };
    case 'disable': return { tools: [a, c], tool_choice: 'none' };
    case 'add': return { tools: [a, b, c] };
    case 'alias': return { tools: [tool('T', ['green']), tool('T_run_0', ['blue'])],
      tool_choice: { type: 'function', function: { name: 'T_run_0' } } };
    case 'collision': return { tools: [tool('T', ['green'])], ...policy('force-t-only') };
    case 'force-c-only': return { tool_choice: { type: 'function', function: { name: 'C' } } };
    case 'force-t-only': return { tool_choice: { type: 'function', function: { name: 'T' } } };
    case 'force-a-only': return { tool_choice: { type: 'function', function: { name: 'A' } } };
    case 'force': return { tools: [a, c], tool_choice: { type: 'function', function: { name: 'C' } } };
    default: throw new Error('unknown scenario');
  }
}

// Independent of the request builder and of the other lane's observed payload.
function checkWire(scenario, callback, { tools = [], tool_choice }, historical = false) {
  if (scenario === 'alias') {
    const schemas = new Map();
    for (const entry of tools) {
      assert.equal(entry.type, 'function');
      assert.match(entry.function.name, /\S/);
      schemas.set(entry.function.name, entry.function.parameters);
    }
    assert.equal(tools.length, 3, 'alias catalog size');
    assert.equal(schemas.size, tools.length, 'duplicate wire name');
    const blue = tool('T_run_0', ['blue']).function.parameters;
    assert.deepEqual(new Set(schemas.values()), new Set([
      tool('T').function.parameters, tool('T', ['green']).function.parameters, blue,
    ]), 'alias schemas');
    assert.equal(tool_choice?.type, 'function', 'forced function');
    assert.deepEqual(schemas.get(tool_choice.function?.name), blue, 'forced schema must be blue');
    return;
  }
  const clientNames = { same: 'AB', remove: 'A', replace: 'AC', clear: '', omit: callback ? 'AB' : '',
    narrow: 'AB', disable: 'AC', add: 'ABC', force: 'AC', 'force-a-only': 'AB', 'force-t-only': 'AB' }[scenario];
  const names = historical ? `T${clientNames}` : clientNames;
  assert.deepEqual(tools, [...names].map(name => tool(name,
    name === 'A' && scenario === 'narrow' ? ['red'] : ['red', 'blue'])), 'definitions');
  const expected = scenario === 'force' ? { type: 'function', function: { name: 'C' } }
    : scenario === 'force-t-only' ? { type: 'function', function: { name: 'T' } }
    : scenario === 'force-a-only' ? { type: 'function', function: { name: 'A' } }
    : scenario === 'disable' || !names ? 'none' : 'auto';
  const actual = tool_choice === undefined ? (names ? 'auto' : 'none') : tool_choice;
  assert.deepEqual(actual, expected, 'choice');
}

function reply(data, stream) {
  const frames = stream ? data.slice(0, -1) : [data];
  if (stream) assert.equal(data.at(-1)?.type, '[DONE]');
  const id = frames[0]?.id;
  assert.match(id, /^chatcmpl-.+/);
  const choices = frames.flatMap(frame => {
    assert.ok(!frame.error && frame.id === id && Array.isArray(frame.choices));
    return frame.choices;
  });
  let content = '', call;
  for (const choice of choices) {
    const part = stream ? choice.delta : choice.message;
    content += part.content ?? '';
    for (const item of part.tool_calls ?? []) {
      if (stream) assert.equal(item.index, 0);
      if (!call) call = { id: item.id, type: item.type, function: { name: '', arguments: '' } };
      else assert.ok(stream && !item.id);
      call.function.name += item.function?.name ?? '';
      call.function.arguments += item.function?.arguments ?? '';
    }
  }
  assert.deepEqual(choices.map(c => c.finish_reason).filter(Boolean), [call ? 'tool_calls' : 'stop']);
  return { id, call, content };
}
module.exports = { matrix, b1Matrix, b2Matrix, aliasMatrix, collisionMatrix, tool, policy, checkWire, reply };
