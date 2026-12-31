#!/usr/bin/env node
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { once } = require('node:events');
const { randomUUID } = require('node:crypto');
const { send } = require('../client-conversion-acceptance/run.cjs');
const { createOwnedGateway } = require('../native-recovery-acceptance/gateway-owner.cjs');
const { installProvider, createProviderInstance, createPublishedApplication } = require('../gateway-fixture/bootstrap');
const { matrix, b1Matrix, b2Matrix, aliasMatrix, collisionMatrix, tool, policy, checkWire, reply } = require('./oracle.cjs');

const models = { deepseek: 'deepseek-v4.1-flash-1214', openai: 'gpt-4.1', openai_compatible: 'matrix-chat' };
const token = code => `fixture-${code}-token`;

function respond(res, { wire, call, answer }) {
  const base = { id: `chatcmpl-${answer}`, model: wire.model, created: Math.floor(Date.now() / 1000) };
  const usage = { prompt_tokens: 12, completion_tokens: 8, total_tokens: 20 };
  const finish_reason = call ? 'tool_calls' : 'stop';
  const message = { role: 'assistant', content: call ? null : answer };
  if (call) message.tool_calls = [wire.stream ? { ...call, index: 0 } : call];
  if (!wire.stream) {
    res.writeHead(200, { 'content-type': 'application/json' });
    return res.end(JSON.stringify({ ...base, object: 'chat.completion', usage,
      choices: [{ index: 0, message, finish_reason }] }));
  }
  const chunk = (delta, finish = null) => `data: ${JSON.stringify({ ...base, object: 'chat.completion.chunk',
    choices: [{ index: 0, delta, finish_reason: finish }], ...(finish && { usage }) })}\n\n`;
  res.writeHead(200, { 'content-type': 'text/event-stream' });
  res.end(chunk(message) + chunk({}, finish_reason) + 'data: [DONE]\n\n');
}

// Echo the provider-facing name, not the client's expected name.
function aliasCall({ wire, trace, call }) {
  const name = wire.tool_choice?.function?.name;
  trace.choice = wire.tool_choice;
  trace.selectedSchema = wire.tools?.find(t => t.function.name === name)?.function.parameters;
  return { ...call, function: { ...call.function, name } };
}

