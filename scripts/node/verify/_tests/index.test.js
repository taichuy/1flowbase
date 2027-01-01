const test = require('node:test');
const assert = require('node:assert/strict');

const { buildRepoCommands, main } = require('../index.js');

test('verify preserves subcommand arguments and failure status across dispatch', async () => {
  for (const [command, owner, args] of [
    ['repo', 'runRepo', []],
    ['backend', 'runBackend', ['test', 'apps']],
    ['backend-consistency', 'runBackendConsistency', []],
    ['ci', 'runCi', []],
    ['coverage', 'runCoverage', ['backend']],
    ['state-protocols', 'runStateProtocols', ['--model', '1flowbase']],
    ['console-operation-registry-hygiene', 'runConsoleOperationRegistryHygiene', ['--compiled-inventory', 'tmp/compiled.json']],
  ]) {
    assert.equal(await main([command, ...args], {
      [`${owner}Impl`](received) { assert.deepEqual(received, args); return 17; },
    }), 17, command);
  }
});

test('verify index rejects unknown subcommands', async () => {
  for (const command of ['unknown', 'toString', '__proto__']) {
    await assert.rejects(() => main([command]), /Unknown verify command:/u);
  }
});

test('verify repo tooling target includes frontstage governance hygiene', () => {
  const commands = buildRepoCommands({
    repoRoot: '/repo-root',
    env: { PATH: process.env.PATH },
    target: 'tooling',
  });

  const command = commands.find(
    (item) => item.label === 'repo-frontstage-governance-hygiene'
  );

  assert.ok(command);
  assert.deepEqual(command.args, [
    '/repo-root/scripts/node/tooling.js',
    'frontstage-governance-hygiene',
  ]);
});

test('DV-F05 verify repo frontend includes the static dev experience gate', () => {
  const commands = buildRepoCommands({
    repoRoot: '/repo-root',
    env: { PATH: process.env.PATH },
    target: 'frontend',
  });

  const command = commands.find((item) => item.label === 'repo-dev-experience');
  assert.ok(command);
  assert.deepEqual(command.args, [
    '/repo-root/scripts/node/tooling.js',
    'dev-experience',
  ]);
});


test('three tiers reuse the existing scoped and release commands without layering full verify on PR', async () => {
  const { buildPrVerifyPlan } = require('../../gate-router/core.js');
  const options = { repoRoot: '/repo-root', env: { PATH: process.env.PATH } };
  const fast = buildRepoCommands({ ...options, target: 'level1' });
  assert.deepEqual(fast.at(-1).args.slice(1), ['scripts', 'gate-router', 'testing/resources', '.test.cjs', 'plugin-hygiene.test.js']);
  assert.deepEqual(fast.map(({ label }) => label), ['repo-hygiene', 'repo-i18n-hygiene',
    'repo-pagination-hygiene',
    'repo-vite-lazy-deps-gate', 'repo-backend-static', 'repo-backend-fmt', 'repo-fast-script-tests']);
  const pr = buildRepoCommands({ ...options, target: 'level2', plan: buildPrVerifyPlan({ changedFiles: ['web/app/src/shared/layout.tsx'] }) });
  assert.deepEqual(pr.map(({ label }) => label), ['repo-react-doctor-diff', 'repo-dev-experience', 'repo-vite-lazy-deps-gate', 'repo-frontend-pr']);
  const toolingPr = buildRepoCommands({ ...options, target: 'level2', plan: buildPrVerifyPlan({ changedFiles: ['scripts/node/tooling.js'] }) });
  assert.ok(toolingPr.some(({ label }) => label === 'repo-hygiene'));
  assert.ok(toolingPr.every(({ label }) => label !== 'repo-gate-router'));
  const ci = buildRepoCommands({ ...options, target: 'level3' });
  assert.deepEqual(ci.map(({ label }) => label), ['ci-verify-repo', 'ci-coverage-all']);
  await main(['level2', '--base-ref', 'a'.repeat(40)], { runRepoImpl(args) {
    assert.deepEqual(args, ['level2', '--base-ref', 'a'.repeat(40)]);
  } });
});
