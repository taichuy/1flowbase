const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const {
  parseCliArgs,
  buildFrontendCommand,
  buildFrontendPageRuntimeCommand,
  collectFrontendCoverageFailures,
  buildBackendCleanupCommands,
  buildBackendCommands,
  collectBackendCoverageFailures,
  ensureCargoLlvmCovInstalled,
  main,
} = require('../../verify-coverage.js');
const {
  backendThresholds,
} = require('../../testing/coverage-thresholds.js');

function expectedBackendCoverageCommands({ repoRoot, entry, cargoParallelism, cargoTestThreads }) {
  const usesNextest = entry.key === 'api-server';
  const baseCommand = {
    label: `backend-coverage-${entry.key}`,
    command: 'cargo',
    args: [
      'llvm-cov',
      ...(usesNextest ? ['nextest'] : []),
      '--package',
      entry.packageName,
      '--no-clean',
      '--json',
      '--summary-only',
      '--output-path',
      `${repoRoot}/tmp/test-governance/coverage/backend/${entry.key}.json`,
      ...(usesNextest
        ? ['--test-threads', String(cargoTestThreads), '--no-fail-fast', '--no-tests=fail']
        : ['--', `--test-threads=${cargoTestThreads}`]),
    ],
    cwd: 'api',
    env: {
      CARGO_BUILD_JOBS: String(cargoParallelism),
      CARGO_INCREMENTAL: '0',
      ...(usesNextest || entry.key === 'control-plane'
        ? { CARGO_PROFILE_TEST_DEBUG: '0' }
        : {}),
    },
  };
  if (entry.key !== 'control-plane') {
    if (entry.key === 'storage-postgres') {
      return [
        baseCommand,
        {
          ...baseCommand,
          label: 'backend-coverage-storage-postgres-control-plane-integration',
          args: [
            'llvm-cov',
            '--package',
            entry.packageName,
            '--package',
            'control-plane-postgres-tests',
            '--exclude-from-report',
            'control-plane-postgres-tests',
            '--test', 'mcp_instance_copy',
            '--test', 'mcp_management_integration',
            '--test', 'file_management_backup_integration',
            '--test', 'i18n_catalog_integration',
            '--test', 'role_policy_integration',
            '--test', 'plugin_network_integration',
            '--test', 'runtime_record_integration',
            '--test', 'network_egress_integration',
            '--test', 'orchestration_runtime_integration',
            '--test', 'role_console_policy_integration',
            '--no-clean',
            '--json',
            '--summary-only',
            '--output-path',
            `${repoRoot}/tmp/test-governance/coverage/backend/${entry.key}.json`,
            '--',
            `--test-threads=${cargoTestThreads}`,
          ],
        },
      ];
    }
    return [baseCommand, {
      ...baseCommand,
      label: `backend-coverage-${entry.key}-doc-tests`,
      args: ['test', '--package', entry.packageName, '--doc', '--', `--test-threads=${cargoTestThreads}`],
    }].filter((command) => command === baseCommand || ['orchestration-runtime', 'runtime-extension-host'].includes(entry.key));
  }

  const outputPath = `${repoRoot}/tmp/test-governance/coverage/backend/control-plane.json`;
  const integrationCommand = (label, packageName, { filter, testTarget }) => ({
    ...baseCommand,
    label,
    env: baseCommand.env,
    args: [
      'llvm-cov',
      '--package',
      'control-plane',
      '--package',
      packageName,
      '--exclude-from-report',
      packageName,
      ...(testTarget ? ['--test', testTarget] : []),
      '--no-clean',
      '--json',
      '--summary-only',
      '--output-path',
      outputPath,
      '--',
      ...(filter ? [filter] : []),
      `--test-threads=${cargoTestThreads}`,
    ],
  });

  return [
    { ...baseCommand, label: 'backend-coverage-control-plane-tests' },
    integrationCommand(
      'backend-coverage-control-plane-mcp-management-integration',
      'control-plane-postgres-tests',
      { testTarget: 'mcp_management_integration' }
    ),
    integrationCommand(
      'backend-coverage-control-plane-ui-management-integration',
      'storage-durable-postgres',
      { filter: 'ui_management_repository_tests' }
    ),
    integrationCommand(
      'backend-coverage-control-plane-mcp-routes-integration',
      'api-server',
      { filter: 'mcp_management_routes' }
    ),
    integrationCommand(
      'backend-coverage-control-plane-ui-routes-integration',
      'api-server',
      { filter: 'ui_management_routes' }
    ),
    {
      ...baseCommand,
      label: 'backend-coverage-control-plane-doc-tests',
      args: ['test', '--package', 'control-plane', '--doc', '--', `--test-threads=${cargoTestThreads}`],
    },
  ];
}

