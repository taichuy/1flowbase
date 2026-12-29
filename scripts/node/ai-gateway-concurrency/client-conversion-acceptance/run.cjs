#!/usr/bin/env node
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { randomUUID } = require('node:crypto');
const { once } = require('node:events');
const { decodeSseChunks } = require('../protocol-oracle/decoder');
const { collectGatewayFrames } = require('../workflow-contract/gateway-websocket');
const { createOwnedGateway } = require('../native-recovery-acceptance/gateway-owner.cjs');
const { cases, checkWire, checkReply, bindPredecessor } = require('./conversion.cjs');

function duration(value = '1800') {
  const ms = Number(value) * 1000;
  if (!Number.isSafeInteger(ms) || ms <= 0) throw new Error('Invalid duration seconds');
  return ms;
}

async function iterate(stats, ms, turn, now = () => performance.now(), interrupted = () => false) {
  Object.assign(stats, { cycles: 0, passed: 0, failed: 0, scenarios: {} });
  const start = now();
  do {
    let previous;
    for (const c of cases(randomUUID())) {
      if (interrupted()) throw new Error('Interrupted');
      const row = stats.scenarios[c.name] ??= { passed: 0, failed: 0 };
      try {
        const reply = await turn(bindPredecessor(c, previous));
        if (c.session) previous = reply;
        row.passed++;
        stats.passed++;
      } catch (error) {
        row.failed++;
        stats.failed++;
        row.firstFailure ??= error.stage ?? 'request';
      }
    }
    stats.cycles++;
    stats.elapsedMs = Math.floor(now() - start);
  } while (stats.elapsedMs < ms);
}

