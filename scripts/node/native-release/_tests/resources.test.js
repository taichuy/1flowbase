'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { prepareResources, resolveBootstrapReferences } = require('../resources.js');

const repoRoot = path.resolve(__dirname, '../../../..');

test('resolveBootstrapReferences queries upstream main HEAD once for shared official repository', () => {
  const latestSha = 'a'.repeat(40);
  const calls = [];
  const runCommand = (program, args) => {
    calls.push([program, ...args]);
    return `${latestSha}\trefs/heads/main\n`;
  };

  const resolved = resolveBootstrapReferences({ repoRoot, env: {}, runCommand });

  assert.equal(resolved.pricingRepository, 'taichuy/1flowbase-official-plugins');
  assert.equal(resolved.templateRepository, 'taichuy/1flowbase-official-plugins');
  assert.equal(resolved.pricingRef, latestSha);
  assert.equal(resolved.templateRef, latestSha);
  assert.deepEqual(calls, [[
    'git',
    'ls-remote',
    '--exit-code',
    'https://github.com/taichuy/1flowbase-official-plugins.git',
    'refs/heads/main',
  ]]);
});

test('resolveBootstrapReferences honors explicit 40-hex env overrides and rejects mutable names', () => {
  const pinnedPricing = '1'.repeat(40);
  const pinnedTemplate = '2'.repeat(40);
  let called = false;
  const runCommand = () => {
    called = true;
    throw new Error('must not query remote when both refs are explicitly provided');
  };

  const resolved = resolveBootstrapReferences({
    repoRoot,
    env: { MODEL_PRICING_REF: pinnedPricing, APPLICATION_TEMPLATE_REF: pinnedTemplate },
    runCommand,
  });

  assert.equal(called, false);
  assert.equal(resolved.pricingRef, pinnedPricing);
  assert.equal(resolved.templateRef, pinnedTemplate);

  assert.throws(
    () => resolveBootstrapReferences({ repoRoot, env: { APPLICATION_TEMPLATE_REF: 'main' }, runCommand }),
    /40-character commit SHA/i,
  );
});

test('resolveBootstrapReferences resolves localRepository HEAD when verifying a local plugin checkout', (t) => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'native-resources-local-'));
  t.after(() => fs.rmSync(temp, { recursive: true, force: true }));
  assert.equal(spawnSync('git', ['init', '-q'], { cwd: temp }).status, 0);
  fs.writeFileSync(path.join(temp, 'README.md'), 'fixture\n');
  assert.equal(spawnSync('git', ['add', '.'], { cwd: temp }).status, 0);
  assert.equal(spawnSync('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', 'commit', '-qm', 'init'], { cwd: temp }).status, 0);
  const localHead = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: temp, encoding: 'utf8' }).stdout.trim();

  const resolved = resolveBootstrapReferences({ repoRoot, env: {}, localRepository: temp });
  assert.equal(resolved.pricingRef, localHead);
  assert.equal(resolved.templateRef, localHead);
  assert.equal(typeof prepareResources, 'function');
});

test('CLI --resolve-github-output writes GitHub Actions outputs and rejects unknown flags', (t) => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'native-resources-cli-'));
  t.after(() => fs.rmSync(temp, { recursive: true, force: true }));
  const ghOutput = path.join(temp, 'github-output.txt');
  const scriptPath = path.join(repoRoot, 'scripts/node/native-release/resources.js');
  const sha = 'c'.repeat(40);

  const ok = spawnSync(process.execPath, [scriptPath, '--resolve-github-output'], {
    encoding: 'utf8',
    env: {
      ...process.env,
      GITHUB_OUTPUT: ghOutput,
      MODEL_PRICING_REF: sha,
      APPLICATION_TEMPLATE_REF: sha,
    },
  });
  assert.equal(ok.status, 0, ok.stderr);
  const written = fs.readFileSync(ghOutput, 'utf8');
  assert.match(written, new RegExp(`^pricing_commit=${sha}$`, 'm'));
  assert.match(written, new RegExp(`^template_commit=${sha}$`, 'm'));

  const unknownFlag = spawnSync(process.execPath, [scriptPath, '--unknown-flag'], { encoding: 'utf8' });
  assert.notEqual(unknownFlag.status, 0);
  assert.match(unknownFlag.stderr, /Usage:/);
});
