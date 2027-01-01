'use strict';

const http = require('node:http');
const { once } = require('node:events');
const { acceptWebSocket, createFrameReader, sendClose, sendJson } = require('../mock-upstream/websocket');
const { model } = require('./oracle');

function respond(socket, run, request) {
  const nth = run.attempts.push(request);
  const reply = () => sendResponse(socket, run, nth);
  if (nth === 3 && run.parallel) run.onRetry(reply);
  else reply();
}

function sendResponse(socket, run, nth) {
  const id = 'resp_' + run.id + '_' + nth;
  let sequence = 0;
  const emit = (type, fields) => sendJson(socket, { type, ...fields, sequence_number: sequence++ });
  const fault = () => {
    run.faults++;
    if (run.idle) {
      sendClose(socket, 1000, 'websocket idle timeout');
    } else if (run.stale) {
      sendClose(socket, 1008, 'upstream continuation connection is unavailable; please restart the conversation');
    } else {
      sendClose(socket, 1011, 'upstream websocket proxy failed');
    }
  };
  if ((nth === 2 && !run.committed) || ((run.double || run.repeatFailure) && nth === 3)
    || (run.exhausted && nth === 4)) return fault();

  const tool = nth === 1 || (run.nextTool && nth === 3);
  const toolId = nth === 1 ? run.id : 'next';
  const item = tool
    ? { type: 'function_call', id: 'fc_' + toolId, call_id: 'call_' + toolId, name: 'fixture',
      arguments: '{}', status: 'completed' }
    : { type: 'message', id: 'msg_' + run.id, role: 'assistant', status: 'completed',
      content: [{ type: 'output_text', text: 'OK' }] };
  const index = { output_index: 0, item_id: item.id };
  emit('response.created', { response: { id, status: 'in_progress', output: [] } });
  emit('response.output_item.added', { output_index: 0,
    item: tool ? { ...item, arguments: '' } : { ...item, status: 'in_progress', content: [] } });
  if (tool) {
    emit('response.function_call_arguments.delta', { ...index, delta: '{}' });
    emit('response.function_call_arguments.done', { ...index, arguments: '{}' });
  } else if (nth === 2 || (run.partial && nth === 3)) {
    // The downstream client releases this barrier only after it sees the committed delta.
    run.afterDelta = fault;
    emit('response.output_text.delta', { ...index, content_index: 0, delta: 'VISIBLE' });
    return;
  } else {
    emit('response.output_text.delta', { ...index, content_index: 0, delta: 'OK' });
    emit('response.output_text.done', { ...index, content_index: 0, text: 'OK' });
  }
  emit('response.output_item.done', { output_index: 0, item });
  emit('response.completed', { response: { id, status: 'completed', model, output: [item],
    usage: { input_tokens: 10, output_tokens: 10, total_tokens: 20 } } });
}

async function startMock() {
  const sockets = new Set();
  let run;
  const server = http.createServer((req, res) => {
    if (run && req.method === 'POST') run.http++;
    res.writeHead(400).end();
  });
  server.on('upgrade', (req, socket, head) => {
    if (!acceptWebSocket(req, socket)) return;
    sockets.add(socket);
    createFrameReader(socket, (raw) => {
      try {
        const request = JSON.parse(raw);
        if (request.type === 'response.create') respond(socket, run, request);
      } catch (error) {
        if (run) run.error = error;
        socket.destroy();
      }
    }, () => { sockets.delete(socket); socket.destroy(); });
    if (head.length) socket.unshift(head);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return {
    origin: 'http://127.0.0.1:' + server.address().port,
    begin(row) {
      run = { ...row, attempts: [], faults: 0, http: 0 };
      return run;
    },
    async close() {
      for (const socket of sockets) socket.destroy();
      server.close();
      server.closeAllConnections();
      await once(server, 'close');
    },
  };
}

module.exports = { startMock };
