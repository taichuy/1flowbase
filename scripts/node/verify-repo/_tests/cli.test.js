const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const { main } = require('../../verify-repo.js');

test('PR frontend propagates the combined contract and smoke suite failure', async () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'frontend-pr-contracts-'));
  try {
    const status = await main(['frontend-pr'], {
      repoRoot, env: {}, writeStdout() {}, writeStderr() {},
      spawnSyncImpl(_command, args) {
        return { status: args.at(-1) === 'pr' ? 1 : 0, stdout: '', stderr: '' };
      },
    });
    assert.equal(status, 1);
  } finally {
    fs.rmSync(repoRoot, { recursive: true, force: true });
  }
});

const tooling = [
  ...['repo-hygiene', 'i18n-hygiene', 'pagination-hygiene', 'data-contracts',
    'frontstage-governance-hygiene', 'security-risk'].map(name => `tooling.js ${name}`),
  'test.js scripts',
];
const frontendBase = ['tooling.js dev-experience', 'tooling.js vite-lazy-deps-gate'];
const frontend = [...frontendBase, 'test.js frontend full', 'test.js frontend page-regression'];
const backend = ['verify.js backend'];

for (const [target, expected] of Object.entries({
  all: [...tooling, ...frontend, ...backend], tooling, frontend, backend,
  'frontend-pr': [...frontendBase, 'test.js frontend pr'],
})) {
  test(`${target} executes only its required checks once, propagating the lock and advisories`, async t => {
    const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-verify-repo-'));
    t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
    const executed = [];
    const status = await main(target === 'all' ? [] : [target], {
      repoRoot, env: { ONEFLOWBASE_VERIFY_LOCK_TOKEN: 'chain-token' },
      writeStdout() {}, writeStderr() {},
      spawnSyncImpl(_command, [entry, ...args], { env }) {
        assert.equal(env.ONEFLOWBASE_VERIFY_LOCK_TOKEN, 'chain-token');
        assert.equal(path.dirname(entry), path.join(repoRoot, 'scripts', 'node'));
        const check = [path.basename(entry), ...args].join(' ');
        executed.push(check);
        return { status: 0, stdout: '', stderr: `warning: ${check} advisory\n` };
      },
    });
    assert.equal(status, 0);
    assert.deepEqual(executed.sort(), [...expected].sort());
    const scope = target === 'all' ? 'verify-repo' : `verify-repo-${target}`;
    const log = fs.readFileSync(path.join(repoRoot, 'tmp', 'test-governance', `${scope}.warnings.log`), 'utf8');
    for (const check of expected) assert.ok(log.includes(`warning: ${check} advisory`), check);
  });
}

test('main routes the repository gate through the heavy managed runner', async () => {
  let capturedOptions = null;

  const status = await main([], {
    repoRoot: '/repo-root',
    env: {},
    managedRunnerImpl(options) {
      capturedOptions = options;
      return 0;
    },
  });

  assert.equal(status, 0);
  assert.equal(capturedOptions.scope, 'verify-repo');
  assert.equal(capturedOptions.lockMode, 'heavy');
  assert.equal(capturedOptions.commandDisplay, 'node scripts/node/verify-repo.js');
});
