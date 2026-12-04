'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');
const { inspectClient, observeRun, runGatewayErrorMatrix } = require('../error-matrix');
const { UPSTREAM_ERROR_FIXTURES, ERROR_SURFACES, ERROR_FIDELITY_ROWS } = require('../../protocol-oracle/error-fidelity');

function records(surface, message, success) {
  if (success) return surface === 'openai-chat-sse' ? [{ done: true }]
    : [{ data: { type: surface === 'anthropic-sse' ? 'message_stop' : 'response.completed' } }];
  return [{ data: surface.startsWith('responses-')
    ? { type: 'response.failed', response: { error: { message } } }
    : { type: 'error', error: { message } } }];
}

function fixtureDependencies(corrupt = false, websocketRecovery = false, unexpectedSuccessfulWebsocketFallback = false, standardMutation = null) {
  const entries = [];
  const runs = new Map();
  const keys = new Map();
  return {
    mockSnapshot: () => ({ entries: [...entries] }),
    dependencies: {
      async observeClient(surface, _target, fixture, traceId, retryKey) {
        const attempt = (keys.get(retryKey) ?? 0) + 1;
        keys.set(retryKey, attempt);
        const success = fixture.id === 'retry' && attempt === 2;
        const message = fixture.anthropicError?.message ?? (surface === 'responses-websocket' ? fixture.body : fixture.body || 'upstream returned HTTP 503');
        const nonce = `mock-${String(entries.length + 1).padStart(6, '0')}`;
        const scalarResponse = surface === 'responses-sse' && fixture.id === 'retry';
        const facts = fixture.anthropicError ?? (surface === 'responses-websocket' ? { type: 'mock_upstream_error', message: fixture.body, status: fixture.status, nonce } : scalarResponse ? JSON.parse(fixture.body).error : null);
        const rawBody = surface === 'responses-websocket' ? JSON.stringify({ type: 'error', error: facts }) : fixture.body;
        const nativeDetails = facts ? { upstream_error: structuredClone(facts), raw_body: rawBody } : null;
        const providerDetails = facts ? { upstream_error: structuredClone(facts), raw_body: rawBody } : null;
        entries.push({ sequence: entries.length + 1, event: 'arrival', transport: surface, nonce: `mock-${String(entries.length + 1).padStart(6, '0')}` });
        if (surface === 'responses-websocket' && (websocketRecovery || (success && unexpectedSuccessfulWebsocketFallback))) {
          entries.push({ sequence: entries.length + 1, event: 'arrival', transport: 'responses-sse', nonce: `mock-${String(entries.length + 1).padStart(6, '0')}` });
        }
        if (!success) entries.push({ sequence: entries.length + 1, event: 'settled', errorFixture: fixture.id, status: fixture.status });
        runs.set(traceId, { run_id: traceId, native: { status: success ? 'succeeded' : 'failed', error: success ? null : { message, ...(nativeDetails ? { details: nativeDetails } : {}) } }, durable: { error_payload: success ? null : { message: corrupt ? message.trim() : message, ...(providerDetails ? { provider_details: providerDetails } : {}), ...(websocketRecovery && surface === 'responses-websocket' ? { ai_native_recovery: { provider_attempts_consumed: 2 } } : {}) } } });
        const clientRecords = success ? records(surface, message, true) : fixture.anthropicError ? [{ data: { type: 'error', error: { type: facts.type, message }, request_id: facts.request_id } }] : (surface === 'responses-websocket' || scalarResponse) ? [{ data: { type: 'response.failed', response: { error: facts } } }] : records(surface, message, false);
        if (fixture.anthropicError && standardMutation) standardMutation(runs.get(traceId), clientRecords[0].data);
        return { http_status: 200, records: clientRecords };
      },
      async observeRun(_target, traceId) { return runs.get(traceId); },
    },
  };
}