test('parseCliArgs defaults to all coverage gates', () => {
  assert.deepEqual(parseCliArgs([]), { help: false, target: 'all' });
});

test('parseCliArgs accepts a single backend coverage package', () => {
  assert.deepEqual(parseCliArgs(['backend', 'storage-postgres']), {
    help: false,
    target: 'backend',
    backendKeys: ['storage-postgres'],
  });
});

test('buildFrontendCommand runs Vitest coverage through the app package', () => {
  const repoRoot = '/repo-root';

  assert.deepEqual(buildFrontendCommand({ repoRoot }), {
    label: 'frontend-coverage',
    command: 'pnpm',
    args: ['--dir', 'web/app', 'test:coverage'],
    cwd: repoRoot,
  });
});

test('buildFrontendPageRuntimeCommand runs page runtime package coverage', () => {
  const repoRoot = '/repo-root';

  assert.deepEqual(buildFrontendPageRuntimeCommand({ repoRoot }), {
    label: 'frontend-page-runtime-coverage',
    command: 'pnpm',
    args: [
      '--dir',
      'web/packages/page-runtime',
      'exec',
      'vitest',
      'run',
      '--coverage',
      '--coverage.reporter=json-summary',
      '--coverage.reportsDirectory=../../../tmp/test-governance/coverage/frontend/page-runtime',
    ],
    cwd: repoRoot,
  });
});

test('collectFrontendCoverageFailures only checks configured high-risk prefixes', () => {
  const summary = {
    total: {
      lines: { pct: 91 },
      functions: { pct: 90 },
      statements: { pct: 92 },
      branches: { pct: 80 },
    },
    '/repo/web/app/src/features/agent-flow/pages/AgentFlowEditorPage.tsx': {
      lines: { pct: 74 },
      functions: { pct: 73 },
      statements: { pct: 71 },
      branches: { pct: 59 },
    },
    '/repo/web/app/src/features/settings/components/RolePermissionPanel.tsx': {
      lines: { pct: 68 },
      functions: { pct: 67 },
      statements: { pct: 68 },
      branches: { pct: 52 },
    },
    '/repo/web/app/src/features/dashboard/pages/DashboardPage.tsx': {
      lines: { pct: 10 },
      functions: { pct: 10 },
      statements: { pct: 10 },
      branches: { pct: 10 },
    },
    '/repo/web/app/packages/page-runtime/src/index.ts': {
      lines: { pct: 90 },
      functions: { pct: 90 },
      statements: { pct: 90 },
      branches: { pct: 90 },
    },
  };

  assert.deepEqual(collectFrontendCoverageFailures(summary), []);
});

test('collectFrontendCoverageFailures compares the two-decimal percentage reported by the gate', () => {
  const coveredFunctions = 1304;
  const totalFunctions = 2415;
  const summary = {
    '/repo/web/app/src/features/settings/components/UiManagementPanel.tsx': {
      lines: { covered: 56, total: 100, pct: 56 },
      functions: {
        covered: coveredFunctions,
        total: totalFunctions,
        pct: (coveredFunctions / totalFunctions) * 100,
      },
      statements: { covered: 55, total: 100, pct: 55 },
      branches: { covered: 46, total: 100, pct: 46 },
    },
  };

  assert.equal((coveredFunctions / totalFunctions) * 100 < 54, true);
  assert.equal(((coveredFunctions / totalFunctions) * 100).toFixed(2), '54.00');
  assert.deepEqual(
    collectFrontendCoverageFailures(summary).filter(
      (failure) => failure.key === 'settings'
    ),
    []
  );
});

