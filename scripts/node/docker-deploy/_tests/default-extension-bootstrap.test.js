const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { bootRustSources } = require('../../testing/contracts/rust-sources.js');

const repoRoot = path.resolve(__dirname, '..', '..', '..', '..');

test('AC-001 API image assembly does not download or bundle provider packages', () => {
  const dockerfile = fs.readFileSync(path.join(repoRoot, 'docker/api-server.Dockerfile'), 'utf8');
  assert.doesNotMatch(dockerfile, /default-extension|package-default-extension|plugins\/bootstrap/u);
});

test('AC-002 API startup has no default provider installation entry point', () => {
  const startup = bootRustSources(repoRoot);
  assert.doesNotMatch(startup, /extension_bootstrap|bootstrap_locked_extensions/u);
});

test('API builder includes both embedded capability dictionaries before compilation', () => {
  const input = 'plugins/capability-plugins/1flowbase/i18n';
  const dockerfile = fs.readFileSync(path.join(repoRoot, 'docker/api-server.Dockerfile'), 'utf8');
  const builder = dockerfile.split('cargo build --release')[0];
  assert.ok(builder.includes(`COPY api/${input} ./${input}`));
  for (const locale of ['zh_Hans', 'en_US']) {
    const file = path.join(repoRoot, 'api', input, `${locale}.json`);
    assert.ok(Object.keys(JSON.parse(fs.readFileSync(file, 'utf8'))).length);
  }
});
