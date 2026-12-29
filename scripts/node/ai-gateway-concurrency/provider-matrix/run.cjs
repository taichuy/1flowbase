#!/usr/bin/env node
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { execFileSync } = require('node:child_process');
const { randomUUID, createHash } = require('node:crypto');
const { once } = require('node:events');
const { setTimeout: delay } = require('node:timers/promises');
const { createMatrix } = require('./bootstrap.cjs');
const { cells, scenario, versions, passed } = require('./matrix.cjs');
const { acceptWebSocket, createFrameReader, sendJson, sendClose } = require('../mock-upstream/websocket');
const { decodeSseChunks } = require('../protocol-oracle/decoder');
const { serveWire } = require('./wire.cjs');
const { duration, send } = require('../client-conversion-acceptance/run.cjs');
const { checkReply } = require('../client-conversion-acceptance/conversion.cjs');

function packagesFor(root) {
  return Object.fromEntries(Object.entries(versions).map(([code, version]) => {
    const file = process.env[`MATRIX_${code.replaceAll('-', '_').toUpperCase()}`] ||
      path.join(root, 'api/plugins/packages', code, `${code}@${version}.1flowbasepkg`);
    fs.accessSync(file, fs.constants.R_OK);
    return [code, path.resolve(file)];
  }));
}

async function mockUpstream(stats) {
  let active;
  const server = http.createServer(async (req, res) => {
    const slot = active;
    try {
      const bytes = [];
      for await (const chunk of req) bytes.push(chunk);
      const body = Buffer.concat(bytes);
      if (!slot && req.method === 'POST' && req.url === '/oauth/token') {
        const params = new URLSearchParams(body.toString());
        if (++stats.authorized !== 1 || params.get('code') !== 'fixture-codex-code' ||
            params.get('grant_type') !== 'authorization_code' || !params.get('code_verifier')) throw Error();
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ access_token: 'fixture-chatgpt-codex-token', expires_in: 86400 }));
        return;
      }
      stats.upstream++;
      if (!slot || slot.native && slot.ws || ++slot.count !== 1) throw Error();
      const key = `fixture-${slot.code}-token`;
      if (req.headers.authorization !== `Bearer ${key}` && req.headers['x-api-key'] !== key &&
          req.headers['x-goog-api-key'] !== key) throw Error();
      const wire = serveWire({ ...slot, body, headers: req.headers, method: req.method, url: req.url });
      slot.valid = true;
      res.writeHead(wire.status, wire.headers);
      res.end(wire.body);
    } catch (e) {
      stats.rejected++;
      if (slot) slot.failure ??= e.code === 'ERR_ASSERTION' ? e.message : 'unexpected upstream';
      res.writeHead(400, { 'content-type': 'application/json' });
      res.end('{"error":{"message":"invalid matrix request"}}');
    }
  });
  const sockets = new Set();
  server.on('upgrade', (req, socket, head) => {
    if (!acceptWebSocket(req, socket)) return;
    sockets.add(socket);
    socket.once('close', () => sockets.delete(socket));
    createFrameReader(socket, raw => {
      const slot = active;
      try {
        const body = JSON.parse(raw);
        if (body.type === 'response.processed') return;
        stats.upstream++;
        if (!slot?.native || !slot.ws || ++slot.count !== 1 ||
            req.headers.authorization !== `Bearer fixture-${slot.code}-token`) throw Error();
        const wire = serveWire({ ...slot, body, method: req.method, headers: req.headers, url: req.url });
        for (const record of decodeSseChunks([Buffer.from(wire.body)])) sendJson(socket, record.data);
        slot.valid = true;
        stats.socketTurns++;
      } catch (e) {
        stats.rejected++;
        if (slot) slot.failure ??= e.code === 'ERR_ASSERTION' ? e.message : 'unexpected websocket';
        sendClose(socket, 1008, 'invalid matrix request');
      }
    }, () => {});
    if (head.length) socket.unshift(head);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    async sendTurn(c, target) {
      active = { ...c, model: target.upstreamModel, count: 0 };
      try {
        const events = await send(c, target.gateway);
        if (!active.valid || active.count !== 1) throw Error();
        checkReply(c, events, c.reply);
        return { ...c, publicId: events.at(-1)?.response?.id };
      } catch (e) {
        const stage = active.failure || e.stage || (!active.count ? 'no upstream' : 'stream or terminal');
        throw Object.assign(Error('matrix turn failed'), { stage });
      } finally { active = undefined; }
    },
    async close() {
      const done = once(server, 'close');
      server.close();
      server.closeAllConnections();
      for (const socket of sockets) socket.destroy();
      await done;
    },
  };
}