async function mockServer(stats) {
  let active;
  const server = http.createServer(async (req, res) => {
    const slot = active;
    stats.requests++;
    try {
      assert.ok(slot && ++slot.trace.requests === 1 && slot.trace.kind !== 'duplicate' && req.method === 'POST');
      assert.ok(['/chat/completions', '/v1/chat/completions'].includes(req.url));
      assert.equal(req.headers.authorization, `Bearer ${token(slot.code)}`);
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      slot.wire = JSON.parse(Buffer.concat(chunks).toString());
      assert.equal(slot.wire.model, models[slot.code]);
      assert.equal(slot, active);
      if (slot.trace.kind === 'alias') slot.call = aliasCall(slot);
      respond(res, slot);
    } catch {
      stats.rejected++;
      res.writeHead(400).end();
    }
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    async exchange(slot, request, gateway) {
      active = slot;
      try {
        // send discards non-200 bodies; this probe needs the admission diagnostic.
        if (slot.trace.kind === 'collision') {
          return await fetch(`${gateway.base_url}/v1/${request.route}`, {
            method: 'POST', redirect: 'error', signal: AbortSignal.timeout(60000),
            headers: { authorization: gateway.authorization, 'session-id': request.session,
              'content-type': 'application/json', accept: 'application/json' },
            body: JSON.stringify(request.body),
          });
        }
        return await send(request, gateway);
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

// Keep the normal publication flow; only the draft PUT carries the historical item.
function historicalClient(client) {
  const expected = { enabled: true, value: [tool('T')] };
  return {
    read: client.read.bind(client),
    async write(url, method, body) {
      if (method !== 'PUT' || !url.endsWith('/orchestration/draft')) return client.write(url, method, body);
      const nodes = body.document.graph.nodes.filter(n => n.type === 'llm');
      assert.equal(nodes.length, 1);
      const config = nodes[0].config;
      assert.ok(!config.tools?.length && !config.compatibility?.tools?.length);
      config.llm_parameters ??= {};
      config.llm_parameters.items ??= {};
      config.llm_parameters.items.tools = structuredClone(expected);
      const result = await client.write(url, method, body);
      const saved = await client.read(url.slice(0, -'/draft'.length));
      const llm = saved.data.draft.document.graph.nodes.find(n => n.type === 'llm');
      assert.deepEqual(llm.config.llm_parameters?.items?.tools, expected, 'historical tools not retained in draft');
      return result;
    },
  };
}

async function exercise({ code, callback, stream, scenario, historical }, target, mock, row) {
  const session = randomUUID();
  const messages = [{ role: 'user', content: `policy-${session}` }];
  let run, task, receipt;
  async function turn(kind, name) {
    const trace = { kind, requests: 0 };
    row.turns.push(trace);
    const fields = policy(kind);
    if (historical && kind.endsWith('-only')) {
      assert.ok(task && receipt);
      trace.toolsOmitted = !Object.hasOwn(fields, 'tools');
      trace.requestedChoice = fields.tool_choice;
      assert.deepEqual(fields, { tool_choice: { type: 'function', function: { name: kind === 'force-c-only' ? 'C' : 'T' } } });
    }
    const seedForced = kind === 'same' && !task && scenario === 'remove';
    if (seedForced) fields.tool_choice = { type: 'function', function: { name: 'B' } };
    const mode = kind === 'alias' ? 'blue' : 'red';
    const call = name && { type: 'function', id: `call_${randomUUID()}`,
      function: { name, arguments: JSON.stringify({ mode }) } };
    const slot = { code, trace, call, answer: `ack-${randomUUID()}` };
    const request = { route: 'chat/completions', session, body: { model: target.model, stream, messages, ...fields } };
    if (kind === 'collision') {
      row.stage = 'collision';
      trace.requestedChoice = fields.tool_choice;
      trace.clientTools = fields.tools;
      const response = await mock.exchange(slot, request, target.gateway);
      trace.status = `HTTP ${response.status}`;
      const body = await response.json();
      assert.equal(trace.requests, 0, 'collision reached model');
      assert.ok([400, 409, 422].includes(response.status) && !body.choices, 'collision not rejected');
      const error = body.error;
      const detail = [error?.param, error?.code, error?.message].join(' ');
      assert.ok(typeof error?.message === 'string' && error.message.trim(), 'collision missing error');
      assert.ok(/tool[_ -]?choice/i.test(detail) ||
        (/tool/i.test(detail) && /ambiguous|conflict|collision|duplicate/i.test(detail)), 'collision missing tool diagnostic');
      trace.toolDiagnostic = true;
      return;
    }
    if (kind === 'force-c-only') {
      row.stage = 'admission';
      try {
        await mock.exchange(slot, request, target.gateway);
        trace.status = 'HTTP 200';
      } catch (error) {
        trace.status = error.stage?.match(/^HTTP \d+/)?.[0];
        if (!trace.status) throw error;
      }
      assert.equal(trace.requests, 0, 'unknown choice reached model');
      assert.ok(['HTTP 400', 'HTTP 409'].includes(trace.status), 'unknown choice not rejected');
      return;
    }
    row.stage = 'gateway';
    const data = await mock.exchange(slot, request, target.gateway);
    row.stage = 'outbound';
    assert.equal(trace.requests, 1, 'outbound count');
    const wire = slot.wire;
    if (seedForced) assert.deepEqual(wire.tool_choice, fields.tool_choice, 'seed choice');
    checkWire(kind, !!task, seedForced ? { tools: wire.tools } : wire, historical);
    trace.tools = (wire.tools ?? []).map(t => t.function.name);
    trace.choice = wire.tool_choice ?? '(absent)';
    if (receipt) {
      const outputs = wire.messages.filter(m => m.role === 'tool' && JSON.stringify(m.content).includes(receipt));
      assert.equal(outputs.length, 1, 'receipt');
      assert.ok(wire.messages.some(m => m.role === 'assistant' && m.tool_calls?.some(c => c.id === outputs[0].tool_call_id)), 'pair');
    }
    row.stage = 'reply';
    const result = reply(data, stream);
    if (!run) {
      assert.match(result.id, /^chatcmpl-[\da-f-]{36}$/);
      run = result.id;
    } else assert.equal(result.id, `${run}-${task}`, 'original run/task');
    if (!call) {
      assert.ok(!result.call && result.content === slot.answer);
      return { request, answer: slot.answer };
    }
    const delivered = result.call;
    assert.equal(delivered.type, 'function');
    assert.equal(delivered.function.name, name);
    assert.deepEqual(JSON.parse(delivered.function.arguments), { mode });
    const match = /^calltask_([a-f\d]{8})([a-f\d]{4})([a-f\d]{4})([a-f\d]{4})([a-f\d]{12})_(.+)$/.exec(delivered.id);
    assert.equal(match?.[6], call.id);
    if (historical) trace.delivered = name;
    task = match.slice(1, 6).join('-');
    receipt = `result-${randomUUID()}`;
    messages.push({ role: 'assistant', content: null, tool_calls: [delivered] },
      { role: 'tool', tool_call_id: delivered.id, content: receipt });
  }
  if (callback) await turn('same', 'B');
  // No message or session change between rejection and correction of the B receipt.
  if (scenario === 'collision') {
    await turn('collision');
    if (callback) await turn('force', 'C');
    row.stage = 'passed';
    return;
  }
  if (scenario === 'force-a-only' || scenario === 'force-t-only') await turn('force-c-only');
  const forced = { alias: 'T_run_0', force: 'C', 'force-a-only': 'A', 'force-t-only': 'T' }[scenario];
  let last = await turn(scenario, forced);
  // B2 stops at delivery of T on the original task, not a settlement or replay.
  if (historical) {
    row.stage = 'passed';
    return;
  }
  if (forced) last = await turn('clear');
  if (callback) {
    // Repeat exactly the completed delivery with no upstream slot available.
    row.stage = 'duplicate';
    const trace = { kind: 'duplicate', requests: 0 };
    row.turns.push(trace);
    try {
      const duplicate = await mock.exchange({ code, trace }, last.request, target.gateway);
      if (stream) {
        const starts = duplicate.filter(frame => {
          const delta = frame?.choices?.[0]?.delta;
          return delta?.role === 'assistant' && Object.keys(delta).length === 1;
        });
        assert.equal(starts.length, 1, 'replay start');
      }
      const replay = reply(duplicate, stream);
      assert.equal(replay.id, `${run}-${task}`);
      assert.ok(!replay.call && replay.content === last.answer, 'replay body');
      trace.status = 'replayed';
    } catch (error) {
      if (error.stage) trace.status = error.stage.match(/^HTTP \d+/)?.[0];
      if (!error.stage?.startsWith('HTTP 409 ')) throw error;
    }
    assert.equal(trace.requests, 0);
  }
  row.stage = 'passed';
}

async function main() {
  const b1 = process.env.CHAT_POLICY_B1 === '1';
  const b2 = process.env.CHAT_POLICY_B2 === '1';
  const collision = process.env.CHAT_POLICY_COLLISION === '1';
  const alias = process.env.CHAT_POLICY_ALIAS === '1';
  assert.ok([b1, b2, collision, alias].filter(Boolean).length <= 1, 'select one chat policy mode');
  const cases = alias ? aliasMatrix() : collision ? collisionMatrix() : b2 ? b2Matrix() : b1 ? b1Matrix() : matrix(process.env.CHAT_PROVIDER);
  const codes = [...new Set(cases.map(c => c.code))];
  const files = codes.map(code => {
    const key = `${code.toUpperCase()}_PACKAGE`;
    const file = process.env[key];
    if (!file || !path.isAbsolute(file) || !fs.statSync(file).isFile()) throw new Error(key);
    return file;
  });
  const output = alias ? process.env.CHAT_POLICY_ALIAS_DIR
    : collision ? process.env.CHAT_POLICY_COLLISION_DIR
    : b2 ? process.env.CHAT_POLICY_B2_DIR : b1 && process.env.CHAT_POLICY_B1_DIR;
  const parent = output ? path.resolve(output)
    : path.resolve(__dirname, '../../../../tmp/test-governance/chat-policy');
  fs.mkdirSync(parent, { recursive: true });
  const artifactRoot = fs.mkdtempSync(path.join(parent, 'gate-'));
  const stats = { expected: cases.length, requests: 0, rejected: 0, rows: {}, packages: {}, cleanup: {} };
  let mock, owner;
  const stop = () => { stats.interrupted = true; };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
  try {
    mock = await mockServer(stats);
    owner = await createOwnedGateway({ upstreamBaseUrl: mock.origin, artifactRoot,
      pluginPackage: files[0], additionalPluginPackages: files.slice(1),
      async bootstrapTargets(client, baseUrl, origin, secrets) {
        const targets = {};
        for (const [index, code] of codes.entries()) {
          const installation = await installProvider(client, files[index], code);
          stats.packages[code] = installation.package_sha256;
          secrets.push(token(code));
          const instance = await createProviderInstance(client, installation,
            code === 'openai_compatible' ? `${origin}/v1` : origin, models[code], 1, token(code));
          const model = `policy-${code.replaceAll('_', '-')}`;
          const app = await createPublishedApplication(b2 || collision || alias ? historicalClient(client) : client, instance, model, 1, secrets);
          targets[code] = { model, gateway: { base_url: baseUrl, authorization: `Bearer ${app.api_key}` } };
        }
        return targets;
      } });
    for (const c of cases) {
      if (stats.interrupted) break;
      const row = stats.rows[c.id] = { turns: [] };
      try { await exercise(c, owner.targets[c.code], mock, row); }
      catch (error) {
        if (error.code === 'ERR_ASSERTION' && !error.generatedMessage) row.check = error.message.split('\n')[0];
      }
    }
  } catch { stats.failure = 'startup'; }
  finally {
    for (const [name, resource] of Object.entries({ owner, mock })) {
      try { await resource?.close(); stats.cleanup[name] = !!resource; }
      catch { stats.cleanup[name] = false; }
    }
    process.off('SIGINT', stop);
    process.off('SIGTERM', stop);
    const passed = Object.values(stats.rows).filter(r => r.stage === 'passed').length;
    // Collision probes never leave the gateway; only B and its correction reach the mock.
    stats.expectedRequests = collision ? 2 * cases.filter(c => c.callback).length
      : cases.reduce((n, c) => n + 1 + Number(c.callback) + Number(b1 || c.scenario === 'force'), 0);
    stats.pass = passed === cases.length && !stats.failure && !stats.interrupted && !stats.rejected &&
      stats.cleanup.owner && stats.cleanup.mock && stats.requests === stats.expectedRequests;
    const summary = path.join(artifactRoot, 'summary.json');
    fs.writeFileSync(summary, JSON.stringify(stats, null, 2) + '\n');
    console.log(JSON.stringify({ summary, passed, expected: cases.length, pass: stats.pass }));
    if (!stats.pass) process.exitCode = 1;
  }
}
module.exports = { aliasCall, exercise, historicalClient };
if (require.main === module) main().catch(() => { console.error('Check CHAT_POLICY_B1/B2/COLLISION/ALIAS, CHAT_PROVIDER and absolute *_PACKAGE paths'); process.exitCode = 1; });