async function startMock(stats) {
  let active;
  stats.upstream = { requests: 0, rejected: 0 };
  const server = http.createServer(async (req, res) => {
    const slot = active;
    stats.upstream.requests++;
    try {
      if (!slot || ++slot.count !== 1 || req.method !== 'POST' ||
          !['/chat/completions', '/v1/chat/completions'].includes(req.url) ||
          req.headers.authorization !== 'Bearer fixture-deepseek-token') throw new Error('Unexpected upstream');
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      slot.wire = JSON.parse(Buffer.concat(chunks).toString());
      const chunk = (delta, finish_reason = null) => `data: ${JSON.stringify({
        id: `chatcmpl-${slot.answer}`, object: 'chat.completion.chunk', created: Math.floor(Date.now() / 1000),
        model: slot.wire.model, choices: [{ index: 0, delta, finish_reason }],
        ...(finish_reason && { usage: { prompt_tokens: 20, completion_tokens: 10, total_tokens: 30 } }),
      })}\n\n`;
      res.writeHead(200, { 'content-type': 'text/event-stream' });
      if (slot.call) {
        res.write(chunk({ role: 'assistant', tool_calls: [{ index: 0, type: 'function',
          id: slot.call.id, function: slot.call.fn }] }));
        res.end(chunk({}, 'tool_calls') + 'data: [DONE]\n\n');
        return;
      }
      res.write(chunk({ role: 'assistant', content: slot.answer.slice(0, 4) }));
      res.end(chunk({ content: slot.answer.slice(4) }) + chunk({}, 'stop') + 'data: [DONE]\n\n');
    } catch {
      stats.upstream.rejected++;
      res.writeHead(400).end();
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return {
    baseUrl: `http://127.0.0.1:${server.address().port}`,
    async turn(c, gateway, model) {
      active = { count: 0, call: !c.resume && c.toolRound, answer: `ack-${randomUUID()}` };
      let stage = 'gateway transport';
      try {
        const events = await send(c, gateway);
        stage = 'upstream count';
        if (active.count !== 1 || !active.wire) throw new Error(stage);
        stage = 'provider projection';
        checkWire(c, active.wire, model);
        stage = 'client response';
        checkReply(c, events, active.call ? '' : active.answer);
        if (active.call) {
          const { id, output } = events.at(-1).response;
          const calls = output.filter(item => item.type === 'function_call');
          if (calls.length !== 1 || calls[0].call_id !== active.call.id) throw new Error('tool identity');
          return { id, output, call: calls[0] };
        }
        if (c.session) return { id: events.at(-1).response.id, answer: active.answer };
      } catch (error) {
        // Never persist headers, response bodies, service errors or session credentials.
        if (error.stage) stage = error.stage;
        if (error.code === 'ERR_ASSERTION' && !error.generatedMessage) {
          stage += `: ${error.message.split('\n')[0].slice(0, 100)}`;
        }
        throw Object.assign(new Error(stage), { stage });
      } finally { active = undefined; }
    },
    async close() {
      const closed = once(server, 'close');
      server.close();
      server.closeAllConnections();
      await closed;
    },
  };
}

// HTTP retries reuse the same fixture; transport-only flags are not WS event fields.
function websocketCreate({ stream, background, ...request }) {
  return { ...request, type: 'response.create' };
}

async function send({ route, body, ws, session }, gateway) {
  const headers = { authorization: gateway.authorization, 'session-id': session ?? randomUUID() };
  if (ws) {
    const frames = await collectGatewayFrames({ url: gateway.websocket_url,
      connect_headers: { ...headers, 'openai-beta': 'responses_websockets=2026-02-06' } }, randomUUID(), {
      timeoutMs: 60000, probe: { payload: JSON.stringify(websocketCreate(body)) },
    });
    return frames.map(frame => JSON.parse(Buffer.concat(frame).toString()));
  }
  if (route === 'messages') {
    headers['anthropic-version'] = '2023-06-01';
    headers['x-api-key'] = gateway.authorization.slice('Bearer '.length);
    delete headers.authorization;
  }
  const res = await fetch(`${gateway.base_url}/v1/${route}`, {
    method: 'POST', redirect: 'error', signal: AbortSignal.timeout(60000),
    headers: { ...headers, 'content-type': 'application/json', accept: body.stream ? 'text/event-stream' : 'application/json' },
    body: JSON.stringify(body),
  });
  if (!body.stream) {
    if (res.status === 200 && /^application\/json\b/i.test(res.headers.get('content-type'))) return res.json();
    await res.body?.cancel();
    throw Object.assign(new Error('Expected JSON'), { stage: `HTTP ${res.status} not JSON` });
  }
  if (res.status !== 200 || !/^text\/event-stream\b/i.test(res.headers.get('content-type'))) {
    await res.body?.cancel();
    throw Object.assign(new Error('Expected SSE'), { stage: `HTTP ${res.status} not SSE` });
  }
  const chunks = [];
  for await (const chunk of res.body) chunks.push(chunk);
  return decodeSseChunks(chunks).map(record => record.done ? { type: '[DONE]' } : record.data);
}

function passed(stats) {
  return !stats.failure && !stats.interrupted && stats.cleanup.owner === true && stats.cleanup.mock === true &&
    stats.cycles > 0 && stats.elapsedMs >= stats.durationMs && stats.failed === 0 &&
    cases('check').every(c => stats.scenarios[c.name]?.passed === stats.cycles) &&
    stats.upstream.rejected === 0 && stats.upstream.requests === stats.passed;
}

async function run() {
  const root = path.resolve(__dirname, '../../../..');
  const parent = path.resolve(process.env.NRA_ARTIFACT_DIR || path.join(root, 'tmp/test-governance/client-conversion'));
  fs.mkdirSync(parent, { recursive: true });
  const artifactRoot = fs.mkdtempSync(path.join(parent, 'gate-'));
  const deepseekModel = process.env.DEEPSEEK_MODEL || 'deepseek-v4.1-flash-1214';
  const stats = { pass: false, deepseekModel, alias: 'deepseek-4.1f', cleanup: {} };
  let mock, owner, interrupted = false, stage = 'configuration';
  const stop = () => { interrupted = true; };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
  try {
    stats.durationMs = duration(process.env.GATE_DURATION_SECONDS);
    const pluginPackage = path.resolve(process.env.NRA_PLUGIN_PACKAGE ||
      path.join(root, 'api/plugins/packages/deepseek/deepseek@0.1.40.1flowbasepkg'));
    fs.accessSync(pluginPackage, fs.constants.R_OK);
    stage = 'mock startup';
    mock = await startMock(stats);
    stage = 'owned gateway startup';
    owner = await createOwnedGateway({ upstreamBaseUrl: mock.baseUrl, artifactRoot,
      upstreamApiKey: 'fixture-deepseek-token', pluginPackage, deepseekModel });
    stage = 'cycles';
    await iterate(stats, stats.durationMs, c => mock.turn(c, owner.target.gateway, deepseekModel),
      undefined, () => interrupted);
  } catch { stats.failure = stage; }
  finally {
    for (const [name, resource] of Object.entries({ owner, mock })) {
      if (!resource) continue;
      try { await resource.close(); stats.cleanup[name] = true; }
      catch { stats.cleanup[name] = false; }
    }
    process.off('SIGINT', stop);
    process.off('SIGTERM', stop);
    stats.interrupted = interrupted;
    stats.pass = passed(stats);
    const summary = path.join(artifactRoot, 'summary.json');
    fs.writeFileSync(summary, JSON.stringify(stats, null, 2) + '\n');
    console.log(JSON.stringify({ summary, ...stats }));
    if (!stats.pass) process.exitCode = 1;
  }
}
if (require.main === module) run().catch(() => { console.error('Gate infrastructure failed'); process.exitCode = 1; });
module.exports = { duration, iterate, passed, send, websocketCreate };
