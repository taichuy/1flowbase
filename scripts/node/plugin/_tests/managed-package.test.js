const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { createPluginPackage } = require('../package');

test('managed Windows artifacts include settings source and rewrite every matching binding entry', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'managed-package-'));
  try {
    const plugin = path.join(root, 'plugin');
    fs.mkdirSync(path.join(plugin, 'ui'), { recursive: true });
    fs.writeFileSync(path.join(plugin, 'manifest.yaml'), `manifest_version: 2
plugin_id: fixture
version: 0.1.0
vendor: Fixture
contract_version: 1flowbase.extension-bus/v1
runtime:
  protocol: stdio_json_multiplex_v1
  entry: bin/worker
managed:
  execution_bindings:
    - contribution_id: fixture.list
      runtime:
        protocol: stdio_json_multiplex_v1
        entry: bin/worker
    - contribution_id: fixture.other
      runtime:
        protocol: stdio_json
        entry: bin/other
`);
    fs.writeFileSync(path.join(plugin, 'ui/settings.tsx'), 'export default () => null;');
    fs.mkdirSync(path.join(plugin, 'ui/_assets'), { recursive: true });
    fs.writeFileSync(path.join(plugin, 'ui/_assets/terminal.js'), 'export const Terminal = {};');
    fs.writeFileSync(path.join(plugin, 'ui/_assets/terminal.css'), '.terminal {}');
    fs.mkdirSync(path.join(plugin, 'ui/node_modules/@xterm/xterm'), { recursive: true });
    fs.writeFileSync(path.join(plugin, 'ui/node_modules/@xterm/xterm/package.json'), '{}');
    fs.mkdirSync(path.join(plugin, 'ui/.npm/_cacache'), { recursive: true });
    fs.writeFileSync(path.join(plugin, 'ui/.npm/_cacache/cache'), 'DEV CACHE');
    fs.mkdirSync(path.join(plugin, 'src'));
    fs.writeFileSync(path.join(plugin, 'src/main.rs'), 'PRIVATE BUSINESS SOURCE');
    const binary = path.join(root, 'worker.exe');
    fs.writeFileSync(binary, 'fixture-binary');
    const artifact = createPluginPackage(plugin, path.join(root, 'out'), { runtimeBinaryFile: binary, targetTriple: 'x86_64-pc-windows-msvc' });
    const entries = spawnSync('tar', ['-tzf', artifact.packageFile], { encoding: 'utf8' });
    assert.equal(entries.status, 0);
    assert.match(entries.stdout, /ui\/settings.tsx/);
    assert.doesNotMatch(entries.stdout, /src\/main.rs/);
    assert.doesNotMatch(entries.stdout, /node_modules|\.npm/);
    assert.match(entries.stdout, /ui\/_assets\/terminal.js/);
    assert.match(entries.stdout, /ui\/_assets\/terminal.css/);
    const manifest = spawnSync('tar', ['-xOzf', artifact.packageFile, './manifest.yaml'], { encoding: 'utf8' });
    assert.equal(manifest.status, 0);
    assert.equal((manifest.stdout.match(/entry: bin\/worker.exe/g) || []).length, 2);
    assert.match(manifest.stdout, /entry: bin\/other\n/);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('CLI packages a static declarative extension as a checksummed noarch archive', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'static-package-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const plugin = path.join(root, 'fixture');
  const out = path.join(root, 'out');
  fs.cpSync(path.resolve(__dirname, '../../../../api/plugins/fixtures/acme.shell-surface'), plugin, { recursive: true });
  for (const name of ['i18n/en.json', 'README.zh.md', 'LICENSE.txt']) {
    fs.mkdirSync(path.dirname(path.join(plugin, name)), { recursive: true });
    fs.writeFileSync(path.join(plugin, name), name);
  }
  const manifest = path.join(plugin, 'manifest.yaml');
  fs.writeFileSync(manifest, fs.readFileSync(manifest, 'utf8')
    .replace(/^execution_mode: declarative_only$/m, "execution_mode: 'declarative_only' # no native process"));
  const run = spawnSync(process.execPath, [require.resolve('../cli'), 'package', plugin, '--out', out], { encoding: 'utf8' });
  assert.equal(run.status, 0, run.stderr);
  const archive = fs.readdirSync(out).find(name => name.endsWith('@noarch.tar.gz'));
  assert.ok(archive);
  const digest = require('node:crypto').createHash('sha256').update(fs.readFileSync(path.join(out, archive))).digest('hex');
  assert.equal(fs.readFileSync(path.join(out, `${archive}.sha256`), 'utf8'), `${digest}  ${archive}\n`);
  const entries = spawnSync('tar', ['-tzf', path.join(out, archive)], { encoding: 'utf8' });
  assert.equal(entries.status, 0);
  const memberLines = entries.stdout.split(/\r?\n/);
  for (const name of ['manifest.yaml', 'ui/overlay.tsx', 'i18n/en.json', 'README.zh.md', 'LICENSE.txt']) {
    assert.ok(memberLines.includes(`./${name}`) || memberLines.includes(name));
  }
  assert.doesNotMatch(entries.stdout, /\.\/bin\//);
});

test('packager enforces canonical _assets/icon.svg path when manifest declares icon', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'icon-contract-package-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const plugin = path.join(root, 'fixture');
  const out = path.join(root, 'out');
  fs.cpSync(path.resolve(__dirname, '../../../../api/plugins/fixtures/acme.shell-surface'), plugin, { recursive: true });
  const manifestPath = path.join(plugin, 'manifest.yaml');
  const baseManifest = fs.readFileSync(manifestPath, 'utf8');

  // Non-canonical icon path is rejected
  fs.writeFileSync(manifestPath, `${baseManifest}\nicon: icon.svg\n`);
  assert.throws(() => createPluginPackage(plugin, out), /_assets\/icon\.svg/);

  // Canonical icon path without physical _assets/icon.svg is rejected
  fs.writeFileSync(manifestPath, `${baseManifest}\nicon: _assets/icon.svg\n`);
  assert.throws(() => createPluginPackage(plugin, out), /缺少 _assets\/icon\.svg/);

  // Canonical icon path with physical _assets/icon.svg succeeds and packs _assets/icon.svg
  fs.mkdirSync(path.join(plugin, '_assets'), { recursive: true });
  fs.writeFileSync(path.join(plugin, '_assets/icon.svg'), '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"/>\n');
  const artifact = createPluginPackage(plugin, out);
  const entries = spawnSync('tar', ['-tzf', artifact.packageFile], { encoding: 'utf8' });
  assert.equal(entries.status, 0);
  const iconMembers = entries.stdout.split(/\r?\n/);
  assert.ok(iconMembers.includes('./_assets/icon.svg') || iconMembers.includes('_assets/icon.svg'));
});
