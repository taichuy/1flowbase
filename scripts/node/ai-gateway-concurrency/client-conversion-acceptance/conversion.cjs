'use strict';
const assert = require('node:assert/strict');
const model = 'deepseek-4.1f';
const schema = { type: 'object', properties: { key: { type: 'string' } }, required: ['key'] };

function cases(seed) {
  const common = { model, stream: true };
  const user = { role: 'user', content: `inspect-${seed}` };
  const call_id = `call_${seed}`;
  const fn = { name: 'probe', arguments: JSON.stringify({ key: seed }) };
  const tool = { name: fn.name, description: 'Synthetic lookup', parameters: schema };
  const output = `found-${seed}`;
  const inline = (role, text) => ({ type: 'message', id: `msg_${role}_${seed}`, role,
    content: [{ type: 'input_text', text }] });
  const turns = [
    ...[false, true].map(added => ({ name: added ? 'messages-added' : 'messages-eager', route: 'messages',
      visible: added ? ['ToolSearch', 'Glob'] : ['ToolSearch'], body: {
        ...common, model: `${model}[1m]`, max_tokens: 512, thinking: { type: 'adaptive' }, output_config: { effort: 'high' },
        tools: [{ name: 'ToolSearch', input_schema: schema },
          ...['DeferredToolPlaceholder', 'Glob'].map(name => ({ name, defer_loading: true, input_schema: schema }))],
        messages: [user, ...added ? [{ role: 'system', content: [
          { type: 'text', text: 'environment' },
          { type: 'tool_addition', tool: { type: 'tool_reference', name: 'Glob' } },
        ] }] : []],
      } })),
    ...[`reason-${seed}`, ''].map(reasoning_content => ({ name: reasoning_content ? 'chat-reason' : 'chat-empty',
      route: 'chat/completions', body: { ...common, reasoning_effort: 'high', tools: [{ type: 'function', function: tool }],
        messages: [user, { role: 'assistant', content: null, reasoning_content,
          tool_calls: [{ type: 'function', id: call_id, function: fn }] },
        { role: 'tool', tool_call_id: call_id, content: output },
        { role: 'assistant', content: `visible-${seed}` }, { role: 'user', content: `resume-${seed}` }],
      } })),
    ...[false, true].map(ws => ({ name: ws ? 'responses-ws' : 'responses-sse', route: 'responses', ws,
      body: { ...common, store: false, reasoning: { effort: 'high' }, tools: [{ type: 'function', ...tool }],
        input: [inline('developer', `policy-${seed}`), inline('user', user.content),
          { type: 'reasoning', id: `rs_${seed}`, summary: [], encrypted_content: null,
            content: [{ type: 'reasoning_text', text: `trace-${seed}` }] },
          { type: 'function_call', id: `fc_${seed}`, status: 'completed', call_id, ...fn },
          { type: 'function_call_output', id: `fco_${seed}`, call_id, output },
          inline('developer', `<command_sessions>running ${seed}</command_sessions>`)],
      } })),
    ...[false, true].map(resume => ({ name: resume ? 'responses-resume' : 'responses-start',
      route: 'responses', session: seed, resume, first: user,
      body: { ...common, store: false, reasoning: { effort: 'high' },
        input: [resume ? { role: 'user', content: `recall-${seed}` } : user] } })),
    ...['sse', 'ws', 'nested-sse', 'nested-ws'].flatMap(transport => {
      const nested = transport.startsWith('nested-');
      // A gateway upstream can use the same encoding as our legacy callbacks.
      const id = nested ? `calltask_11111111111141118111111111111111_call_${transport}_${seed}` : `call_${transport}_${seed}`;
      return [false, true].map(resume => ({
        name: `responses-tool-${transport}-${resume ? 'resume' : 'start'}`,
        ws: transport.endsWith('ws'), route: 'responses', session: `${seed}-${transport}`, resume,
        toolRound: { id, fn, user, output, nested,
          update: inline('developer', `<command_sessions>running ${seed}</command_sessions>`) },
        body: { ...common, store: false, reasoning: { effort: 'high' },
          tools: [{ type: 'function', ...tool }], input: [user] },
      }));
    }),
  ];
  // Claude may retry a failed SSE turn with the same payload in blocking mode.
  const eager = turns[0];
  return [...turns, { ...eager, name: 'messages-blocking', body: { ...eager.body, stream: false } }];
}

function bindPredecessor(c, previous) {
  if (!c.resume) return c;
  if (c.toolRound) {
    const { id, output, update } = c.toolRound;
    assert.ok(previous?.id && previous.call?.call_id === id, 'missing tool predecessor');
    const result = { type: 'function_call_output', call_id: id, output };
    if (c.toolRound.nested && c.ws) {
      result.id = `fco_${id}`;
      result.output = [{ type: 'input_text', text: output }];
    }
    const delta = [result];
    // Keep nested results last: only trailing outputs look like legacy callbacks.
    if (!c.toolRound.nested) delta.push(update);
    // Exercise both recovery forms. Use the actual returned call, including delivery metadata.
    return { ...c, body: c.ws
      ? { ...c.body, input: [...c.body.input, ...previous.output, ...delta] }
      : { ...c.body, previous_response_id: previous.id, input: delta } };
  }
  assert.ok(previous?.id && previous.answer, 'missing predecessor proof');
  return { ...c, previous, body: { ...c.body, previous_response_id: previous.id } };
}

