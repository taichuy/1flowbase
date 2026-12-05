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

test('buildCommands targets backend consistency suites without workspace-wide reruns', () => {
  const commands = buildCommands({ cargoJobs: 4, cargoTestThreads: 1 });

  assert.equal(commands.length, BACKEND_CONSISTENCY_TARGETS.length - 2);
  assert.deepEqual(commands.flatMap(command => command.targets), BACKEND_CONSISTENCY_TARGETS);
  for (const command of commands) {
    assert.equal(command.command, 'cargo');
    assert.equal(command.cwd, 'api');
    assert.deepEqual(command.env, {
      CARGO_BUILD_JOBS: '4',
      CARGO_INCREMENTAL: '0',
    });
    assert.deepEqual(command.args.slice(0, 2), ['test', '-p']);
    assert.deepEqual(command.args.slice(3, 5), ['--jobs', '4']);
    const [target] = command.targets;
    assert.equal(command.args[2], target.packageName);
    if (command.targets.length > 1 && !target.filter) {
      assert.deepEqual(command.args.slice(5), ['--test', 'runtime_record_integration',
        '--test', 'orchestration_runtime_integration', '--', '--test-threads=1', '--format=pretty']);
    } else if (command.targets.length > 1) {
      assert.deepEqual(command.args.slice(5), ['--test', 'api_application', '--',
        '--test-threads=1', '--format=pretty', 'model_definition_routes', 'runtime_model_routes']);
    } else {
      assert.deepEqual(command.args.slice(5), [target.filter,
        ...(target.testTarget ? ['--test', target.testTarget] : []), '--', '--test-threads=1']);
    }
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
    capturedOptions.commands.flatMap(command => command.targets.map(target => target.label)),
    BACKEND_CONSISTENCY_TARGETS
      .filter((target) => target.group === 'storage')
      .map((target) => target.label)
  );
});

test('runBackendConsistencyCommandSequence writes per-target result evidence', () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-backend-consistency-results-'));
  let now = 1000;
  const commands = buildCommands({ cargoJobs: 2, cargoTestThreads: 1 }).slice(0, 2);

  const status = runBackendConsistencyCommandSequence({
    repoRoot,
    env: {},
    scope: 'verify-backend-consistency',
    commands,
    nowImpl: () => {
      now += 1250;
      return now;
    },
    spawnSyncImpl() {
      return {
        status: 0,
        stdout: 'test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s\n',
        stderr: '',
      };
    },
    writeStdout() {},
    writeStderr() {},
  });

  assert.equal(status, 0);

  const reportPath = path.join(
    repoRoot,
    'tmp',
    'test-governance',
    'backend-consistency-targets.json'
  );
  const report = JSON.parse(fs.readFileSync(reportPath, 'utf8'));

  assert.deepEqual(report.targets.map((target) => ({
    label: target.label,
    status: target.status,
    durationMs: target.durationMs,
    passedCount: target.passedCount,
    failedCount: target.failedCount,
  })), [
    {
      label: commands[0].label,
      status: 'passed',
      durationMs: 1250,
      passedCount: 3,
      failedCount: 0,
    },
    {
      label: commands[1].label,
      status: 'passed',
      durationMs: 1250,
      passedCount: 3,
      failedCount: 0,
    },
  ]);
});

test('runBackendConsistencyCommandSequence records failed and skipped target states', () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-backend-consistency-failure-'));
  const commands = buildCommands({ cargoJobs: 2, cargoTestThreads: 1 }).slice(0, 3);
  let callCount = 0;

  const status = runBackendConsistencyCommandSequence({
    repoRoot,
    env: {},
    scope: 'verify-backend-consistency',
    commands,
    nowImpl: () => 0,
    spawnSyncImpl() {
      callCount += 1;

      if (callCount === 1) {
        return {
          status: 0,
          stdout: 'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n',
          stderr: '',
        };
      }

      return {
        status: 101,
        stdout: 'test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s\n',
        stderr: 'error: test failed\n',
      };
    },
    writeStdout() {},
    writeStderr() {},
  });

  assert.equal(status, 101);
  assert.equal(callCount, 2);

  const report = JSON.parse(fs.readFileSync(path.join(
    repoRoot,
    'tmp',
    'test-governance',
    'backend-consistency-targets.json'
  ), 'utf8'));

  assert.deepEqual(report.targets.map((target) => ({
    status: target.status,
    passedCount: target.passedCount,
    failedCount: target.failedCount,
  })), [
    { status: 'passed', passedCount: 2, failedCount: 0 },
    { status: 'failed', passedCount: 1, failedCount: 1 },
    { status: 'skipped', passedCount: null, failedCount: null },
  ]);
});


test('consistency gates reject zero, ignored-only, absent, and contradictory execution summaries', () => {
  for (const stdout of [
    'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 91 filtered out;',
    'test result: ok. 0 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out;',
    'Finished compilation successfully',
    'test result: FAILED. 1 passed; 1 failed; 0 ignored;',
  ]) {
    const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'consistency-empty-'));
    const commands = buildCommands({ cargoJobs: 2, cargoTestThreads: 1 }).slice(0, 3);
    let calls = 0;
    let stderr = '';
    const status = runBackendConsistencyCommandSequence({
      repoRoot, env: {}, scope: 'empty-selection', commands,
      spawnSyncImpl() {
        calls += 1;
        return { status: 0, stdout, stderr: '' };
      },
      writeStdout() {}, writeStderr: (text) => { stderr += text; },
    });
    const report = JSON.parse(fs.readFileSync(path.join(repoRoot,
      'tmp/test-governance/backend-consistency-targets.json'), 'utf8'));
    assert.equal(status, 1);
    assert.equal(calls, 1, 'evidence failure must stop later consistency targets');
    assert.equal(report.targets[0].status, 'failed');
    assert.equal(report.targets[0].exitCode, 1);
    assert.deepEqual(report.targets.slice(1).map(target => ({
      status: target.status, exitCode: target.exitCode,
      durationMs: target.durationMs, passedCount: target.passedCount, failedCount: target.failedCount,
    })), Array.from({ length: 2 }, () => ({
      status: 'skipped', exitCode: null, durationMs: null, passedCount: null, failedCount: null,
    })));
    assert.match(stderr, /refusing empty consistency gate/u);
  }
});