test('Root #1998 P7: executes finite online rows including standard Anthropic error and four separate failed/recovered retry pairs', async () => {
  const fixture = fixtureDependencies();
  const result = await runGatewayErrorMatrix({ ready: { targets: {} }, mockSnapshot: fixture.mockSnapshot }, fixture.dependencies);
  assert.equal(result.verdict, 'PASS');
  assert.deepEqual(result.rows.map((row) => row.id), ERROR_FIDELITY_ROWS.map((row) => row.id));
  const expectedAttempts = ERROR_FIDELITY_ROWS.reduce((sum, row) => sum + UPSTREAM_ERROR_FIXTURES.find((item) => item.id === row.fixture).attempts, 0);
  assert.equal(result.rows.reduce((sum, row) => sum + row.attempts.length, 0), expectedAttempts);
  assert.equal(new Set(result.rows.flatMap((row) => row.attempts.map((attempt) => attempt.run_id))).size, expectedAttempts);
  assert.equal(new Set(result.rows.flatMap((row) => row.attempts.map((attempt) => attempt.upstream_nonce))).size, expectedAttempts);
});

test('unrelated WebSocket recovery counts controlled upstream attempts from the durable receipt', async () => {
  const fixture = fixtureDependencies(false, true);
  const result = await runGatewayErrorMatrix({ ready: { targets: {} }, mockSnapshot: fixture.mockSnapshot }, fixture.dependencies);
  assert.ok(result.rows.filter((row) => row.surface === 'responses-websocket' && row.fixture !== 'retry').every((row) => row.verdict === 'PASS'));
  assert.equal(result.rows.find((row) => row.id === 'retry/responses-websocket').verdict, 'FAIL');
  assert.equal(result.rows.length, ERROR_FIDELITY_ROWS.length);
});

test('HTTP 5xx outer replay counts cumulative typed attempts, not the final epoch alone', async () => {
  for (const [charged, expected] of [[2, 'PASS'], [1, 'FAIL'], [3, 'FAIL'], [null, 'FAIL']]) {
    const fixture = fixtureDependencies();
    const { observeClient, observeRun } = fixture.dependencies;
    const retried = new Set();
    fixture.dependencies.observeClient = async (...args) => {
      const result = await observeClient(...args);
      if (args[0] === 'responses-sse' && args[2].id === 'json') {
        retried.add(args[3]);
        await observeClient(...args);
      }
      return result;
    };
    fixture.dependencies.observeRun = async (target, trace) => {
      const run = await observeRun(target, trace);
      if (retried.has(trace)) run.durable.error_payload.ai_native_recovery = {
        outer_attempt: 1, provider_attempts_consumed: 1, total_attempts_charged: charged,
        total_attempt_budget: 4, decision: 'attempt_budget_exhausted', provider_disposition: 'logical_invocation_retry',
      };
      return run;
    };
    const result = await runGatewayErrorMatrix({ ready: { targets: {} }, mockSnapshot: fixture.mockSnapshot }, fixture.dependencies);
    assert.equal(result.rows.find(row => row.id === 'json/responses-sse').verdict, expected);
  }
});

test('WebSocket semantic retry success rejects an unexpected HTTP fallback', async () => {
  const fixture = fixtureDependencies(false, false, true);
  const result = await runGatewayErrorMatrix({ ready: { targets: {} }, mockSnapshot: fixture.mockSnapshot }, fixture.dependencies);
  assert.equal(result.rows.find((row) => row.id === 'retry/responses-websocket').verdict, 'FAIL');
});

test('Root #1998 P7 authenticity: durable whitespace loss fails rows while remaining online matrix still executes', async () => {
  const fixture = fixtureDependencies(true);
  const result = await runGatewayErrorMatrix({ ready: { targets: {} }, mockSnapshot: fixture.mockSnapshot }, fixture.dependencies);
  assert.equal(result.verdict, 'FAIL');
  assert.equal(result.rows.length, ERROR_FIDELITY_ROWS.length);
  assert.ok(result.rows.filter((row) => row.fixture === 'json').every((row) => row.verdict === 'FAIL' && /exact upstream body|explicit upstream message/u.test(row.error)));
  assert.ok(result.rows.filter((row) => row.fixture === 'empty').every((row) => row.verdict === 'PASS'));
});

