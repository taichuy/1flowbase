'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const owner = require('../../native-recovery-acceptance/gateway-owner.cjs');
const { createMatrix } = require('../bootstrap.cjs');

const upstreamBaseUrl = 'http://127.0.0.1:12345';
const baseUrl = 'http://127.0.0.1:23456';
const codes = ['openai', 'chatgpt-codex', 'deepseek', 'openai_compatible', 'aliyun_bailian', 'anthropic', 'gemini'];
const packages = Object.fromEntries(codes.map(code => [code, `/packages/${code}.1flowbasepkg`]));
const options = { upstreamBaseUrl, artifactRoot: '/artifacts', packages };

function fixture(t, { status = 'ready', authority = upstreamBaseUrl, authorized = true } = {}) {
  const instances = {}, drafts = {}, secrets = [], writes = [];
  const close = t.mock.fn();
  const client = {
    async uploadPackage(file) {
      const code = codes.find(key => packages[key] === file);
      return { installation: { id: code, provider_code: code } };
    },
    async read() {
      return { data: { draft: { document: { graph: { nodes: [
        { type: 'start', config: {} }, { type: 'llm', config: {} },
      ] } } } } };
    },
    async write(path, method, body) {
      writes.push(path);
      const id = path.split('/')[4];
      if (path.endsWith('/instances')) {
        instances[body.installation_id] = body;
        return { data: { ...body, id: `instance-${body.installation_id}`, status } };
      }
      if (path.endsWith('/authenticate')) {
        if (body.operation.type === 'begin') {
          assert.equal(body.operation.action, 'pkce_callback');
          return { data: { status: 'pending', user_action: {
            open_url: `${authority}/oauth/authorize?state=a%2Bb`,
          } } };
        }
        assert.equal(body.operation.type, 'submit');
        const callback = new URL(body.operation.value);
        assert.equal(callback.origin, upstreamBaseUrl);
        assert.equal(callback.searchParams.get('state'), 'a+b');
        return { data: { status: authorized ? 'authorized' : 'failed' } };
      }
      if (path.endsWith('/applications')) return { data: { id: `app-${Object.keys(instances).at(-1)}` } };
      if (path.endsWith('/draft')) drafts[id] = body.document.graph.nodes;
      return { data: { id, token: `key-${id}` } };
    },
  };
  const boot = t.mock.method(owner, 'createOwnedGateway', async input => {
    const targets = await input.bootstrapTargets(client, baseUrl, upstreamBaseUrl, secrets);
    return { targets, close, gatewayPid: 42, databaseName: 'isolated' };
  });
  return { instances, drafts, secrets, writes, close, boot };
}

test('one owner, seven real fixture publication flows with separate routes and credentials', async t => {
  const f = fixture(t);
  const matrix = await createMatrix(options);
  assert.equal(matrix.gatewayPid, 42);
  assert.equal(matrix.databaseName, 'isolated');
  assert.equal(f.boot.mock.callCount(), 1);
  const input = f.boot.mock.calls[0].arguments[0];
  assert.deepEqual(new Set([input.pluginPackage, ...input.additionalPluginPackages]), new Set(Object.values(packages)));
  assert.deepEqual(Object.keys(matrix.targets).sort(), [...codes].sort());
  assert.equal(new Set(Object.values(matrix.targets).map(target => target.model)).size, 7);
  for (const code of codes) {
    const target = matrix.targets[code];
    const app = `app-${code}`;
    assert.equal(target.application_id, app);
    assert.equal(target.installation_id, code);
    assert.equal(target.provider_instance_id, `instance-${code}`);
    assert.deepEqual(target.gateway, { base_url: baseUrl, responses_url: `${baseUrl}/v1/responses`,
      websocket_url: 'ws://127.0.0.1:23456/v1/responses', authorization: `Bearer key-${app}` });
    assert.ok(f.secrets.includes(`key-${app}`));
    assert.ok(f.writes.includes(`/api/console/applications/${app}/api-publications`));
    const [start, llm] = f.drafts[app];
    assert.equal(start.config.model_list[0].id, target.model);
    assert.deepEqual(llm.config.model_provider, { provider_code: code,
      source_instance_id: target.provider_instance_id, model_id: target.upstreamModel });
    const { config, enabled_model_ids } = f.instances[code];
    assert.deepEqual(enabled_model_ids, [target.upstreamModel]);
    const prefix = { openai: '/v1', openai_compatible: '/v1', 'chatgpt-codex': '/backend-api/codex' };
    assert.equal(config.base_url, upstreamBaseUrl + (prefix[code] ?? ''));
    if (code === 'openai') {
      assert.deepEqual(llm.config.llm_parameters.items.responses_transport_policy,
        { enabled: true, value: 'force_http_sse' });
    }
    if (code === 'chatgpt-codex') {
      assert.equal(config.auth_base_url, upstreamBaseUrl);
      assert.equal(config.api_key, undefined);
      assert.equal(config.access_token, undefined);
    } else assert.equal(config.api_key, `fixture-${code}-token`);
    if (['openai', 'chatgpt-codex'].includes(code)) assert.equal(config.transport_mode, 'http_sse');
  }
  assert.equal(f.instances.aliyun_bailian.config.api_protocol, 'openai_chat');
  await matrix.close();
  assert.equal(f.close.mock.callCount(), 1);
});

test('invalid origins and incomplete or relative packages cannot start an owner', async t => {
  const f = fixture(t);
  for (const url of ['https://example.invalid', 'http://localhost/path', 'http://user@127.0.0.1']) {
    await assert.rejects(createMatrix({ ...options, upstreamBaseUrl: url }), /loopback/);
  }
  for (const gemini of [undefined, './gemini']) {
    await assert.rejects(createMatrix({ ...options, packages: { ...packages, gemini } }), /gemini/);
  }
  assert.equal(f.boot.mock.callCount(), 0);
});

for (const [name, fault] of Object.entries({ draft: { status: 'draft' },
  external: { authority: 'https://example.invalid' }, denied: { authorized: false } })) {
  test(`fails closed before publishing affected provider: ${name}`, async t => {
    const f = fixture(t, fault);
    await assert.rejects(createMatrix(options), /ready|OAuth/);
    assert.ok(!f.drafts['app-chatgpt-codex']);
    if (name === 'draft') assert.deepEqual(f.drafts, {});
  });
}
