'use strict';
// Fault injection is confined to the task-owned loopback gateway. The DB role,
// model, application and package belong to this invocation, never to dev.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { once } = require('node:events');
const { execFileSync } = require('node:child_process');
const { randomUUID } = require('node:crypto');
const { createOwnedGateway } = require('../native-recovery-acceptance/gateway-owner.cjs');
const { installProvider, createProviderInstance, createPublishedApplication } = require('../gateway-fixture/bootstrap');
const { decodeSseChunks } = require('../protocol-oracle/decoder');

const models = { deepseek: 'deepseek-v4.1-flash-1214', openai: 'gpt-4.1', openai_compatible: 'matrix-chat' };
const plans = { off: [false, 2], zero: [true, 0], two: [true, 2] };
const faults = [503, 401, 429, 'disconnect', 'partial', 'sse503', 'cancel', 'empty', 'recover', 'ok'];
const files = Object.keys(models).map(code => process.env[`${code.toUpperCase()}_PACKAGE`]);

async function bootstrapTargets(client, base, origin, secrets) {
  const targets = {};
  for (const [i, code] of Object.keys(models).entries()) {
    const installation = await installProvider(client, files[i], code);
    const key = `fixture-${randomUUID()}`;
    secrets.push(key);
    const provider = await createProviderInstance(client, installation,
      code === 'openai_compatible' ? `${origin}/v1` : origin, models[code], 1, key);
    for (const [plan, [enabled, max]] of Object.entries(plans)) {
      const local = { read: client.read.bind(client), write(route, method, obj) {
        const node = obj.document?.graph?.nodes.find(n => n.type === 'llm');
        if (node) Object.assign(node.config, { retry_enabled: enabled, max_retries: max, retry_interval_ms: 1 });
        return client.write(route, method, obj);
      } };
      const model = `fixture-${code}-${plan}`;
      const app = await createPublishedApplication(local, provider, model, 1, secrets);
      const { data } = await client.read(`/api/console/applications/${app.application_id}/orchestration`);
      const config = data.draft.document.graph.nodes.find(n => n.type === 'llm').config;
      assert.deepEqual([config.retry_enabled, config.max_retries], plans[plan]);
      targets[model] = { base, code, plan, app, key };
    }
  }
  return targets;
}

function facts(db) {
  assert.match(db, /^qadb[a-f0-9]{16}$/);
  const sql = `select json_build_object('id', f.id, 'runs', (select count(*) from flow_runs), 'status', f.status,
    'afterToken', runtime_original_json(f.error_payload,f.raw_json_payloads,'error_payload')::jsonb->'failed_after_first_token',
    'nodes', (select count(*) from node_runs where flow_run_id=f.id and node_type='llm'),
    'attempts', (select jsonb_path_query_array(metrics_payload::jsonb,'$.**.total_attempts_charged')
                 from node_run_records where flow_run_id=f.id and node_type='llm'),
    'terminalReceipt', (select jsonb_path_exists(metrics_payload::jsonb,'$.**.commit_level ? (@ == "terminal")')
                        from node_run_records where flow_run_id=f.id and node_type='llm'),
    'usage', (select count(*) from runtime_usage_ledger where flow_run_id=f.id),
    'cost', (select count(*) from runtime_cost_ledger where flow_run_id=f.id),
    'billed', (select count(*) from billing_sessions where flow_run_id=f.id and settled_credit_ledger_id is not null),
    'tools', (select count(*) from capability_invocations where flow_run_id=f.id))
    from flow_runs f order by id desc limit 1`;
  return JSON.parse(execFileSync('docker', ['exec', 'docker-db-1', 'psql', '-X', '-U', 'postgres', '-d', db,
    '-At', '-v', 'ON_ERROR_STOP=1', '-c', sql], { encoding: 'utf8', timeout: 10000 }));
}

function upstream(res, row, fault = row.fault) {
  const n = row.sends;
  if (fault === 'recover') fault = n === 1 ? 503 : 'ok';
  if (fault === 'disconnect') return res.destroy();
  if (Number.isInteger(fault)) {
    res.writeHead(fault, { 'content-type': 'application/json' });
    return res.end(JSON.stringify({ error: { message: 'fixture-rejection', type: 'upstream_error' } }));
  }
  const chunk = (delta, finish_reason) => `data: ${JSON.stringify({ id: 'chatcmpl-fixture', object: 'chat.completion.chunk',
    model: models[row.code], created: 1700000000, choices: [{ index: 0, delta, finish_reason }],
    ...(finish_reason && { usage: { prompt_tokens: 2, completion_tokens: 1, total_tokens: 3 } }) })}\n\n`;
  res.writeHead(200, { 'content-type': 'text/event-stream' });
  if (fault === 'empty' && n === 1) return res.end(chunk(undefined, 'stop') + 'data: [DONE]\n\n');
  res.write(chunk({ role: 'assistant', content: 'VISIBLE' }, null));
  if (fault === 'sse503') {
    const error = { message: 'fixture-rejection', code: 503, type: 'server_error', status_code: 503 };
    return res.end(`data: ${JSON.stringify({ error })}\n\n`);
  }
  if (fault === 'partial') return setTimeout(() => res.destroy(), 300);
  res.end(chunk({}, 'stop') + 'data: [DONE]\n\n');
}

