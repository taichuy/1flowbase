'use strict';

const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const { createConfiguredInstance, createPublishedApplication, installProvider } = require('../gateway-fixture/bootstrap');
const { publicError } = require('../workflow-contract/evidence');
const { collectGatewayFrames } = require('../workflow-contract/gateway-websocket');
const { assertAttempts, assertCompletion, assertInventory, cases, model, terminal } = require('./oracle');
const { startMock } = require('./mock');

// Each case injects a precommit fault. Isolate the real provider retry
// partitions so earlier cases cannot consume a later case's retry budget.
async function publish(client, baseUrl, installation, origin, secrets) {
  const targets = {};
  for (const row of cases) {
    targets[row.id] = await publishCase(client, baseUrl, installation, origin, secrets, row);
  }
  // Fixed-model routing resolves the main instance at invocation time.
  // source_instance_id in the draft alone does not pin the retry partition.
  const route = '/api/console/settings/model-providers/providers/openai/main-instance';
  const ids = Object.values(targets).map((target) => target.instance);
  for (const target of Object.values(targets)) {
    target.select = async () => {
      const { data } = await client.read(route);
      const other = data.model_routing_policies.filter((policy) => policy.model_id !== model);
      await client.write(route, 'PUT', {
        auto_include_new_instances: data.auto_include_new_instances,
        expected_revision: data.revision,
        model_routing_policies: [...other, {
          model_id: model, distribution_rule: 'none', provider_instance_ids: ids,
          excluded_provider_instance_ids: ids.filter((id) => id !== target.instance),
        }],
      });
    };
  }
  return targets;
}

async function publishCase(client, baseUrl, installation, origin, secrets, row) {
  const instance = await createConfiguredInstance(client, installation, model, {
    base_url: origin + '/v1', api_key: 'fixture-openai-token',
    validate_model: false, transport_mode: 'responses_websocket',
  });
  const app = await createPublishedApplication(client, {
    ...installation, model, provider_instance_id: instance.id, responses_transport_policy: 'inherit',
    retry_enabled: !row.reissue || Boolean(row.zeroRetries), max_retries: row.zeroRetries ? 0 : 2,
  }, model, 1, secrets);
  return { instance: instance.id, endpoint: baseUrl + '/v1/responses', authorization: 'Bearer ' + app.api_key };
}

