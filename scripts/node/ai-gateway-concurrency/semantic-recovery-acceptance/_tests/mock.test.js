'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { once } = require('node:events');
const { startMock } = require('../mock');

test('loopback emits one 1011 before output, accepts replay on a new connection', { timeout: 5000 }, async (t) => {
  const mock = await startMock();
  t.after(() => mock.close());
  const run = mock.begin({ id: 'test' });
  async function connect() {
    const ws = new WebSocket(mock.origin.replace('http:', 'ws:') + '/v1/responses');
    await once(ws, 'open');
    return ws;
  }
  const socket = await connect();
  const request = JSON.stringify({ type: 'response.create' });
  const seed = [];
  socket.addEventListener('message', ({ data }) => {
    const event = JSON.parse(data);
    seed.push(event);
    if (event.type === 'response.completed') socket.send(request);
  });
  socket.send(request);
  const [closed] = await once(socket, 'close');
  assert.equal(closed.code, 1011);
  assert.equal(seed.at(-1).response.output[0].type, 'function_call');
  const retry = await connect();
  const answer = [];
  retry.addEventListener('message', ({ data }) => {
    const event = JSON.parse(data);
    answer.push(event);
    if (event.type === 'response.completed') retry.close();
  });
  retry.send(request);
  await once(retry, 'close');
  assert.equal(answer.at(-1).response.output[0].content[0].text, 'OK');
  assert.equal(run.faults, 1);
  assert.equal(run.attempts.length, 3);
});
