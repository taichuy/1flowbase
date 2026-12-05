const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const repoRoot = path.resolve(__dirname, '../../../..');
const packager = path.join(repoRoot, 'scripts/shell/package-application-templates.sh');
function run(cmd, args, cwd) {
  return spawnSync(cmd, args, { cwd, encoding: 'utf8', maxBuffer: 1024 * 1024 });
}
function fixture(t, releaseVersion) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'application-template-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const source = path.join(root, 'source');
  const template = path.join(source, 'applications-demo/@taichuy/gateway-demo');
  fs.mkdirSync(template, { recursive: true });
  const artifact = {
    schema_version: '1flowbase.portable-template/v1',
    release: { template_id: '@taichuy/gateway-demo', release_version: releaseVersion, name: 'Demo' },
    pages: [], applications: [], data_models: [], plugins: [],
  };
  const bytes = `${JSON.stringify(artifact, null, 2)}\n`;
  fs.writeFileSync(path.join(template, 'manifest.json'), bytes);
  // The publisher itself has archive contract tests. This fixture checks that
  // the Docker packager executes tools/resources from the pinned commit only.
  const tools = path.join(source, 'scripts/application-template');
  fs.mkdirSync(tools, { recursive: true });
  fs.writeFileSync(path.join(tools, 'archive.mjs'), `
    import fs from 'node:fs';
    import path from 'node:path';
    export async function readPackage(root) { return JSON.parse(fs.readFileSync(path.join(root, 'manifest.json'))); }
    export async function buildArchive(root) { return fs.readFileSync(path.join(root, 'manifest.json')); }
  `);
  const optional = path.join(source, 'applications-demo/@taichuy/wiki');
  fs.mkdirSync(optional, { recursive: true });
  fs.writeFileSync(path.join(optional, 'manifest.json'), JSON.stringify({ ...artifact, release: { ...artifact.release, template_id: '@taichuy/wiki', release_version: 1 } }));
  assert.equal(run('git', ['init', '-q'], source).status, 0);
  assert.equal(run('git', ['add', '.'], source).status, 0);
  assert.equal(run('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid',
    'commit', '-qm', 'Template fixture'], source).status, 0);
  const sha = run('git', ['rev-parse', 'HEAD'], source).stdout.trim();
  return { root, source, sha, bytes, output: path.join(root, 'output') };
}

test('image packager copies the immutable committed artifact, preserving bytes', (t) => {
  const f = fixture(t, 1);
  // Uncommitted source changes cannot silently alter an image release.
  fs.writeFileSync(path.join(f.source, 'applications-demo/@taichuy/gateway-demo/manifest.json'), '{}');
  const result = run('sh', [packager, f.source, f.sha, f.output], repoRoot);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(fs.readFileSync(path.join(f.output, '@taichuy/gateway-demo/template.zip'), 'utf8'), f.bytes);
  const receipt = JSON.parse(fs.readFileSync(path.join(f.output, 'receipt.json'), 'utf8'));
  assert.equal(receipt.resolved_commit, f.sha);
  assert.equal(receipt.source_file_count, 1);
  assert.equal(fs.existsSync(path.join(f.output, '@taichuy/wiki')), false, 'on-demand Wiki must not be bundled');
  assert.deepEqual(receipt.packages.map(item => item.template_id), ['@taichuy/gateway-demo']);
});

test('image packager rejects an invalid release and mutable references', (t) => {
  const f = fixture(t, 0);
  const invalid = run('sh', [packager, f.source, f.sha, f.output], repoRoot);
  assert.notEqual(invalid.status, 0);
  assert.match(invalid.stderr, /invalid application template/);
  assert.equal(fs.existsSync(path.join(f.output, 'receipt.json')), false);
  const mutable = run('sh', [packager, f.source, 'main', f.output], repoRoot);
  assert.notEqual(mutable.status, 0);
});