test('buildBackendCommands preserves complete coverage suites and owned doctests', () => {
  const repoRoot = '/repo-root';

  assert.deepEqual(
    buildBackendCommands({ repoRoot, cargoParallelism: 4, cargoTestThreads: 2 }),
    backendThresholds.flatMap((entry) => expectedBackendCoverageCommands({
      repoRoot,
      entry,
      cargoParallelism: 4,
      cargoTestThreads: 2,
    }))
  );
});

test('buildBackendCommands can restrict backend coverage to one package', () => {
  const repoRoot = '/repo-root';

  assert.deepEqual(
    buildBackendCommands({
      repoRoot,
      cargoParallelism: 4,
      cargoTestThreads: 2,
      backendKeys: ['api-server'],
    }).map((command) => command.label),
    ['backend-coverage-api-server']
  );
});

test('buildBackendCleanupCommands removes stale workspace instrumentation', () => {
  assert.deepEqual(buildBackendCleanupCommands(), [
    {
      label: 'backend-coverage-clean',
      command: 'cargo',
      args: ['llvm-cov', 'clean', '--workspace'],
      cwd: 'api',
    },
  ]);
});

test('collectBackendCoverageFailures compares line coverage per package only', () => {
  const summaries = {
    ...Object.fromEntries(backendThresholds.map((entry) => [
      entry.key,
      { data: [{ totals: { lines: { percent: 100 } } }] },
    ])),
  };
  summaries['api-server'] = {
    data: [{
      totals: { lines: { percent: 30 } },
      files: [
        {
          filename: '/repo/api/apps/api-server/src/lib.rs',
          summary: { lines: { count: 100, covered: 61 } },
        },
        {
          filename: '/repo/api/crates/storage/durable/postgres/src/lib.rs',
          summary: { lines: { count: 100, covered: 0 } },
        },
      ],
    }],
  };

  assert.deepEqual(collectBackendCoverageFailures(summaries), []);
});

test('ensureCargoLlvmCovInstalled throws an actionable error when the cargo subcommand is absent', () => {
  assert.throws(
    () => ensureCargoLlvmCovInstalled(() => ({ status: 101, stdout: '', stderr: 'no such command: llvm-cov' })),
    /cargo llvm-cov is required/u
  );
});

test('main cleans llvm-cov artifacts before and after backend coverage runs', async () => {
  const calls = [];
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-verify-coverage-'));

  const status = await main(['backend'], {
    repoRoot,
    env: {},
    runtimeConfig: {
      backend: {
        cargoJobs: 2,
        cargoTestThreads: 4,
      },
      locks: {
        waitTimeoutMinutes: 30,
        waitTimeoutMs: 30 * 60 * 1000,
        pollIntervalMs: 5000,
      },
    },
    writeStdout() {},
    writeStderr() {},
    preflightSpawnSyncImpl() {
      return { status: 0, stdout: '', stderr: '' };
    },
    spawnSyncImpl(command, args, options) {
      calls.push({ command, args, options });
      return { status: 0, stdout: args[1] === 'clean' ? '' : 'test result: ok. 1 passed; 0 failed;', stderr: '' };
    },
    readFileSyncImpl(filePath) {
      return JSON.stringify({ data: [{ totals: { lines: { percent: 100 } } }] });
    },
  });

  assert.equal(status, 0);
  assert.deepEqual(
    calls.map((call) => call.args),
    [
      ['llvm-cov', 'clean', '--workspace'],
      ...backendThresholds.flatMap((entry) => expectedBackendCoverageCommands({
        repoRoot,
        entry,
        cargoParallelism: 2,
        cargoTestThreads: 4,
      }).map((command) => command.args)),
      ['llvm-cov', 'clean', '--workspace'],
    ]
  );
});