function checkWire({ body, visible, first, previous, toolRound, resume }, wire, modelId) {
  assert.equal(wire.model, modelId, 'provider model');
  assert.equal(wire.stream, true, 'upstream streaming');
  assert.equal(wire.reasoning_effort, 'high', 'high effort');
  const messages = wire.messages;
  if (toolRound) {
    const { user, id, fn, output, update } = toolRound;
    const start = messages.findIndex(m => m.role === 'user' && m.content === user.content);
    assert.ok(start >= 0, 'missing tool request');
    if (!resume) return;
    const [assistant, result, instruction] = messages.slice(start + 1);
    assert.equal(assistant?.role, 'assistant');
    assert.equal(assistant.tool_calls?.[0].id, id);
    assert.equal(assistant.tool_calls[0].function.name, fn.name);
    assert.equal(result?.role, 'tool');
    assert.equal(result.tool_call_id, id);
    assert.equal(result.content, output);
    if (toolRound.nested) return assert.equal(messages.length, start + 3, 'one terminal result');
    assert.equal(instruction?.role, 'system', 'resumed instruction role');
    assert.equal(instruction.content, update.content[0].text, 'resumed instruction position');
    assert.equal(messages.filter(m => m.content === instruction.content).length, 1);
    return;
  }
  if (first) {
    const transcript = messages.filter(m => m.role !== 'system').map(({ role, content }) => ({ role,
      content: Array.isArray(content) ? content.map(part => part.text).join('') : content }));
    const expected = previous ? [first, { role: 'assistant', content: previous.answer }, body.input[0]] : [first];
    assert.deepEqual(transcript, expected, 'exact incremental transcript');
    return;
  }
  const hasText = (role, text) => messages.some(m => m.role === role &&
    (typeof m.content === 'string' ? m.content.includes(text) : m.content?.some(p => p.text?.includes(text))));
  assert.ok(hasText('user', body.input?.[1].content[0].text ?? body.messages[0].content), 'user input');
  if (visible) {
    assert.deepEqual(wire.tools.map(t => t.function.name).sort(), [...visible].sort(), 'exact visible tools');
    return;
  }
  const call = body.input?.[3] ?? body.messages[1].tool_calls[0];
  const id = call.call_id ?? call.id;
  const index = messages.findIndex(m => m.role === 'assistant' && m.tool_calls?.some(t => t.id === id));
  assert.ok(index >= 0, 'assistant tool call');
  const assistant = messages[index];
  const fn = assistant.tool_calls.find(t => t.id === id).function;
  assert.equal(fn.name, 'probe', 'tool name');
  assert.deepEqual(JSON.parse(fn.arguments), JSON.parse((call.function ?? call).arguments), 'tool arguments');
  const result = messages[index + 1];
  assert.equal(result?.role, 'tool', 'adjacent tool result');
  assert.equal(result.tool_call_id, id, 'tool identity');
  assert.equal(result.content, body.input?.[4].output ?? body.messages[2].content, 'tool output');
  if (body.input) {
    assert.equal(assistant.reasoning_content, body.input[2].content[0].text, 'plaintext reasoning belongs to call');
    const prefix = body.input[0].content[0].text;
    const update = body.input[5].content[0].text;
    assert.ok(messages.slice(0, index).some(m => m.role === 'system' && m.content.includes(prefix)), 'developer policy');
    assert.equal(messages[index + 2]?.role, 'system', 'in-band instruction role');
    assert.equal(messages[index + 2].content, update, 'in-band instruction after tool result');
    assert.equal(messages.filter(m => JSON.stringify(m.content)?.includes(update)).length, 1, 'instruction duplicated');
  } else {
    const reason = body.messages[1].reasoning_content;
    assert.equal(assistant.reasoning_content, reason, 'explicit reasoning including empty');
    assert.ok(!reason || !hasText('assistant', reason), 'reasoning leaked into answer');
    assert.ok(hasText('assistant', body.messages[3].content) && hasText('user', body.messages[4].content), 'resume');
  }
}

function checkStream({ route }, events, expected) {
  assert.ok(!events.some(e => e.error || ['error', 'response.failed', 'response.incomplete', 'response.cancelled'].includes(e.type)), 'stream error');
  const of = type => events.filter(e => e.type === type);
  const terminal = type => {
    assert.equal(of(type).length, 1, 'unique terminal');
    assert.equal(events.at(-1).type, type, 'terminal order');
  };
  if (route === 'messages') {
    terminal('message_stop');
    assert.equal(events[0].type, 'message_start');
    assert.equal(of('message_delta').at(-1)?.delta.stop_reason, 'end_turn');
    assert.equal(of('content_block_delta').filter(e => e.delta.type === 'text_delta').map(e => e.delta.text).join(''), expected);
  } else if (route === 'chat/completions') {
    terminal('[DONE]');
    const choices = events.flatMap(e => e.choices ?? []);
    assert.deepEqual(choices.map(c => c.finish_reason).filter(Boolean), ['stop']);
    assert.equal(choices.map(c => c.delta?.content).join(''), expected);
  } else {
    terminal('response.completed');
    assert.equal(events[0].type, 'response.created');
    assert.equal(of('response.output_text.delta').map(e => e.delta).join(''), expected);
    const response = events.at(-1).response;
    assert.equal(response.status, 'completed');
    assert.equal(response.output.filter(i => i.type === 'message').flatMap(i => i.content)
      .filter(p => p.type === 'output_text').map(p => p.text).join(''), expected);
  }
}
function checkReply(c, reply, expected) {
  if (c.body.stream) return checkStream(c, reply, expected);
  assert.equal(c.route, 'messages');
  assert.equal(reply.type, 'message');
  assert.equal(reply.role, 'assistant');
  assert.equal(reply.stop_reason, 'end_turn');
  assert.equal(reply.content.filter(b => b.type === 'text').map(b => b.text).join(''), expected);
}
module.exports = { cases, checkWire, checkStream, checkReply, bindPredecessor };