test('remote packager falls back across in-flight unsigned HEAD commit but fails closed on tampered checksum', (t) => {
  const { createHash } = require('node:crypto');
  const f = fixture(t, 20);
  const templateDir = path.join(f.source, 'applications-demo/@taichuy/gateway-demo');
  const v20Sha256 = `sha256:${createHash('sha256').update(f.bytes).digest('hex')}`;
  const v20Url = 'https://github.com/test/official/releases/download/application-template-taichuy-gateway-demo-v20/taichuy-gateway-demo-v20.zip';
  const entry = {
    name: 'Demo',
    version: '20',
    source: { kind: 'application_template_release', metadata: { template_id: '@taichuy/gateway-demo', release_version: 20 } },
    checksum: v20Sha256,
    download_locator: { kind: 'https', locator: v20Url },
  };
  fs.writeFileSync(path.join(templateDir, 'catalog-entry.json'), `${JSON.stringify(entry, null, 2)}\n`);
  assert.equal(run('git', ['add', '.'], f.source).status, 0);
  assert.equal(run('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', 'commit', '-qm', 'publish signed v20'], f.source).status, 0);
  const signedV20Commit = run('git', ['rev-parse', 'HEAD'], f.source).stdout.trim();

  // Simulate export-application-template pushing v21 to main while catalog signing workflow is still running (catalog-entry.json removed).
  const v21Manifest = {
    schema_version: '1flowbase.portable-template/v1',
    release: { template_id: '@taichuy/gateway-demo', release_version: 21, name: 'Demo' },
    pages: [{ page_id: 'new' }], applications: [], data_models: [], plugins: [],
  };
  fs.writeFileSync(path.join(templateDir, 'manifest.json'), `${JSON.stringify(v21Manifest, null, 2)}\n`);
  fs.rmSync(path.join(templateDir, 'catalog-entry.json'));
  assert.equal(run('git', ['add', '-A'], f.source).status, 0);
  assert.equal(run('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', 'commit', '-qm', 'export v21 awaiting signing'], f.source).status, 0);
  const unsignedV21Commit = run('git', ['rev-parse', 'HEAD'], f.source).stdout.trim();

  const fakeBin = path.join(f.root, 'fake-bin');
  fs.mkdirSync(fakeBin, { recursive: true });
  const assetPath = path.join(f.root, 'v20.zip');
  fs.writeFileSync(assetPath, f.bytes);
  const curlShim = path.join(fakeBin, 'curl');
  fs.writeFileSync(curlShim, `#!/bin/sh\ncat "${assetPath}"\n`, { mode: 0o755 });

  const env = {
    ...process.env,
    PATH: `${fakeBin}:${process.env.PATH}`,
    GIT_CONFIG_COUNT: '1',
    GIT_CONFIG_KEY_0: `url.file://${f.source}.insteadOf`,
    GIT_CONFIG_VALUE_0: 'https://github.com/test/official.git',
  };
  const fallbackOut = path.join(f.root, 'fallback-out');
  const fallbackResult = spawnSync('sh', [packager, 'test/official', unsignedV21Commit, fallbackOut], { cwd: repoRoot, env, encoding: 'utf8' });
  assert.equal(fallbackResult.status, 0, fallbackResult.stderr);
  const receipt = JSON.parse(fs.readFileSync(path.join(fallbackOut, 'receipt.json'), 'utf8'));
  assert.equal(receipt.resolved_commit, signedV20Commit);
  assert.equal(receipt.packages[0].release_version, 20);
  assert.equal(fs.readFileSync(path.join(fallbackOut, '@taichuy/gateway-demo/template.zip'), 'utf8'), f.bytes);

  // Tampered commit where catalog-entry.json claims release_version 21 with wrong checksum MUST still fail closed.
  fs.writeFileSync(path.join(templateDir, 'catalog-entry.json'), `${JSON.stringify({
    ...entry,
    version: '21',
    source: { kind: 'application_template_release', metadata: { template_id: '@taichuy/gateway-demo', release_version: 21 } },
  }, null, 2)}\n`);
  assert.equal(run('git', ['add', '.'], f.source).status, 0);
  assert.equal(run('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', 'commit', '-qm', 'tampered v21'], f.source).status, 0);
  const tamperedCommit = run('git', ['rev-parse', 'HEAD'], f.source).stdout.trim();
  const tamperedOut = path.join(f.root, 'tampered-out');
  const tamperedResult = spawnSync('sh', [packager, 'test/official', tamperedCommit, tamperedOut], { cwd: repoRoot, env, encoding: 'utf8' });
  assert.notEqual(tamperedResult.status, 0);
  assert.match(tamperedResult.stderr, /release archive checksum mismatch/);
  assert.equal(fs.existsSync(path.join(tamperedOut, 'receipt.json')), false);
});

test('both API image targets inherit templates and compose passes the opt-out switch', () => {
  const dockerfile = fs.readFileSync(path.join(repoRoot, 'docker/api-server.Dockerfile'), 'utf8');
  assert.match(dockerfile, /COPY --from=application-template-bootstrap \/application-templates \/app\/api\/resources\/application-templates/);
  assert.match(dockerfile, /API_APPLICATION_TEMPLATE_ROOT=\/app\/api\/resources\/application-templates/);
  assert.match(dockerfile, /FROM runtime-base AS runtime\b/);
  assert.match(dockerfile, /FROM runtime-base AS runtime-prebuilt\b/);
  for (const file of ['docker-compose.yaml', 'docker-compose.dev.yaml', 'docker-compose.external-db.yaml']) {
    const source = fs.readFileSync(path.join(repoRoot, 'docker', file), 'utf8');
    assert.match(source, /API_APPLICATION_TEMPLATE_AUTO_UPDATE: \$\{API_APPLICATION_TEMPLATE_AUTO_UPDATE:-true\}/);
  }
});

test('API image and Compose default to the host-only jemalloc THP policy', () => {
  const image = fs.readFileSync(path.join(__dirname, '../../../../docker/api-server.Dockerfile'), 'utf8').replace(/\r\n/g, '\n');
  assert.match(image, /^ENV MALLOC_ARENA_MAX=8\nENV _RJEM_MALLOC_CONF="thp:never,background_thread:true"$/m);
  for (const file of ['docker-compose.yaml', 'docker-compose.dev.yaml', 'docker-compose.external-db.yaml']) {
    const compose = fs.readFileSync(path.join(__dirname, '../../../../docker', file), 'utf8').replace(/\r\n/g, '\n');
    const api = compose.split(/^  api:\s*$/m)[1].split(/^  \S/m)[0];
    assert.match(api, /^      _RJEM_MALLOC_CONF: \$\{API_JEMALLOC_CONF:-thp:never,background_thread:true\}$/m, file);
  }
});
