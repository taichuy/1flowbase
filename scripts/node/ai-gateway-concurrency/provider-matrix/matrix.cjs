'use strict';
const { randomUUID } = require('node:crypto');
const versions = {
  openai: '0.2.86', 'chatgpt-codex': '0.1.9', deepseek: '0.1.40', openai_compatible: '0.3.56',
  aliyun_bailian: '0.1.23', anthropic: '0.1.58', gemini: '0.1.30',
};
const cells = Object.keys(versions).flatMap(code =>
  ['messages', 'chat/completions', 'responses', 'ws'].map(lane => ({
    code, name: `${code}:${lane}`, ws: lane === 'ws', route: lane === 'ws' ? 'responses' : lane,
    native: ['openai', 'chatgpt-codex'].includes(code) && ['responses', 'ws'].includes(lane),
  })));

function scenario(cell, model, session, step, first) {
  const { route, code, native } = cell;
  const user = { role: 'user', content: `ticket-${session}` };
  const next = { role: 'user', content: `verify-${session}` };
  const answer = { role: 'assistant', content: first?.reply };
  const body = { model, stream: true };
  const c = { ...cell, body, session, reply: `ack-${randomUUID()}`, responseId: `resp_${randomUUID()}` };
  if (route === 'messages') body.max_tokens = 512;
  if (native && step !== 2) body.store = true;
  const field = route === 'responses' ? 'input' : 'messages';
  if (step === 0) {
    c.expected = [user];
    body[field] = [user];
  } else if (step === 1) {
    c.expected = native ? [next] : [user, answer, next];
    if (route === 'responses') {
      if (!first.publicId) throw new Error('Missing previous response');
      body.previous_response_id = first.publicId;
      body.input = [next];
      if (native) c.previousId = first.responseId;
    } else body.messages = [user, answer, next];
  } else {
    // Full context from a client re-building history, without an upstream cursor.
    c.session = randomUUID();
    const tool = { id: `call_${session}`, name: 'lookup', output: `ok-${session}` };
    c.tool = tool;
    c.expected = [user, answer, next];
    const fn = { name: tool.name, arguments: '{}' };
    if (route === 'messages') {
      body.messages = [user, { role: 'assistant', content: [{ type: 'text', text: answer.content },
        { type: 'tool_use', id: tool.id, name: tool.name, input: {} }] },
      { role: 'user', content: [{ type: 'tool_result', tool_use_id: tool.id, content: tool.output },
        { type: 'text', text: next.content }] }];
    } else if (route === 'chat/completions') {
      const agent = { ...answer, tool_calls: [{ type: 'function', id: tool.id, function: fn }] };
      if (['deepseek', 'openai_compatible'].includes(code)) agent.reasoning_content = c.reasoning = '';
      body.messages = [user, agent, { role: 'tool', tool_call_id: tool.id, content: tool.output }, next];
    } else {
      body.input = [{ ...user, id: `msg_${session}`, type: 'message' }, answer,
        { type: 'function_call', call_id: tool.id, id: `fc_${session}`, ...fn },
        { type: 'function_call_output', id: `fco_${session}`, call_id: tool.id, output: tool.output }, next];
      // Only target protocols with in-band instruction roles can preserve this event.
      if (native || ['deepseek', 'openai_compatible', 'aliyun_bailian'].includes(code)) {
        c.instruction = `<command_sessions>running ${session}</command_sessions>`;
        body.input.splice(-1, 0, { type: 'message', role: 'developer',
          content: [{ type: 'input_text', text: c.instruction }] });
      }
    }
  }
  return c;
}

function passed(s) {
  return !s.interrupted && !s.failure && s.disposed && s.durable && s.cycles > 0 && s.elapsedMs >= s.durationMs &&
    s.socketTurns === 6 * s.cycles && s.authorized === 1 && s.rejected === 0 && s.upstream === s.completed && s.completed === 3 * cells.length * s.cycles &&
    cells.every(c => s.cells[c.name] === 3 * s.cycles);
}
module.exports = { cells, scenario, versions, passed };
