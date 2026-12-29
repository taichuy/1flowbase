'use strict';

const assert = require('node:assert/strict');
const { isDeepStrictEqual } = require('node:util');
const sse = require('./wire-sse.cjs');

const protocols = new Map([
  ['openai', 'responses'], ['chatgpt-codex', 'responses'],
  ['deepseek', 'chat'], ['openai_compatible', 'chat'], ['aliyun_bailian', 'chat'],
  ['anthropic', 'anthropic'], ['gemini', 'gemini'],
]);

// Never attach wire values (including JSON parse errors) to assertion diagnostics.
function check(valid, field) {
  if (!valid) assert.fail(`wire mismatch: ${field}`);
}

function parse(value, decode, field) {
  try {
    return decode(value);
  } catch {
    assert.fail(`wire malformed: ${field}`);
  }
}

function readRequest(protocol, { method, url, headers, model, body, previousId }) {
  const ws = method === 'GET';
  check(ws ? protocol === 'responses' : method === 'POST', 'method');
  const type = typeof headers?.get === 'function' ? headers.get('content-type') : Object.entries(headers ?? {})
    .find(([name]) => name.toLowerCase() === 'content-type')?.[1];
  if (!ws) check(typeof type === 'string' && type.split(';')[0].trim().toLowerCase() === 'application/json', 'content-type');
  check(url instanceof URL || (typeof url === 'string' && /^(?:https?:\/\/|\/)/.test(url)), 'url');
  const target = parse(url, value => new URL(value, 'http://wire.invalid'), 'url');
  const path = parse(target.pathname, decodeURIComponent, 'path').replace(/\/$/, '');
  if (Buffer.isBuffer(body) || typeof body === 'string') body = parse(String(body), JSON.parse, 'JSON');
  check(body && typeof body === 'object' && !Array.isArray(body), 'body');
  check(previousId === undefined || (protocol === 'responses' && typeof previousId === 'string' && previousId), 'previousId');
  check(body.previous_response_id === previousId, 'previous_response_id');
  if (protocol === 'gemini') {
    check(path.endsWith(`/models/${model.replace(/^models\//, '')}:streamGenerateContent`), 'model action');
    check(body.model === undefined || body.model === model, 'model');
    check(target.searchParams.get('alt') === 'sse', 'alt');
    return body.contents;
  }
  const endpoint = { responses: '/responses', chat: '/chat/completions', anthropic: '/messages' };
  check(path.endsWith(endpoint[protocol]), 'endpoint');
  check(body.model === model, 'model');
  if (ws) {
    check(body.type === 'response.create', 'response.create');
    check(!Object.hasOwn(body, 'stream') && !Object.hasOwn(body, 'background'), 'WS transport options');
  } else check(body.stream === true, 'stream');
  if (protocol !== 'responses') return body.messages;
  return typeof body.input === 'string' ? [{ role: 'user', content: body.input }] : body.input;
}

function text(content, types) {
  if (typeof content === 'string') return content;
  check(Array.isArray(content) && content.length, 'content');
  return content.map(part => {
    check(types.includes(part?.type) && typeof part.text === 'string', 'text block');
    return part.text;
  }).join('');
}

// Gemini wraps plain text, but promotes a JSON object string to the response itself.
function geminiOutput(output) {
  try {
    const value = JSON.parse(output);
    if (value && typeof value === 'object' && !Array.isArray(value)) return value;
  } catch { /* plain text */ }
  return { content: output };
}