// Read only the ephemeral database created by this owner. Verify actual instance,
// app, plugin version, successful attempt count and absence of retries/failures.
async function audit(owner, stats) {
  const until = performance.now() + 30000;
  do {
    const rows = JSON.parse(execFileSync('docker', ['exec', 'docker-db-1', 'psql', '-XAt', '-U', 'postgres',
      '-d', owner.databaseName, '-v', 'ON_ERROR_STOP=1', '-c', `select coalesce(json_agg(r),'[]') from (
        select application_id, provider_instance_id, plugin_id, upstream_model_id, count(*) n,
          count(*) filter (where status <> 'succeeded' or is_retry) bad
        from model_provider_request_logs group by 1,2,3,4) r`], { encoding: 'utf8', timeout: 15000 }));
    stats.providers = rows.map(({ plugin_id, upstream_model_id, n, bad }) => ({ plugin_id, upstream_model_id, n, bad }));
    if (rows.length === Object.keys(versions).length && Object.entries(versions).every(([code, v]) => {
      const target = owner.targets[code];
      return rows.some(row => row.provider_instance_id === target.provider_instance_id &&
        row.application_id === target.application_id && row.plugin_id === `${code}@${v}` &&
        row.upstream_model_id === target.upstreamModel && row.n === stats.cycles * 12 && row.bad === 0);
    })) return true;
    await delay(500);
  } while (performance.now() < until);
  return false;
}

async function run() {
  const root = path.resolve(__dirname, '../../../..');
  const parent = path.resolve(process.env.NRA_ARTIFACT_DIR || path.join(root, 'tmp/test-governance/provider-matrix'));
  fs.mkdirSync(parent, { recursive: true });
  const artifactRoot = fs.mkdtempSync(path.join(parent, 'matrix-'));
  const stats = { socketTurns: 0, completed: 0, rejected: 0, authorized: 0, upstream: 0, cells: {}, cycles: 0, disposed: false };
  const stop = () => { stats.interrupted = true; };
  process.on('SIGINT', stop); process.on('SIGTERM', stop);
  let mock, owner, stage = 'setup';
  try {
    stats.durationMs = duration(process.env.GATE_DURATION_SECONDS);
    const packages = packagesFor(root);
    stats.sha256 = Object.fromEntries(Object.entries(packages).map(([k, file]) =>
      [k, createHash('sha256').update(fs.readFileSync(file)).digest('hex')]));
    mock = await mockUpstream(stats);
    stage = 'bootstrap';
    owner = await createMatrix({ upstreamBaseUrl: mock.origin, artifactRoot, packages });
    const start = performance.now();
    do {
      for (const cell of cells) {
        const session = randomUUID(), target = owner.targets[cell.code];
        let first;
        for (let step = 0; step < 3; step++) {
          if (stats.interrupted) throw Error('interrupted');
          stage = `${cell.name}/${step}`;
          const result = await mock.sendTurn(scenario(cell, target.model, session, step, first), target);
          if (step === 0) first = result;
          stats.completed++;
          stats.cells[cell.name] = (stats.cells[cell.name] || 0) + 1;
        }
      }
      stats.cycles++;
      stats.elapsedMs = Math.floor(performance.now() - start);
    } while (stats.elapsedMs < stats.durationMs);
    stage = 'provider audit';
    stats.durable = await audit(owner, stats);
  } catch (e) {
    stats.failure = [stage, e.stage].filter(Boolean).join(': ');
  } finally {
    const cleanup = await Promise.allSettled([owner?.close(), mock?.close()]);
    stats.disposed = Boolean(owner && mock && cleanup.every(x => x.status === 'fulfilled'));
    process.off('SIGINT', stop); process.off('SIGTERM', stop);
    stats.pass = Boolean(passed(stats));
    const summary = path.join(artifactRoot, 'summary.json');
    fs.writeFileSync(summary, JSON.stringify(stats, null, 2) + '\n');
    console.log(JSON.stringify({ summary, ...stats }));
    if (!stats.pass) process.exitCode = 1;
  }
}
if (require.main === module) run().catch(() => { console.error('Matrix infrastructure failed'); process.exitCode = 1; });
module.exports = { mockUpstream, audit };
