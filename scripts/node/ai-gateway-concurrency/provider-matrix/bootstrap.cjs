'use strict';

const path = require('node:path');
const owner = require('../native-recovery-acceptance/gateway-owner.cjs');
const { installProvider, createConfiguredInstance, createPublishedApplication } =
  require('../gateway-fixture/bootstrap.js');

const models = {
  openai: 'gpt-4.1',
  'chatgpt-codex': 'gpt-5-codex',
  deepseek: 'deepseek-chat',
  openai_compatible: 'matrix-chat',
  aliyun_bailian: 'qwen-plus',
  anthropic: 'claude-sonnet-4-20250514',
  gemini: 'gemini-2.5-flash',
};

function providerConfig(code, origin) {
  if (code === 'chatgpt-codex') {
    return {
      base_url: `${origin}/backend-api/codex`, transport_mode: 'http_sse',
      auth_base_url: origin, pkce_redirect_uri: `${origin}/auth/callback`,
    };
  }
  const config = {
    base_url: ['openai', 'openai_compatible'].includes(code) ? `${origin}/v1` : origin,
    api_key: `fixture-${code}-token`, validate_model: false,
  };
  if (code === 'openai') config.transport_mode = 'http_sse';
  if (code === 'aliyun_bailian') config.api_protocol = 'openai_chat';
  return config;
}

async function authorizeCodex(client, id, config) {
  const route = `/api/console/settings/model-providers/instances/${id}/authenticate`;
  const { data } = await client.write(route, 'POST', {
    operation: { type: 'begin', action: 'pkce_callback' },
  });
  // Never navigate to the authorization URL. Only the plugin exchanges the fake code.
  if (data?.status !== 'pending' || !URL.canParse(data.user_action?.open_url)) {
    throw new Error('Missing Codex OAuth challenge');
  }
  const url = new URL(data.user_action.open_url);
  const state = url.searchParams.get('state');
  if (url.origin !== config.auth_base_url || !state) {
    throw new Error('Expected loopback Codex OAuth challenge');
  }
  const callback = new URL(config.pkce_redirect_uri);
  callback.searchParams.set('code', 'fixture-codex-code');
  callback.searchParams.set('state', state);
  const submitted = await client.write(route, 'POST', {
    operation: { type: 'submit', value: callback.href },
  });
  if (submitted.data?.status !== 'authorized') throw new Error('Codex fixture OAuth failed');
}

async function createMatrix({ upstreamBaseUrl, artifactRoot, packages }) {
  const upstream = owner.loopbackUpstream(upstreamBaseUrl);
  const archives = Object.entries(models).map(([code, upstreamModel]) => {
    const file = packages?.[code];
    if (typeof file !== 'string' || !path.isAbsolute(file)) throw new Error(`Expected absolute ${code} package path`);
    return { code, upstreamModel, file };
  });
  return owner.createOwnedGateway({
    upstreamBaseUrl: upstream.origin, artifactRoot,
    pluginPackage: archives[0].file, additionalPluginPackages: archives.slice(1).map(item => item.file),
    async bootstrapTargets(client, baseUrl, origin, secrets) {
      const targets = {};
      for (const { code, upstreamModel, file } of archives) {
        const installation = await installProvider(client, file, code);
        const config = providerConfig(code, origin);
        secrets.push(config.api_key ?? 'fixture-chatgpt-codex-token');
        const instance = await createConfiguredInstance(client, installation, upstreamModel, config);
        if (instance.status !== 'ready' || !instance.enabled_model_ids?.includes(upstreamModel)) {
          throw new Error(`${code} instance not ready for ${upstreamModel}`);
        }
        if (code === 'chatgpt-codex') await authorizeCodex(client, instance.id, config);
        const provider = { ...installation, provider_instance_id: instance.id, model: upstreamModel };
        if (code === 'openai') provider.responses_transport_policy = 'force_http_sse';
        const model = `matrix-${code.replaceAll('_', '-')}`;
        const app = await createPublishedApplication(client, provider, model, 1, secrets);
        targets[code] = {
          gateway: {
            base_url: baseUrl, responses_url: `${baseUrl}/v1/responses`,
            websocket_url: `${baseUrl.replace('http:', 'ws:')}/v1/responses`,
            authorization: `Bearer ${app.api_key}`,
          },
          model, upstreamModel, provider_instance_id: instance.id,
          installation_id: installation.installation_id, application_id: app.application_id,
        };
      }
      return targets;
    },
  });
}

module.exports = { createMatrix };