function validate(protocol, items, { expected, tool, reasoning, instruction }) {
  check(Array.isArray(items) && Array.isArray(expected) && expected.at(-1)?.role === 'user', 'dialogue');
  const dialogue = [];
  // One optional adjacent pair. The call may share an assistant message with
  // visible text, and a result may share the next user message with text.
  let callIndex;
  let paired = false;
  const thoughts = [];
  function message(role, content) {
    check(role === 'user' || role === 'assistant', 'role');
    dialogue.push({ role, content });
  }
  function call(index, role, id, name) {
    check(tool && role === 'assistant' && callIndex === undefined, 'unexpected tool call');
    check(id === tool.id && name === tool.name, 'tool identity');
    callIndex = index;
  }
  function result(index, role, id, output) {
    check(role === 'user' && callIndex !== undefined && index === callIndex + 1 && !paired, 'unpaired tool result');
    const value = protocol === 'gemini' ? geminiOutput(tool.output) : tool.output;
    check(id === tool.id && isDeepStrictEqual(output, value), 'tool result');
    paired = true;
  }

  for (const [index, item] of items.entries()) {
    check(item && typeof item === 'object', 'item');
    const { role, content } = item;
    if (protocol === 'responses') {
      if (item.type === 'function_call') call(index, 'assistant', item.call_id, item.name);
      else if (item.type === 'function_call_output') result(index, 'user', item.call_id, text(item.output, ['input_text']));
      else {
        check(item.type === undefined || item.type === 'message', 'input type');
        if (role === 'system' || role === 'developer') continue;
        message(role, text(content, role === 'assistant' ? ['input_text', 'output_text'] : ['input_text']));
      }
    } else if (protocol === 'chat') {
      if (item.reasoning_content !== undefined) {
        check(role === 'assistant', 'reasoning role');
        thoughts.push(item.reasoning_content);
      }
      const calls = item.tool_calls ?? [];
      check(Array.isArray(calls), 'tool_calls');
      for (const entry of calls) {
        check(entry?.type === 'function', 'tool type');
        call(index, role, entry.id, entry.function?.name);
      }
      if (role === 'tool') result(index, 'user', item.tool_call_id, text(content, ['text']));
      else if (role !== 'system' && role !== 'developer' && !(calls.length && (content == null || content === ''))) {
        message(role, text(content, ['text']));
      }
    } else {
      const gemini = protocol === 'gemini';
      const actor = gemini && role === 'model' ? 'assistant' : role;
      if (gemini) check(role === 'model' || role === 'user', 'Gemini role');
      const parts = gemini ? item.parts : typeof content === 'string' ? [{ type: 'text', text: content }] : content;
      check(Array.isArray(parts) && parts.length, 'parts');
      const visible = [];
      for (const part of parts) {
        check(part && typeof part === 'object', 'part');
        if (gemini) {
          const fields = ['text', 'functionCall', 'functionResponse'];
          check(fields.filter(key => Object.hasOwn(part, key)).length === 1, 'Gemini part');
        }
        if (gemini && part.functionCall) call(index, actor, part.functionCall.id, part.functionCall.name);
        else if (gemini && part.functionResponse) {
          const response = part.functionResponse;
          check(response.name === tool?.name, 'functionResponse name');
          result(index, actor, response.id, response.response);
        } else if (!gemini && part.type === 'tool_use') call(index, actor, part.id, part.name);
        else if (!gemini && part.type === 'tool_result') result(index, actor, part.tool_use_id, text(part.content, ['text']));
        else {
          check((gemini || part.type === 'text') && typeof part.text === 'string', 'part text');
          visible.push(part.text);
        }
      }
      if (visible.length) message(actor, visible.join(''));
    }
  }
  check(!tool || paired, 'missing tool pair');
  if (instruction !== undefined) {
    const update = items[callIndex + 2];
    check(update?.role === (protocol === 'responses' ? 'developer' : 'system'), 'instruction role');
    check(text(update.content, protocol === 'responses' ? ['input_text'] : ['text']) === instruction,
      'instruction content');
    check(items.filter(item => JSON.stringify(item.content)?.includes(instruction)).length === 1,
      'duplicate instruction');
  }
  if (reasoning !== undefined) {
    check(typeof reasoning === 'string' && isDeepStrictEqual(thoughts, [reasoning]), 'reasoning_content');
  }
  check(dialogue.length === expected.length, 'dialogue length');
  dialogue.forEach((entry, index) => check(isDeepStrictEqual(entry, expected[index]), `dialogue[${index}]`));
}

function serveWire(request) {
  const base = protocols.get(request?.code);
  const protocol = base === 'responses' && request.route === 'chat/completions' ? 'chat' : base;
  check(protocol, 'provider');
  for (const field of ['model', 'reply', 'responseId']) {
    check(typeof request[field] === 'string' && request[field].length, field);
  }
  validate(protocol, readRequest(protocol, request), request);
  return { status: 200, headers: { 'content-type': 'text/event-stream' }, body: sse[protocol](request) };
}

module.exports = { serveWire };