// Cancel only after the upstream has received the request. A late rejection
// must not convert a cancelled run into a retry or a successful terminal.
async function cancelActiveRun({ row, app, base }, databaseName, runNumber) {
  const { id, status, runs } = facts(databaseName);
  row.before = status;
  if (runs !== runNumber || row.sends !== 1) return;
  const url = `${base}/api/agent/v1/runs/${id}`;
  const options = { headers: { authorization: `Bearer ${app.api_key}` },
    signal: AbortSignal.timeout(5000), redirect: 'error' };
  const cancel = await fetch(`${url}/cancel`, { ...options, method: 'POST' });
  row.cancel = cancel.status;
  row.cancelState = (await cancel.json())?.data?.status;
  const read = await fetch(url, options);
  row.read = read.status;
  row.readState = (await read.json())?.data?.status;
}

async function main() {
  const dir = path.resolve(process.env.NRA_ARTIFACT_DIR || 'tmp/test-governance/chat-policy');
  fs.mkdirSync(dir, { recursive: true });
  const root = fs.mkdtempSync(path.join(dir, 'retry-'));
  const report = { rows: [], unexpected: 0 };
  let active, owner;
  const server = http.createServer(async (req, res) => {
    const target = active;
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    if (!target || target !== active || req.headers.authorization !== `Bearer ${target.key}` ||
        JSON.parse(Buffer.concat(chunks)).model !== models[target.row.code]) {
      report.unexpected++;
      return res.writeHead(400).end();
    }
    target.row.sends++;
    if (target.row.fault === 'cancel') {
      try { await cancelActiveRun(target, owner.databaseName, report.rows.length); }
      catch (error) { target.row.cancelException = error.name; }
      return upstream(res, target.row, 503);
    }
    upstream(res, target.row);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  try {
    owner = await createOwnedGateway({ upstreamBaseUrl: `http://127.0.0.1:${server.address().port}`,
      artifactRoot: root, pluginPackage: files[0], additionalPluginPackages: files.slice(1), bootstrapTargets });
    for (const { code, plan, app, base, key } of Object.values(owner.targets)) {
      const session = randomUUID();
      for (const fault of faults) {
        const row = { code, plan, fault, sends: 0 };
        report.rows.push(row);
        active = { row, key, app, base };
        const res = await fetch(`${base}/v1/chat/completions`, { method: 'POST', redirect: 'error',
          headers: { authorization: `Bearer ${app.api_key}`, 'content-type': 'application/json', 'session-id': session },
          body: JSON.stringify({ model: app.model, stream: true, messages: [{ role: 'user', content: `probe ${fault}` }] }),
          signal: AbortSignal.timeout(30000) });
        const events = decodeSseChunks([new Uint8Array(await res.arrayBuffer())]).map(x => x.data).filter(Boolean);
        row.errors = events.filter(e => e.error).length;
        row.output = events.map(e => e.choices?.[0]?.delta?.content ?? '').join('');
        row.stops = events.filter(e => e.choices?.[0]?.finish_reason === 'stop').length;
        active = null;
        row.db = facts(owner.databaseName);
        delete row.db.id;
        if (fault === 'cancel') {
          row.pass = row.before === 'running' && row.cancel === 200 && row.cancelState === 'cancelled' &&
            row.read === 200 && row.readState === 'cancelled' && row.db.status === 'cancelled' &&
            row.db.runs === report.rows.length && row.sends === 1 && row.db.billed === 0 && row.db.tools === 0 &&
            row.stops === 0 && row.errors === 1 && !row.output;
          continue;
        }
        // The pinned OpenAI package reports a typed terminal even for an
        // empty Stop. That stronger commit barrier predates node correction.
        const terminal = fault === 'empty' && code === 'openai';
        const corrected = ((fault === 'empty' && !terminal) || fault === 'recover') && plan === 'two';
        const success = fault === 'ok' || corrected;
        const expected = plan !== 'two' ? 1 : fault === 503 ? 3 : corrected ? 2 : 1;
        const partial = fault === 'partial' || fault === 'sse503';
        row.pass = res.ok && row.db.runs === report.rows.length && row.db.nodes === 1 &&
          row.db.status === (success ? 'succeeded' : 'failed') && row.db.billed === 0 && row.db.tools === 0 &&
          (fault !== 'empty' || row.db.terminalReceipt === terminal) &&
          row.sends === expected && row.db.usage === expected && row.db.cost === expected &&
          row.db.attempts?.length === expected && row.db.attempts.every((n, i) => n === i + 1) &&
          (!partial || row.db.afterToken === true) && row.output === (success || partial ? 'VISIBLE' : '') &&
          row.errors === Number(!success) && row.stops === Number(success);
      }
    }
  } finally {
    try { await owner?.close(); report.closed = !!owner; } finally { server.close(); }
    report.pass = report.closed && !report.unexpected && report.rows.length ===
      Object.keys(models).length * Object.keys(plans).length * faults.length && report.rows.every(r => r.pass);
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify(report, null, 2));
    console.log(JSON.stringify({ root, pass: report.pass, passed: report.rows.filter(r => r.pass).length }));
    if (!report.pass) process.exitCode = 1;
  }
}
main().catch(e => { console.error(e.name, e.code); process.exitCode = 1; });