test('main routes backend coverage through the heavy lock and uses configured backend jobs', async () => {
  let capturedOptions = null;
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-verify-coverage-managed-'));

  const status = await main(['backend'], {
    repoRoot,
    env: {},
    runtimeConfig: {
      backend: {
        cargoJobs: 3,
        cargoTestThreads: 1,
      },
      locks: {
        waitTimeoutMinutes: 30,
        waitTimeoutMs: 30 * 60 * 1000,
        pollIntervalMs: 5000,
      },
    },
    preflightSpawnSyncImpl() {
      return { status: 0, stdout: '', stderr: '' };
    },
    managedRunnerImpl(options) {
      capturedOptions = options;
      return 0;
    },
    readFileSyncImpl() {
      return JSON.stringify({ data: [{ totals: { lines: { percent: 100 } } }] });
    },
  });

  assert.equal(status, 0);
  assert.equal(capturedOptions.lockMode, 'heavy');
  assert.equal(capturedOptions.runtimeConfig.backend.cargoJobs, 3);
  assert.deepEqual(
    capturedOptions.commands[0].args,
    ['llvm-cov', 'clean', '--workspace']
  );
  assert.match(capturedOptions.commands[1].args.join(' '), /--package control-plane/u);
  assert.equal(capturedOptions.commands[1].env.CARGO_BUILD_JOBS, '3');
  assert.equal(capturedOptions.commands[1].args.at(-1), '--test-threads=1');
});

test('main writes coverage summary output under tmp/test-governance', async () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-verify-coverage-log-'));

  const status = await main(['frontend'], {
    repoRoot,
    env: {},
    runtimeConfig: {
      backend: {
        cargoJobs: 2,
        cargoTestThreads: 4,
      },
      locks: {
        waitTimeoutMinutes: 30,
        waitTimeoutMs: 30 * 60 * 1000,
        pollIntervalMs: 5000,
      },
    },
    spawnSyncImpl() {
      return {
        status: 0,
        stdout: 'frontend coverage run complete\n',
        stderr: 'coverage advisory\n',
      };
    },
    readFileSyncImpl() {
      return JSON.stringify({
        total: {
          lines: { pct: 100 },
          functions: { pct: 100 },
          statements: { pct: 100 },
          branches: { pct: 100 },
        },
        [`${repoRoot}/web/app/src/features/agent-flow/pages/AgentFlowEditorPage.tsx`]: {
          lines: { pct: 100 },
          functions: { pct: 100 },
          statements: { pct: 100 },
          branches: { pct: 100 },
        },
        [`${repoRoot}/web/app/src/features/settings/components/RolePermissionPanel.tsx`]: {
          lines: { pct: 100 },
          functions: { pct: 100 },
          statements: { pct: 100 },
          branches: { pct: 100 },
        },
        [`${repoRoot}/web/app/packages/page-runtime/src/index.ts`]: {
          lines: { pct: 100 },
          functions: { pct: 100 },
          statements: { pct: 100 },
          branches: { pct: 100 },
        },
      });
    },
    writeStdout() {},
    writeStderr() {},
  });

  assert.equal(status, 0);
  const summaryLogPath = path.join(repoRoot, 'tmp', 'test-governance', 'coverage-summary.log');
  const warningLogPath = path.join(
    repoRoot,
    'tmp',
    'test-governance',
    'verify-coverage-frontend.warnings.log'
  );
  assert.equal(fs.existsSync(summaryLogPath), true);
  assert.match(fs.readFileSync(summaryLogPath, 'utf8'), /frontend coverage run complete/u);
  assert.match(fs.readFileSync(summaryLogPath, 'utf8'), /Coverage thresholds passed/u);
  assert.equal(fs.existsSync(warningLogPath), true);
  assert.match(fs.readFileSync(warningLogPath, 'utf8'), /coverage advisory/u);
});

