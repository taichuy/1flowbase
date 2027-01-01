const test = require('node:test');
const assert = require('node:assert/strict');

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const {
  BACKEND_CONSISTENCY_GROUPS,
  BACKEND_CONSISTENCY_TARGETS,
} = require('../../verify/index.js');
const {
  buildCommands,
  main,
  runBackendConsistencyCommandSequence,
} = require('../../cli/quality/verify-backend-consistency.js');

const options = { cargoJobs: 4, cargoTestThreads: 1 };

test('one Cargo run per owning package, selecting only declared binaries and filters', () => {
  const commands = buildCommands(options);
  assert.deepEqual(commands.map(c => c.args[2]), [...new Set(BACKEND_CONSISTENCY_TARGETS.map(t => t.packageName))]);
  for (const command of commands) {
    const pkg = command.args[2];
    const targets = BACKEND_CONSISTENCY_TARGETS.filter(t => t.packageName === pkg);
    assert.deepEqual(command.targets, targets);
    assert.equal(command.command, 'cargo');
    assert.equal(command.cwd, 'api');
    assert.equal(command.env.CARGO_BUILD_JOBS, '4');
    const binaries = new Set(targets.map(t => t.testTarget));
    assert.deepEqual(command.args, ['test', '-p', pkg, '--jobs', '4',
      ...[...binaries].flatMap(bin => bin ? ['--test', bin] : ['--lib']),
      '--', '--test-threads=1', '--format=pretty', ...new Set(targets.map(t => t.filter).filter(Boolean))]);
  }
});

test('buildCommands partitions the consistency inventory without overlap or omission', () => {
  const groupedLabels = BACKEND_CONSISTENCY_GROUPS.flatMap((group) => (
    buildCommands({ cargoJobs: 4, cargoTestThreads: 1, group })
      .flatMap(command => command.targets.map(target => target.label))
  ));

  assert.deepEqual(
    groupedLabels.slice().sort(),
    BACKEND_CONSISTENCY_TARGETS.map((target) => target.label).sort()
  );
  assert.equal(new Set(groupedLabels).size, BACKEND_CONSISTENCY_TARGETS.length);
});

test('main routes backend consistency through the heavy managed gate', async () => {
  let capturedOptions = null;

  const status = await main([], {
    repoRoot: '/repo-root',
    env: {},
    runtimeConfig: {
      backend: {
        cargoJobs: 2,
        cargoTestThreads: 1,
      },
      locks: {
        waitTimeoutMinutes: 30,
        waitTimeoutMs: 30 * 60 * 1000,
        pollIntervalMs: 5000,
      },
    },
    managedRunnerImpl(options) {
      capturedOptions = options;
      return 0;
    },
  });

  assert.equal(status, 0);
  assert.equal(capturedOptions.scope, 'verify-backend-consistency');
  assert.equal(capturedOptions.lockMode, 'heavy');
  assert.equal(capturedOptions.commandDisplay, 'node scripts/node/cli/quality/verify-backend-consistency.js');
  assert.deepEqual(
    capturedOptions.commands,
    buildCommands({ cargoJobs: 2, cargoTestThreads: 1 })
  );
});

test('main routes one consistency group through an independently reportable scope', async () => {
  let capturedOptions = null;

  const status = await main(['storage'], {
    repoRoot: '/repo-root',
    env: {},
    runtimeConfig: {
      backend: { cargoJobs: 2, cargoTestThreads: 1 },
      locks: { waitTimeoutMinutes: 30, waitTimeoutMs: 1_800_000, pollIntervalMs: 5000 },
    },
    managedRunnerImpl(options) {
      capturedOptions = options;
      return 0;
    },
  });

  assert.equal(status, 0);
  assert.equal(capturedOptions.scope, 'verify-backend-consistency-storage');
  assert.equal(
    capturedOptions.commandDisplay,
    'node scripts/node/cli/quality/verify-backend-consistency.js storage'
  );
  assert.deepEqual(
    capturedOptions.commands.flatMap(command => command.targets.map(target => target.label)).sort(),
    BACKEND_CONSISTENCY_TARGETS
      .filter((target) => target.group === 'storage')
      .map((target) => target.label).sort()
  );
});

