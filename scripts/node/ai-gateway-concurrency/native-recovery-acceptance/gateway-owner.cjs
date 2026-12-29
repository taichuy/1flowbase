'use strict';

// Task-owned fixture only. No shared database, account, provider or listener.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const crypto = require('node:crypto');
const ROOT = path.resolve(__dirname, '../../../..');
const API_BINARY = process.env.NRA_API_BINARY || path.join(ROOT, 'api/target/debug/api-server');
const PACKAGE = process.env.NRA_PLUGIN_PACKAGE || path.join(ROOT, 'api/plugins/packages/openai/openai@0.2.86.1flowbasepkg');
const req = (file) => require(path.join(ROOT, 'scripts/node', file));
const { createDatabase } = req('ai-gateway-concurrency/local-acceptance/system.js');
const { reserveLoopbackPort, spawnOwned, waitForHealth, stopOwned } = req('ai-gateway-concurrency/gateway-fixture/process-owner.js');
const { OwnerHttpClient } = req('ai-gateway-concurrency/gateway-fixture/http-owner.js');
const { installProvider, createProviderInstance, createPublishedApplication } = req('ai-gateway-concurrency/gateway-fixture/bootstrap.js');
const { openTemporaryOwnerSession } = req('page-debug/auth.js');
const { persistServiceLogs } = req('ai-gateway-concurrency/gateway-fixture/service-logs.js');

function loopbackUpstream(upstreamBaseUrl) {
  const upstream = new URL(upstreamBaseUrl);
  if (upstream.protocol !== 'http:' || !['127.0.0.1', 'localhost'].includes(upstream.hostname)
      || upstream.username || upstream.password || upstream.search || upstream.hash || upstream.pathname !== '/') {
    throw new Error('upstreamBaseUrl must be a plain HTTP loopback mock origin');
  }
  return upstream;
}

