'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { cases } = require('../oracle');
const { publishCase } = require('../run.cjs');

test('semantic recovery publishes the retry policy of each scenario independently of draft defaults', async () => {
  let published;
  const client = {
    async read() {
      const nodes = [
        { type: 'start', config: {} },
        { type: 'llm', config: { retry_enabled: false, max_retries: 0 } },
      ];
      return { data: { draft: { document: { graph: { nodes } } } } };
    },
    async write(route, method, body) {
      if (route.endsWith('/orchestration/draft')) {
        published = structuredClone(body.document.graph.nodes);
        return { data: {} };
      }
      return { data: { id: 'fixture', token: 'test-key' } };
    },
  };
  for (const [id, enabled, retries] of [
    ['delta_ws', true, 2],
    ['stale_ws', false, 2],
    ['stale_sse', false, 2],
    ['stale_auto', true, 2],
    ['client_ws', false, 2],
    ['client_full', true, 0],
  ]) {
    const row = cases.find((item) => item.id === id);
    await publishCase(client, 'http://gateway.invalid', { provider_code: 'openai' }, 'http://upstream.invalid', [], row);
    const [start, llm] = published;
    assert.equal(llm.config.retry_enabled, enabled, id);
    assert.equal(llm.config.max_retries, retries, id);
    assert.equal(llm.config.retry_interval_ms, 0);
    assert.equal(llm.config.llm_parameters.items.responses_transport_policy.value, 'inherit');
    assert.ok(!Object.hasOwn(start.config, 'retry_enabled'));
  }
});