async function exercise(target, run) {
  const headers = { authorization: target.authorization, 'session-id': randomUUID() };
  async function send(payload, sse, { conflict = false, onFlush } = {}) {
    if (!sse) {
      const observation = {};
      await collectGatewayFrames({
        url: target.endpoint.replace('http:', 'ws:'),
        connect_headers: { ...headers, 'openai-beta': 'responses_websockets=2026-02-06' },
      }, randomUUID(), {
        observation, timeoutMs: 30000,
        probe: { payload: JSON.stringify({ ...payload, type: 'response.create' }) },
        onFirstDelta: () => run.afterDelta?.(),
      });
      return observation.events;
    }
    const res = await new Promise((resolve, reject) => {
      const request = http.request(target.endpoint, {
        method: 'POST', headers: { ...headers, 'content-type': 'application/json' },
        signal: AbortSignal.timeout(30000),
      }, resolve);
      request.once('error', reject);
      if (onFlush) request.once('finish', onFlush);
      request.end(JSON.stringify({ ...payload, stream: true }));
    });
    let text = '';
    res.setEncoding('utf8');
    for await (const chunk of res) text += chunk;
    if (conflict) {
      assert.equal(res.statusCode, 409);
      assert.match(text, /callback_resume_payload_conflict/u);
      return;
    }
    assert.equal(res.statusCode, 200);
    assert.match(res.headers['content-type'], /^text\/event-stream/u);
    return text.split(/\r?\n/u).filter((line) => /^data:\s*\{/u.test(line))
      .map((line) => JSON.parse(line.slice(5)));
  }

  const base = { model, store: false, reasoning: { effort: 'high' },
    tools: [{ name: 'fixture', type: 'function', parameters: { type: 'object', properties: {} } }] };
  const input = [{ type: 'message', role: 'user', content: 'fixture ' + run.id }];
  const seed = assertCompletion(await send({ ...base, input }), true);
  const calls = seed.output.filter((item) => item.type === 'function_call');
  assert.equal(calls.length, 1);
  assert.equal(calls[0].name, 'fixture');
  const result = { type: 'function_call_output', call_id: calls[0].call_id, output: 'ok' };
  const delta = [result];
  if (run.developer) delta.push({ type: 'message', role: 'developer', content: 'additional context' });
  const payload = run.full ? { ...base, input: [...input, ...seed.output, ...delta] }
    : { ...base, previous_response_id: seed.id, input: delta };
  let duplicate;
  if (run.parallel) {
    // Flush an equivalent SSE create while the original WS recovery is still waiting.
    run.onRetry = (release) => {
      let flushed = false;
      duplicate = send(payload, true, { onFlush() { flushed = true; release(); } });
      duplicate.catch(() => { if (!flushed) release(); });
    };
  }
  const events = await send(payload, run.sse);
  if (!run.reissue && !run.double && !run.newUser && !run.nextTool) assertAttempts(run, run.attempts);
  if (run.partial) {
    terminal(events, 'response.failed');
    assert.equal(run.attempts.length, 2);
    const retry = await send(payload, false);
    const failed = terminal(retry, 'response.failed');
    assert.ok(retry.some((event) => event.type === 'response.output_text.delta' && event.delta === 'VISIBLE'));
    assert.equal(terminal(await send(payload, true), 'response.failed').id, failed.id);
  } else if (run.reissue) {
    const failed = terminal(events, 'response.failed');
    assert.equal(run.attempts.length, 2, 'no automatic send after the failed continuation');
    if (run.repeatFailure) {
      const next = terminal(await send(payload, true), 'response.failed');
      assert.notEqual(next.id, failed.id);
      assert.equal(run.attempts.length, 3, 'no automatic send after the failed reissue');
    }
    const answer = assertCompletion(await send(payload, run.fallback));
    assert.notEqual(answer.id, failed.id);
    if (run.parallel) assert.equal(assertCompletion(await duplicate).id, answer.id);
    assertAttempts(run, run.attempts);
    // A duplicate on the other transport must attach, not consume the tool again.
    assert.equal(assertCompletion(await send(payload, !run.fallback)).id, answer.id);
    await send({ ...payload, input: payload.input.map((item) => item === result ? { ...result, output: 'changed' } : item) },
      true, { conflict: true });
  } else if (run.double) {
    terminal(events, 'response.failed');
    assertAttempts({ id: run.id }, run.attempts);
    if (target.restart && !run.exhausted) {
      await target.restart();
      run.restarted = true;
    }
    await send({ ...payload, input: [{ ...result, output: 'changed' }] }, true, { conflict: true });
    assert.equal(run.attempts.length, 3);
    const successor = await send(payload, true);
    assert.equal(run.attempts.length, 4);
    if (run.exhausted) {
      terminal(successor, 'response.failed');
      const answer = assertCompletion(await send(payload, false));
      assert.equal(assertCompletion(await send(payload, true)).id, answer.id);
    } else {
      assert.equal(assertCompletion(successor).id, assertCompletion(await send(payload, false)).id);
    }
  } else if (run.committed) {
    const failed = terminal(events, 'response.failed');
    assert.equal(terminal(await send(payload, true), 'response.failed').id, failed.id);
    assert.equal(events.filter((event) => event.type === 'response.output_text.delta')
      .map((event) => event.delta).join(''), 'VISIBLE');
  } else if (run.nextTool) {
    const next = assertCompletion(events, true);
    const calls = next.output.filter((item) => item.type === 'function_call');
    assert.equal(calls.length, 1);
    assert.equal(calls[0].name, 'fixture');
    assert.notEqual(calls[0].call_id, result.call_id);
    assertCompletion(await send({ ...base, previous_response_id: next.id,
      input: [{ ...result, call_id: calls[0].call_id, output: 'second' }] }));
  } else {
    const answer = assertCompletion(events);
    if (run.parallel) {
      assert.ok(duplicate);
      const concurrent = await duplicate;
      assert.equal(assertCompletion(concurrent).id, answer.id);
    }
    if (run.newUser) {
      const continued = await send({ ...base, input: [
        ...input, ...seed.output, result, { role: 'user', content: 'please continue' },
      ] }, true);
      assert.notEqual(assertCompletion(continued).id, answer.id);
    }
    if (run.replay) {
      const repeated = assertCompletion(await send(payload, true));
      assert.equal(repeated.id, answer.id);
      await send({ ...payload, input: [{ ...result, output: 'changed' }] }, true, { conflict: true });
    }
  }
  if (run.error) throw run.error;
  assert.equal(run.faults, run.exhausted ? 3 : (run.double || run.repeatFailure || run.partial) ? 2 : 1);
  assert.equal(run.http, 0);
  assertAttempts(run, run.attempts);
}

async function verifySemanticRecovery(bootstrap) {
  const mock = await startMock();
  try {
    const targets = await bootstrap(mock.origin, publish);
    const rows = [];
    for (const row of cases) {
      const target = targets[row.id];
      const run = mock.begin(row);
      const evidence = { id: row.id, client: row.sse ? 'sse' : 'ws' };
      try {
        await target.select();
        await exercise(target, run);
        evidence.verdict = 'PASS';
      } catch (error) {
        evidence.verdict = 'FAIL';
        evidence.message = publicError(error, [target.authorization.slice('Bearer '.length)]).message;
      }
      if (run.reissue) evidence.client_reissue = run.fallback ? 'sse' : 'ws';
      if (run.restarted) evidence.restarted = true;
      evidence.close_1011 = run.stale || run.idle ? 0 : run.faults;
      if (run.idle) evidence.close_1000 = run.faults;
      if (run.stale) evidence.close_1008 = run.faults;
      evidence.http_attempts = run.http;
      evidence.attempts = run.attempts.map((request) => ({
        cursor: Object.hasOwn(request, 'previous_response_id'),
        input: request.input?.map?.((item) => item.type || item.role),
      }));
      rows.push(evidence);
    }
    return rows;
  } finally {
    await mock.close();
  }
}

async function main() {
  const { createOwnedGateway } = require('../native-recovery-acceptance/gateway-owner.cjs');
  const root = path.resolve(__dirname, '../../../..');
  const archive = process.env.NRA_PLUGIN_PACKAGE ||
    path.join(root, 'api/plugins/packages/openai/openai@0.7.1.1flowbasepkg');
  const artifactRoot = path.resolve(process.env.NRA_ARTIFACT_DIR ||
    path.join(root, 'tmp/test-governance/semantic-recovery'));
  fs.mkdirSync(artifactRoot, { recursive: true });
  let owner;
  try {
    const rows = await verifySemanticRecovery(async (upstreamBaseUrl) => {
      owner = await createOwnedGateway({ upstreamBaseUrl, artifactRoot, pluginPackage: archive,
        async bootstrapTargets(client, baseUrl, origin, secrets) {
          const installation = await installProvider(client, archive, 'openai');
          return publish(client, baseUrl, installation, origin, secrets);
        } });
      owner.targets.double_close.restart = async () => {
        const before = owner.gatewayPid;
        await owner.restart();
        assert.notEqual(owner.gatewayPid, before);
      };
      return owner.targets;
    });
    fs.writeFileSync(path.join(artifactRoot, 'semantic-recovery.json'), JSON.stringify(rows, null, 2));
    console.log(JSON.stringify(rows));
    assertInventory(rows);
  } finally {
    await owner?.close();
  }
}

if (require.main === module) main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});

module.exports = { publishCase, verifySemanticRecovery };
