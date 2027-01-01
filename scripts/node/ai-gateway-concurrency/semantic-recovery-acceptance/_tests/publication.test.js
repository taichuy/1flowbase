'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { publishCase } = require('../run.cjs');

test('semantic recovery publishes a four-send tool-result budget independent of draft defaults', async () => {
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
  await publishCase(client, 'http://gateway.invalid', { provider_code: 'openai' }, 'http://upstream.invalid', []);
  const [start, llm] = published;
  assert.equal(llm.config.retry_enabled, true);
  assert.equal(1 + llm.config.max_retries, 4);
  assert.equal(llm.config.llm_parameters.items.responses_transport_policy.value, 'inherit');
  assert.ok(!Object.hasOwn(start.config, 'retry_enabled'));
});