test('main merges page runtime package coverage into frontend thresholds', async () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-verify-coverage-page-runtime-'));
  const calls = [];
  let stdout = '';

  function writeSummary(relativePath, summary) {
    const filePath = path.join(repoRoot, relativePath);
    fs.mkdirSync(path.dirname(filePath), { recursive: true });
    fs.writeFileSync(filePath, `${JSON.stringify(summary, null, 2)}\n`, 'utf8');
  }

  const status = await main(['frontend'], {
    repoRoot,
    env: {},
    runtimeConfig: {
      backend: {
        cargoJobs: 2,
        cargoTestThreads: 4,
      },
      locks: {
        waitTimeoutMinutes: 30,
        waitTimeoutMs: 30 * 60 * 1000,
        pollIntervalMs: 5000,
      },
    },
    spawnSyncImpl(command, args) {
      calls.push({ command, args });

      if (args.includes('web/app')) {
        writeSummary('tmp/test-governance/coverage/frontend/coverage-summary.json', {
          total: {
            lines: { pct: 100 },
            functions: { pct: 100 },
            statements: { pct: 100 },
            branches: { pct: 100 },
          },
          [`${repoRoot}/web/app/src/features/agent-flow/pages/AgentFlowEditorPage.tsx`]: {
            lines: { pct: 100 },
            functions: { pct: 100 },
            statements: { pct: 100 },
            branches: { pct: 100 },
          },
          [`${repoRoot}/web/app/src/features/settings/components/RolePermissionPanel.tsx`]: {
            lines: { pct: 100 },
            functions: { pct: 100 },
            statements: { pct: 100 },
            branches: { pct: 100 },
          },
        });
      }

      if (args.includes('web/packages/page-runtime')) {
        writeSummary('tmp/test-governance/coverage/frontend/page-runtime/coverage-summary.json', {
          total: {
            lines: { pct: 100 },
            functions: { pct: 100 },
            statements: { pct: 100 },
            branches: { pct: 100 },
          },
          [`${repoRoot}/web/packages/page-runtime/src/index.ts`]: {
            lines: { pct: 100 },
            functions: { pct: 100 },
            statements: { pct: 100 },
            branches: { pct: 100 },
          },
        });
      }

      return { status: 0, stdout: '', stderr: '' };
    },
    writeStdout(text) {
      stdout += text;
    },
    writeStderr() {},
  });

  assert.equal(status, 0);
  assert.deepEqual(
    calls.map((call) => call.args.slice(0, 2)),
    [
      ['--dir', 'web/app'],
      ['--dir', 'web/packages/page-runtime'],
    ]
  );
  assert.match(stdout, /Coverage thresholds passed for frontend/u);
});

test('dedicated warm target clears only profiles; unknown or interrupted builds need workspace cleanup', (t) => {
  const { beginCacheRun } = require('../../verify/coverage-cache.js');
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'cov-cache-'));
  t.after(() => fs.rmSync(root, {recursive:true, force:true}));
  const first = beginCacheRun(root, 'state1');
  assert.equal(first.profilesOnly, false);
  first.success();
  assert.equal(beginCacheRun(root, 'state1').profilesOnly, true);
  assert.equal(beginCacheRun(root, 'state1').profilesOnly, false);
  first.success();
  assert.equal(beginCacheRun(root, 'state2').profilesOnly, false);
});

test('keep-cache switches to profile-only pre-clean only after a completed run for the same identity', async (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'cov-cache-cycle-'));
  t.after(() => fs.rmSync(root, {recursive:true, force:true}));
  let identity = 'one';
  const clean = [];
  const deps = {
    repoRoot:root, env:{CARGO_TARGET_DIR:path.join(root,'target')},
    coverageIdentityImpl:() => identity,
    preflightSpawnSyncImpl:() => ({status:0}),
    runtimeConfig:{backend:{cargoJobs:1,cargoTestThreads:1}},
    managedRunnerImpl:(opts) => opts.runCommandSequenceImpl(opts),
    spawnSyncImpl(_cmd,args) {
      if (args[1] === 'clean') clean.push(args.slice(2));
      return {status:0,stdout:'test result: ok. 1 passed; 0 failed;',stderr:''};
    },
    writeStdout(){}, writeStderr(){},
    readFileSyncImpl:() => JSON.stringify({data:[{totals:{lines:{percent:100}}}]}),
  };
  for (identity of ['one','one','two']) assert.equal(await main(['backend','storage-postgres','--keep-cache'],deps),0);
  assert.deepEqual(clean,[['--workspace'],['--profraw-only'],['--workspace']]);
});