function receipts(t, group, suites, code = 0) {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'consistency-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const commands = buildCommands({ ...options, group });
  const status = runBackendConsistencyCommandSequence({ repoRoot, env: {}, scope: 'batch', commands,
    spawnSyncImpl: (_, args) => {
      const rows = suites[args[2]];
      assert.ok(rows, `unexpected package: ${args[2]}`);
      return { status: code,
        stderr: rows.map(([bin]) => `     Running tests/${bin}.rs (target/debug/deps/${bin}-ab12)`).join('\n'),
        stdout: rows.map(([, names, failed = [], count = names.length, verdict = failed.length ? 'FAILED' : 'ok']) =>
          `running ${names.length + failed.length} tests\n` + names.map(name => `test ${name} ... ok\n`).join('') +
          failed.map(name => `test ${name} ... FAILED\n`).join('') +
          `test result: ${verdict}. ${count} passed; ${failed.length} failed;`).join('\n'),
      };
    }, writeStdout() {}, writeStderr() {},
  });
  const { targets } = JSON.parse(fs.readFileSync(path.join(repoRoot, 'tmp/test-governance/backend-consistency-targets.json')));
  assert.ok(targets.every(row => row.durationMs === null));
  return [status, ...targets.map(r => r.status)];
}

test('control library requires each selector, fails closed before launching the next package', t => {
  const names = BACKEND_CONSISTENCY_TARGETS.filter(row => row.packageName === 'control-plane').map(row => row.filter);
  const run = (...row) => receipts(t, 'control-runtime', { 'control-plane': [['control_plane', ...row]] });
  for (const missing of names) {
    const result = run(names.filter(n => n !== missing));
    assert.deepEqual(result, [1, ...names.map(n => n === missing ? 'failed' : 'passed'), 'skipped', 'skipped']);
  }
  for (const row of [[[]], [names, [], 0], [names, [], names.length, 'FAILED'], [[...names, names[0]]],
    [[...names, 'unrelated']], [names, ['state_transition_tests::failure']]]) {
    assert.equal(run(...row)[0], 1);
  }
});

test('API selectors must pass in their actual binaries, even when the same name passes elsewhere', t => {
  const app = ['api_application', ['model_definition_routes::create', 'runtime_model_routes::read']];
  const identity = ['api_identity', ['workspace_routes::read']];
  const docs = ['api_documentation', ['file_management_routes::docs']];
  const settings = ['api_system_settings', ['file_management_routes::create']];
  const run = (rows, code) => receipts(t, 'api', { 'api-server': rows }, code);
  assert.deepEqual(run([docs, identity, app, settings]), [0, ...Array(5).fill('passed')]);
  for (const wrong of [[], [docs], [['wrong_binary', settings[1]]], [[settings[0], []]], [[settings[0], identity[1]]]]) {
    assert.equal(run([app, identity, docs, ...wrong])[0], 1);
  }
  assert.deepEqual(run([docs, ['api_identity', [], ['workspace_routes::failure']]], 101),
    [101, 'skipped', 'skipped', 'failed', 'skipped', 'passed']);
});

test('whole storage binaries need independent nonzero receipts regardless of Cargo launch order', t => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'consistency-storage-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const commands = buildCommands({ group: 'storage', cargoJobs: 2, cargoTestThreads: 1 })
    .filter(command => command.targets[0].packageName === 'control-plane-postgres-tests');
  assert.equal(commands.length, 1);
  const [record, orchestration] = commands[0].targets.map(target => target.testTarget);
  function run(rows, code = 0) {
    const status = runBackendConsistencyCommandSequence({ repoRoot, env: {}, scope: 'storage', commands,
      spawnSyncImpl: () => ({ status: code,
        stderr: rows.map(([bin]) => `     Running tests/${bin}/mod.rs (target/debug/deps/${bin}-ab12)`).join('\n'),
        stdout: rows.map(([, passed, failed = 0]) => `running ${passed + failed} tests\n` +
          Array.from({ length: passed }, (_, i) => `test case${i} ... ok\n`).join('') +
          (failed ? 'test bad ... FAILED\n' : '') +
          `test result: ${failed ? 'FAILED' : 'ok'}. ${passed} passed; ${failed} failed;`).join('\n'),
      }), writeStdout() {}, writeStderr() {},
    });
    const { targets } = JSON.parse(fs.readFileSync(path.join(repoRoot, 'tmp/test-governance/backend-consistency-targets.json')));
    return [status, ...targets.map(t => [t.status, t.passedCount])];
  }
  assert.deepEqual(run([[orchestration, 2], [record, 1]]), [0, ['passed', 1], ['passed', 2]]);
  assert.deepEqual(run([[record, 3], [orchestration, 0]]), [1, ['passed', 3], ['failed', 0]]);
  assert.deepEqual(run([[orchestration, 2], [record, 0, 1]], 101), [101, ['failed', 0], ['passed', 2]]);
  assert.deepEqual(run([[orchestration, 1, 1]], 101), [101, ['skipped', null], ['failed', 1]]);
  for (const other of [[], [[record, 1]], [['wrong_binary', 1]]]) {
    assert.equal(run([[record, 1], ...other])[0], 1);
  }
});
