'use strict';

function frame(value) {
  const event = value.type ? `event: ${value.type}\n` : '';
  return `${event}data: ${JSON.stringify(value)}\n\n`;
}

function responses({ responseId: id, model, reply }) {
  const response = { id, object: 'response', model, status: 'in_progress', output: [] };
  const item = { id: `msg_${id}`, type: 'message', role: 'assistant', status: 'in_progress', content: [] };
  const part = { type: 'output_text', text: '', annotations: [] };
  const position = { output_index: 0, content_index: 0, item_id: item.id };
  const finalPart = { ...part, text: reply };
  const finalItem = { ...item, status: 'completed', content: [finalPart] };
  const usage = { input_tokens: 1, output_tokens: 1, total_tokens: 2 };
  return [
    { type: 'response.created', response },
    { type: 'response.output_item.added', output_index: 0, item },
    { type: 'response.content_part.added', ...position, part },
    { type: 'response.output_text.delta', ...position, delta: reply },
    { type: 'response.output_text.done', ...position, text: reply },
    { type: 'response.content_part.done', ...position, part: finalPart },
    { type: 'response.output_item.done', output_index: 0, item: finalItem },
    { type: 'response.completed', response: { ...response, status: 'completed', output: [finalItem], usage } },
  ].map((event, sequence_number) => frame({ ...event, sequence_number })).join('');
}

function chat({ responseId: id, model, reply }) {
  const chunk = { id, model, object: 'chat.completion.chunk', created: 0 };
  const usage = { prompt_tokens: 1, completion_tokens: 1, total_tokens: 2 };
  return frame({ ...chunk, choices: [{ index: 0, delta: { role: 'assistant', content: reply }, finish_reason: null }] })
    + frame({ ...chunk, choices: [{ index: 0, delta: {}, finish_reason: 'stop' }], usage })
    + 'data: [DONE]\n\n';
}

function anthropic({ responseId: id, model, reply }) {
  const message = {
    id, type: 'message', role: 'assistant', model, content: [], stop_reason: null, stop_sequence: null,
    usage: { input_tokens: 1, output_tokens: 0 },
  };
  return [
    { type: 'message_start', message },
    { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } },
    { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: reply } },
    { type: 'content_block_stop', index: 0 },
    { type: 'message_delta', delta: { stop_reason: 'end_turn', stop_sequence: null }, usage: { output_tokens: 1 } },
    { type: 'message_stop' },
  ].map(frame).join('');
}

function gemini({ responseId, model, reply }) {
  return frame({
    responseId, modelVersion: model,
    candidates: [{ index: 0, content: { role: 'model', parts: [{ text: reply }] }, finishReason: 'STOP' }],
    usageMetadata: { promptTokenCount: 1, candidatesTokenCount: 1, totalTokenCount: 2 },
  });
}

module.exports = { responses, chat, anthropic, gemini };