test('Root #1998 P7 authenticity: success following error, missing terminal and duplicate failures cannot pass', () => {
  for (const surface of ERROR_SURFACES) {
    assert.throws(() => inspectClient(surface, [], false), /cardinality/u);
    const failed = records(surface, 'body', false);
    assert.throws(() => inspectClient(surface, [...failed, ...failed], false), /cardinality/u);
    assert.throws(() => inspectClient(surface, [...failed, ...records(surface, null, true)], false), /cardinality/u);
  }
  assert.throws(() => inspectClient('responses-sse', [{ data: { type: 'response.failed', response: {} } }], false), /cardinality/u);
});


test('error matrix reads persisted error payload from trace export, not metadata-only overview', async () => {
  const traceId = 'trace-1';
  const runId = 'run-1';
  const message = ' exact upstream body\n';
  const calls = [];
  const target = {
    durable: {
      list_runs: {
        url: 'https://fixture/api/console/applications/app-1/logs/runs?page=1',
        headers: { cookie: 'owner-session' },
      },
      query_run: {
        url_template: 'https://fixture/api/agent/v1/runs/{run_id}',
        headers: { authorization: 'Bearer app-key' },
      },
    },
  };
  const fetchImpl = async (url, options) => {
    calls.push({ url, options });
    if (url === target.durable.list_runs.url) {
      return { ok: true, json: async () => ({ items: [{ id: runId, correlation: { external_trace_id: traceId } }] }) };
    }
    if (url === target.durable.query_run.url_template.replace('{run_id}', runId)) {
      return { ok: true, json: async () => ({ id: runId, status: 'failed', metadata: { external_trace_id: traceId }, error: { message } }) };
    }
    if (url === `https://fixture/api/console/applications/app-1/logs/runs/${runId}/export`) {
      return { ok: true, json: async () => ({ flow_run: { id: runId, status: 'failed', error_payload: { message } } }) };
    }
    if (url.endsWith('/overview')) {
      return { ok: true, json: async () => ({ flow_run: { id: runId, status: 'failed' } }) };
    }
    throw new Error(`unexpected evidence URL: ${url}`);
  };

  const originalFetch = globalThis.fetch;
  globalThis.fetch = fetchImpl;
  let observed;
  try {
    observed = await observeRun(target, traceId);
  } finally {
    globalThis.fetch = originalFetch;
  }

  assert.deepEqual(observed.durable, {
    id: runId, status: 'failed', error_payload: { message },
  });
  assert.ok(calls.some(({ url }) => url.endsWith(`/${runId}/export`)));
  assert.ok(calls.every(({ url }) => !url.endsWith('/overview')));
  assert.deepEqual(calls.find(({ url }) => url.endsWith(`/${runId}/export`)).options.headers, target.durable.list_runs.headers);
});

test('standard Anthropic online row independently rejects structured and raw body corruption', async () => {
  const mutations = [
    (run) => { run.native.error.message = 'wrong'; },
    (run) => { run.durable.error_payload.message = 'wrong'; },
    (run) => { run.native.error.details.raw_body = run.native.error.details.raw_body.trim(); },
    (run) => { run.durable.error_payload.provider_details.raw_body = 'wrong'; },
    ...['message', 'type', 'request_id'].flatMap((field) => [
      (run) => { run.native.error.details.upstream_error[field] = 'wrong'; },
      (run) => { run.durable.error_payload.provider_details.upstream_error[field] = 'wrong'; },
      (_run, client) => { (field === 'request_id' ? client : client.error)[field] = 'wrong'; },
    ]),
  ];
  for (const mutation of mutations) {
    const fixture = fixtureDependencies(false, false, false, mutation);
    const result = await runGatewayErrorMatrix({ ready: { targets: {} }, mockSnapshot: fixture.mockSnapshot }, fixture.dependencies);
    assert.equal(result.verdict, 'FAIL');
    const failed = result.rows.filter((row) => row.verdict === 'FAIL');
    assert.deepEqual(failed.map((row) => row.id), ['anthropic-standard/anthropic-sse']);
    assert.match(failed[0].error, /message|type|request_id|raw_body/u);
  }
});