async function createOwnedGateway({ upstreamBaseUrl, artifactRoot,
  upstreamApiKey = 'fixture-openai-token', pluginPackage = PACKAGE,
  deepseekModel, additionalPluginPackages = [], bootstrapTargets, responsesTransportPolicy = 'force_websocket' }) {
  const upstream = loopbackUpstream(upstreamBaseUrl);
  if (!path.isAbsolute(artifactRoot)) throw new Error('artifactRoot must be absolute');
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'native409-repro-'));
  const account = `native409_${crypto.randomBytes(8).toString('hex')}`;
  const password = `Fixture-${crypto.randomBytes(20).toString('base64url')}`;
  const masterKey = crypto.randomBytes(32).toString('base64url');
  let database, service, session, published;
  const bootstrapSecrets = [];
  let closed = false;
  const close = async () => {
    if (closed) return;
    closed = true;
    const errors = [];
    // Revocation must happen while our own API is still alive.
    try { await session?.dispose(); } catch (error) { errors.push(error); }
    try {
      persistServiceLogs({ artifactRoot, services: { 'api-server': service },
        secrets: [password, masterKey, database?.url, session?.cookie, session?.csrfToken,
          published?.api_key, upstreamApiKey, ...bootstrapSecrets].filter(Boolean) });
    } catch (error) { errors.push(error); }
    try { await stopOwned(service); } catch (error) { errors.push(error); }
    if (service?.child?.exitCode === null && service.child.signalCode === null) {
      await new Promise((resolve) => service.child.once('exit', resolve));
    }
    try { await database?.close(); } catch (error) { errors.push(error); }
    try { fs.rmSync(scratch, { recursive: true, force: true }); } catch (error) { errors.push(error); }
    if (errors.length) throw new Error(`Owned gateway cleanup failed: ${errors.map((e) => e.message).join('; ')}`);
  };
  try {
    // A CI binary cannot resolve its compile-time workspace on this machine.
    // Expose the source tree while keeping runtime writes in the owned scratch.
    fs.symlinkSync(path.join(ROOT, 'api'), path.join(scratch, 'api'), 'dir');
    database = createDatabase({ container: 'docker-db-1', host: '127.0.0.1', port: 35432 });
    const port = await reserveLoopbackPort();
    if (port === 7600) throw new Error('Refusing shared API port');
    const baseUrl = `http://127.0.0.1:${port}`;
    const serviceEnvironment = {
      OPENAI_API_KEY: '', ANTHROPIC_API_KEY: '',
      API_ENV: 'development', API_SERVER_ADDR: `127.0.0.1:${port}`,
      API_DATABASE_URL: database.url, API_DATABASE_POOL_MAX_CONNECTIONS: '5',
      API_PROVIDER_INSTALL_ROOT: path.join(scratch, 'providers'),
      API_COOKIE_NAME: account, API_COOKIE_SECURE: 'false',
      API_PROVIDER_SECRET_MASTER_KEY: masterKey,
      API_PLUGIN_UPLOAD_MAX_BYTES: String(Math.max(...[pluginPackage, ...additionalPluginPackages]
        .map(file => fs.statSync(file).size)) + 4096),
      BOOTSTRAP_WORKSPACE_NAME: 'Native409 isolated fixture',
      BOOTSTRAP_ROOT_ACCOUNT: account, BOOTSTRAP_ROOT_EMAIL: `${account}@example.invalid`,
      BOOTSTRAP_ROOT_PASSWORD: password, BOOTSTRAP_ROOT_NAME: 'Native409 fixture',
      BOOTSTRAP_ROOT_NICKNAME: 'Native409 fixture', RUST_LOG: 'info',
    };
    const startService = () => spawnOwned(API_BINARY, serviceEnvironment,
      { cwd: scratch, parentEnv: { PATH: process.env.PATH, LANG: 'C.UTF-8' } });
    service = startService();
    await waitForHealth(baseUrl, 'api-server', { processHandle: service, timeoutMs: 60000 });
    session = await openTemporaryOwnerSession({ apiBaseUrl: baseUrl, account, password });
    const client = new OwnerHttpClient(baseUrl);
    client.attachSession(session.cookie, session.csrfToken);
    const lifecycle = {
      async restart() {
        if (closed) throw new Error('Cannot restart a closed owned gateway');
        const priorSessionSecrets = [session?.cookie, session?.csrfToken].filter(Boolean);
        await session?.dispose();
        session = undefined;
        persistServiceLogs({ artifactRoot: path.join(artifactRoot, 'before-restart'), services: { 'api-server': service },
          secrets: [password, masterKey, database.url, published?.api_key, upstreamApiKey, ...bootstrapSecrets, ...priorSessionSecrets].filter(Boolean) });
        await stopOwned(service);
        if (service.child.exitCode === null && service.child.signalCode === null) {
          await new Promise(resolve => service.child.once('exit', resolve));
        }
        service = startService();
        await waitForHealth(baseUrl, 'api-server', { processHandle: service, timeoutMs: 60000 });
        session = await openTemporaryOwnerSession({ apiBaseUrl: baseUrl, account, password });
        client.attachSession(session.cookie, session.csrfToken);
      } };
    if (bootstrapTargets) {
      const targets = await bootstrapTargets(client, baseUrl, upstream.origin, bootstrapSecrets);
      return { targets, get gatewayPid() { return service.child.pid; }, databaseName: database.name, close, restart: lifecycle.restart };
    }
    const model = deepseekModel ? 'deepseek-4.1f' : 'gpt-6-luna';
    if (deepseekModel) {
      const installation = await installProvider(client, pluginPackage, 'deepseek');
      const provider = await createProviderInstance(client, installation, upstream.origin,
        deepseekModel, 1, upstreamApiKey);
      published = await createPublishedApplication(client, provider, model);
    } else {
      const installation = await installProvider(client,
        pluginPackage, 'openai');
      const instance = await client.write('/api/console/settings/model-providers/instances', 'POST', {
        installation_id: installation.installation_id, display_name: account,
        configured_models: [{ model_id: model, enabled: true,
          context_window_override_tokens: null, supports_multimodal: false }],
        enabled_model_ids: [model], included_in_main: true, preview_token: null,
        config: { base_url: `${upstream.origin}/v1`, api_key: upstreamApiKey,
          validate_model: false, transport_mode: 'responses_websocket' },
      });
      if (!instance.data?.id) throw new Error('Provider instance omitted id');
      published = await createPublishedApplication(client, {
        ...installation, provider_instance_id: instance.data.id, model,
        responses_transport_policy: responsesTransportPolicy,
      }, model);
    }
    const target = {
      application_id: published.application_id,
      provider_instance_id: published.provider_instance_id,
      installation_id: published.installation_id,
      model, reasoning_effort: deepseekModel ? 'high' : 'max', publication_id: published.publication_id,
      gateway: { base_url: baseUrl, responses_url: `${baseUrl}/v1/responses`,
        websocket_url: `${baseUrl.replace('http:', 'ws:')}/v1/responses`,
        authorization: `Bearer ${published.api_key}` },
      durable: { query_run: { method: 'GET',
        url_template: `${baseUrl}/api/agent/v1/runs/{run_id}`,
        headers: { authorization: `Bearer ${published.api_key}` } } },
    };
    return { baseUrl, target, targets: { [published.provider_code]: target }, ownerClient: client,
      get gatewayPid() { return service.child.pid; }, databaseName: database.name, close,
      restart: lifecycle.restart };
  } catch (error) {
    try { await close(); } catch (cleanupError) {
      throw new Error(`${error.message}; ${cleanupError.message}`);
    }
    throw error;
  }
}

module.exports = { createOwnedGateway, loopbackUpstream };