test('migrated storage and API consistency suites use their real Cargo integration targets', () => {
  const targets = BACKEND_CONSISTENCY_TARGETS.filter((row) => row.testTarget);
  assert.deepEqual(targets.map((row) => [row.packageName, row.testTarget]), [
    ['control-plane-postgres-tests', 'runtime_record_integration'],
    ['control-plane-postgres-tests', 'orchestration_runtime_integration'],
    ['api-server', 'api_application'],
    ['api-server', 'api_application'],
    ['api-server', 'api_identity'],
    ['api-server', 'api_system_settings'],
    ['api-server', 'api_documentation'],
  ]);
  const repoRoot = path.resolve(__dirname, '../../../..');
  const manifest = fs.readFileSync(path.join(repoRoot,
    'api/crates/control-plane-postgres-tests/Cargo.toml'), 'utf8');
  for (const target of targets.filter((row) => row.packageName === 'control-plane-postgres-tests')) {
    assert.ok(manifest.includes(`name = "${target.testTarget}"`));
    const source = fs.readFileSync(path.join(repoRoot,
      `api/crates/control-plane-postgres-tests/tests/${target.testTarget}/mod.rs`), 'utf8');
    assert.match(source, /mod (?:crud|runtime_events);/u);
  }
  const apiManifest = fs.readFileSync(path.join(repoRoot, 'api/apps/api-server/Cargo.toml'), 'utf8');
  for (const nativeTarget of ['api_application', 'api_identity', 'api_system_settings', 'api_documentation']) {
    assert.ok(apiManifest.includes(`name = "${nativeTarget}"\npath = "tests/http/${nativeTarget}.rs"`));
    const source = fs.readFileSync(path.join(repoRoot,
      `api/apps/api-server/tests/http/${nativeTarget}.rs`), 'utf8');
    assert.ok(source.includes(`src/_tests/targets/${nativeTarget}.rs`));
  }
});


test('batched API receipts require each selector in the selected libtest binary', t => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'consistency-batch-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const commands = buildCommands({ group: 'api', cargoJobs: 2, cargoTestThreads: 1 }).slice(0, 2);
  const model = '_tests::application::model_definition_routes::external_mapping::create_external_model_and_field_mapping_keys';
  const runtime = '_tests::application::runtime_model_routes::api_key_access::runtime_model_routes_reject_legacy_data_model_api_key';
  const run = (rows, passed, failed = 0, binary = 'api_application', code = 0, verdict = failed ? 'FAILED' : 'ok') => {
    let calls = 0;
    const status = runBackendConsistencyCommandSequence({ repoRoot, env: {}, scope: 'batch', commands,
      spawnSyncImpl() {
        calls++;
        return calls === 1 ? { status: code,
          stderr: `     Running tests/http/${binary}.rs (target/debug/deps/${binary}-ab12)\n`,
          stdout: `running ${rows.length} tests\n${rows.map(([name, verdict]) => `test ${name} ... ${verdict}`).join('\n')}\ntest result: ${verdict}. ${passed} passed; ${failed} failed; ${rows.filter(([, v]) => v === 'ignored').length} ignored; 0 measured; 0 filtered out;\n`,
        } : { status: 0, stdout: 'test result: ok. 1 passed; 0 failed;', stderr: '' };
      }, writeStdout() {}, writeStderr() {},
    });
    const { targets } = JSON.parse(fs.readFileSync(path.join(repoRoot, 'tmp/test-governance/backend-consistency-targets.json')));
    assert.deepEqual(targets.map(row => row.label), BACKEND_CONSISTENCY_TARGETS.filter(row => row.group === 'api').slice(0, 3).map(row => row.label));
    assert.deepEqual(targets.slice(0, 2).map(row => row.durationMs), [null, null]);
    assert.equal(calls, status ? 1 : 2);
    assert.equal(targets[2].status, status ? 'skipped' : 'passed');
    return [status, ...targets.slice(0, 2).map(r => [r.status, r.passedCount, r.failedCount])];
  };
  const both = [[model, 'ok'], [runtime, 'ok']];
  assert.deepEqual(run(both, 2), [0, ['passed', 1, 0], ['passed', 1, 0]]);
  assert.deepEqual(run([[model, 'ok'], [runtime, 'ignored']], 1), [1, ['passed', 1, 0], ['failed', 0, 0]]);
  assert.equal(run(both, 2, 0, 'api_identity')[0], 1);
  assert.equal(run(both, 3)[0], 1);
  assert.equal(run(both, 2, 0, 'api_application', 0, 'FAILED')[0], 1);
  assert.equal(run([...both, both[0]], 3)[0], 1);
  assert.equal(run([...both, ['another_selector', 'ok']], 3)[0], 1);
  assert.equal(run([], 2)[0], 1);
  assert.deepEqual(run([[model, 'ok'], [runtime, 'FAILED']], 1, 1, 'api_application', 101),
    [101, ['failed', 1, 0], ['failed', 0, 1]]);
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
