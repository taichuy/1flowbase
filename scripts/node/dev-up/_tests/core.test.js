const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('path');

const {
  DEFAULT_STARTUP_TIMEOUT_MS,
  buildDevDatabaseMaintenanceHintLines,
  configurePostgresToolchain,
  getMiddlewareAction,
  parseCliArgs,
  shouldManageDocker,
  shouldShowDevDatabaseMaintenanceHint,
  selectServiceKeys,
  getServiceDefinitions,
  listPortOccupantPids,
  manageDocker,
  startService,
  manageServices,
  ensureServiceEnvFile,
  buildServiceEnv,
  getServicePrestartCommands,
  parseWindowsNetstatPortOccupants,
  probeHttpReadiness,
  resolveCommandPath,
  runServicePrestartCommands,
  resolveComposeCommand,
  stopService,
  waitForPortToClose,
  waitForServiceReadiness,
  waitForServicePort,
} = require('../core.js');

test('AC-001 dev-up runtime messages remain ASCII-only for cross-platform terminals', () => {
  const devUpDir = path.resolve(__dirname, '..');
  const runtimeFiles = [
    path.resolve(devUpDir, '..', 'dev-up.js'),
    ...fs
      .readdirSync(devUpDir, { withFileTypes: true })
      .filter((entry) => entry.isFile() && entry.name.endsWith('.js'))
      .map((entry) => path.join(devUpDir, entry.name)),
  ];

  for (const filePath of runtimeFiles) {
    const source = fs.readFileSync(filePath, 'utf8');
    assert.doesNotMatch(source, /[^\x00-\x7F]/u, filePath);
  }
});

test('parseCliArgs defaults to full restart so current sources are loaded', () => {
  assert.deepEqual(parseCliArgs([]), {
    action: 'restart',
    actionSpecified: false,
    scope: 'all',
    skipDocker: false,
    help: false,
  });
});

test('parseCliArgs keeps explicit start as the healthy-service reuse action', () => {
  assert.deepEqual(parseCliArgs(['start']), {
    action: 'start',
    actionSpecified: true,
    scope: 'all',
    skipDocker: false,
    help: false,
  });
});

test('parseCliArgs supports backend restart without docker', () => {
  assert.deepEqual(parseCliArgs(['restart', '--backend-only', '--skip-docker']), {
    action: 'restart',
    actionSpecified: true,
    scope: 'backend',
    skipDocker: true,
    help: false,
  });
});

test('implicit restart keeps Docker middleware up while explicit restart restarts it', () => {
  assert.equal(getMiddlewareAction(parseCliArgs([])), 'start');
  assert.equal(getMiddlewareAction(parseCliArgs(['restart'])), 'restart');
});

test('shouldManageDocker skips docker for frontend-only runs', () => {
  assert.equal(
    shouldManageDocker({
      scope: 'frontend',
      skipDocker: false,
    }),
    false
  );
});

test('selectServiceKeys maps scopes to managed services', () => {
  assert.deepEqual(selectServiceKeys('all'), ['web', 'api-server']);
  assert.deepEqual(selectServiceKeys('frontend'), ['web']);
  assert.deepEqual(selectServiceKeys('backend'), ['api-server']);
});

test('dev-up suggests manual development database maintenance for backend starts only', () => {
  assert.equal(shouldShowDevDatabaseMaintenanceHint(parseCliArgs([])), true);
  assert.equal(shouldShowDevDatabaseMaintenanceHint(parseCliArgs(['restart', '--backend-only'])), true);
  assert.equal(shouldShowDevDatabaseMaintenanceHint(parseCliArgs(['--frontend-only'])), false);
  assert.equal(shouldShowDevDatabaseMaintenanceHint(parseCliArgs(['stop'])), false);
  assert.equal(shouldShowDevDatabaseMaintenanceHint(parseCliArgs(['status'])), false);

  const hint = buildDevDatabaseMaintenanceHintLines().join('\n');
  assert.match(hint, /Development databases are not cleaned automatically by dev-up/u);
  assert.match(hint, /test-schemas --dry-run --older-than 3d --keep 20/u);
  assert.match(hint, /backups --dry-run --keep 1 --older-than 7d/u);
  assert.match(hint, /postgres\.empty-\* \/ postgres\.backup-\*/u);
});

test('AC-001 configurePostgresToolchain creates the runtime env overlay when resolution succeeds', async () => {
  const apiService = {
    key: 'api-server',
    envFile: null,
  };
  const logs = [];

  const resolved = await configurePostgresToolchain({
    repoRoot: '/fixture/repo',
    apiService,
    sourceEnv: { PATH: '/fixture/bin' },
    resolveImpl: async () => ({
      pgDumpPath: '/fixture/bin/pg_dump',
      pgRestorePath: '/fixture/bin/pg_restore',
      source: 'system',
      target: 'fixture-target',
    }),
    logImpl: (message) => logs.push(message),
  });

  assert.equal(resolved.source, 'system');
  assert.deepEqual(apiService.envOverrides, {
    API_POSTGRES_PG_DUMP_PATH: '/fixture/bin/pg_dump',
    API_POSTGRES_PG_RESTORE_PATH: '/fixture/bin/pg_restore',
  });
  assert.deepEqual(logs, [
    'PostgreSQL system backup toolchain ready for fixture-target',
  ]);
});

test('AC-002 configurePostgresToolchain leaves the service runnable when resolution is unavailable', async () => {
  const apiService = {
    key: 'api-server',
    envFile: null,
  };

  const resolved = await configurePostgresToolchain({
    repoRoot: '/fixture/repo',
    apiService,
    sourceEnv: {},
    resolveImpl: async () => null,
    logImpl() {},
  });

  assert.equal(resolved, null);
  assert.equal(apiService.envOverrides, undefined);
});

test('getServiceDefinitions uses repo default ports and explicit backend binaries', () => {
  const tempRepoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-defaults-'));
  const services = getServiceDefinitions(tempRepoRoot);

  assert.equal(services.web.port, 3100);
  assert.equal(services['api-server'].port, 7800);
  assert.equal(services.web.bindHost, '0.0.0.0');
  assert.equal(services.web.probeHost, '127.0.0.1');
  assert.equal(services['api-server'].bindHost, '0.0.0.0');
  assert.equal(services['api-server'].probeHost, '127.0.0.1');
  assert.deepEqual(services.web.args, ['--filter', '@1flowbase/web', 'dev']);
  assert.deepEqual(services['api-server'].args, []);
  assert.equal(services['api-server'].buildBeforeStart, true);
  assert.equal(services['api-server'].startupTimeoutMs, null);
  assert.deepEqual(services.web.readinessProbe, {
    path: '/__1flowbase_dev_ready',
    expectedJson: {
      schema_version: '1flowbase.dev-runtime-readiness/v1',
      state: 'Ready',
    },
  });
  assert.deepEqual(services['api-server'].readinessProbe, {
    path: '/health',
    expectedJson: {
      service: 'api-server',
      status: 'ok',
    },
  });
});

test('AC-001 probeHttpReadiness rejects a reachable service whose health payload is wrong', async () => {
  const server = http.createServer((_request, response) => {
    response.writeHead(200, { 'content-type': 'application/json' });
    response.end(JSON.stringify({ service: 'api-server', status: 'starting' }));
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();

  try {
    const readiness = await probeHttpReadiness({
      label: 'api-server',
      probeHost: '127.0.0.1',
      port: address.port,
      readinessProbe: {
        path: '/health',
        expectedJson: {
          service: 'api-server',
          status: 'ok',
        },
      },
    });

    assert.deepEqual(readiness, {
      ready: false,
      reason: 'HTTP GET /health returned unexpected JSON field status="starting"',
    });
  } finally {
    await new Promise((resolve, reject) => server.close((error) => (error ? reject(error) : resolve())));
  }
});

test('AC-001 probeHttpReadiness reports a non-object health payload instead of throwing', async () => {
  const server = http.createServer((_request, response) => {
    response.writeHead(200, { 'content-type': 'application/json' });
    response.end('null');
  });

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();

  try {
    const readiness = await probeHttpReadiness({
      label: 'api-server',
      probeHost: '127.0.0.1',
      port: address.port,
      readinessProbe: {
        path: '/health',
        expectedJson: {
          service: 'api-server',
          status: 'ok',
        },
      },
    });

    assert.deepEqual(readiness, {
      ready: false,
      reason: 'HTTP GET /health returned JSON that is not an object',
    });
  } finally {
    await new Promise((resolve, reject) => server.close((error) => (error ? reject(error) : resolve())));
  }
});

test('AC-002 startService reports a failed readiness probe with log tail and cleans up the child', async () => {
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-readiness-failure-'));
  const service = {
    key: 'api-server',
    label: 'api-server',
    cwd: path.join(tempRoot, 'api'),
    command: 'cargo',
    args: ['run', '-p', 'api-server', '--bin', 'api-server'],
    bindHost: '0.0.0.0',
    probeHost: '127.0.0.1',
    port: 7800,
    startupTimeoutMs: DEFAULT_STARTUP_TIMEOUT_MS,
    readinessProbe: { path: '/health' },
    logFile: path.join(tempRoot, 'api-server.log'),
    pidFile: path.join(tempRoot, 'api-server.json'),
  };
  const stopped = [];

  await assert.rejects(
    startService(service, {
      ensureServiceEnvFileImpl() {
        return false;
      },
      requireCommandImpl() {},
      runServicePrestartCommandsImpl() {},
      readPidRecordImpl() {
        return null;
      },
      isProcessAliveImpl() {
        return false;
      },
      async isPortOpenImpl() {
        return false;
      },
      spawnImpl() {
        return {
          pid: 4242,
          unref() {},
        };
      },
      buildServiceEnvImpl() {
        return {};
      },
      writePidRecordImpl() {},
      async waitForServicePortImpl() {
        return true;
      },
      async waitForServiceReadinessImpl() {
        return {
          ready: false,
          reason: 'HTTP GET /health timed out after 1000ms',
        };
      },
      async stopServiceImpl(stoppedService) {
        stopped.push(stoppedService.label);
      },
      listPortOccupantPidsImpl() {
        return [];
      },
      takeOverPortOwnership: true,
    }),
    (error) => {
      assert.match(error.message, /api-server readiness failed: HTTP GET \/health timed out after 1000ms/u);
      assert.match(error.message, new RegExp(`log: ${service.logFile.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`, 'u'));
      assert.match(error.message, /last log lines:\n\(log is empty\)/u);
      return true;
    }
  );

  assert.deepEqual(stopped, ['api-server']);
});

test('getServiceDefinitions reads frontend env from web app env file', () => {
  const tempRepoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-ports-'));
  const apiServerDir = path.join(tempRepoRoot, 'api', 'apps', 'api-server');
  const webAppDir = path.join(tempRepoRoot, 'web', 'app');
  fs.mkdirSync(apiServerDir, { recursive: true });
  fs.mkdirSync(webAppDir, { recursive: true });
  fs.writeFileSync(
    path.join(apiServerDir, '.env'),
    [
      'API_SERVER_ADDR=0.0.0.0:7900',
      'VITE_API_PROXY_TARGET=http://127.0.0.1:7900',
    ].join('\n')
  );
  fs.writeFileSync(
    path.join(webAppDir, '.env'),
    [
      'VITE_DEV_SERVER_PORT=3200',
      'VITE_API_PROXY_TARGET=https://1flowbase.example.test',
    ].join('\n')
  );

  const services = getServiceDefinitions(tempRepoRoot);

  assert.equal(services.web.port, 3200);
  assert.equal(services['api-server'].port, 7900);
  assert.equal(services.web.envFile, path.join(webAppDir, '.env'));
  assert.equal(
    buildServiceEnv(services.web, {}).VITE_API_PROXY_TARGET,
    'https://1flowbase.example.test'
  );
});

test('dev-up seeds a new web env from existing worktree port configuration', () => {
  const tempRepoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-web-env-'));
  const apiServerDir = path.join(tempRepoRoot, 'api', 'apps', 'api-server');
  const webAppDir = path.join(tempRepoRoot, 'web', 'app');
  fs.mkdirSync(apiServerDir, { recursive: true });
  fs.mkdirSync(webAppDir, { recursive: true });
  fs.writeFileSync(
    path.join(apiServerDir, '.env'),
    [
      'API_SERVER_ADDR=0.0.0.0:7900',
      'VITE_DEV_SERVER_PORT=3200',
      'VITE_API_PROXY_TARGET=http://127.0.0.1:7900',
    ].join('\n')
  );
  fs.writeFileSync(
    path.join(webAppDir, '.env.example'),
    [
      'VITE_DEV_SERVER_PORT=3100',
      'VITE_API_PROXY_TARGET=http://127.0.0.1:7800',
    ].join('\n')
  );

  const services = getServiceDefinitions(tempRepoRoot);

  assert.equal(services.web.port, 3200);
  assert.equal(ensureServiceEnvFile(services.web), true);
  assert.equal(buildServiceEnv(services.web, {}).VITE_DEV_SERVER_PORT, '3200');
  assert.equal(
    buildServiceEnv(services.web, {}).VITE_API_PROXY_TARGET,
    'http://127.0.0.1:7900'
  );
});

test('AC-001 development services wait for readiness without a total time limit', () => {
  const repoRoot = path.resolve(__dirname, '..', '..', '..', '..');
  const services = getServiceDefinitions(repoRoot);

  assert.equal(services.web.startupTimeoutMs, null);
  assert.equal(services['api-server'].startupTimeoutMs, null);
});

test('getServiceDefinitions leaves frontend pnpm startup interactive', () => {
  const repoRoot = path.resolve(__dirname, '..', '..', '..', '..');
  const services = getServiceDefinitions(repoRoot);

  assert.equal(services.web.envOverrides, undefined);
});

test('waitForServicePort honors per-service startup timeout overrides', async () => {
  const calls = [];

  const ready = await waitForServicePort(
    {
      probeHost: '127.0.0.1',
      port: 7811,
      startupTimeoutMs: 60_000,
    },
    async (host, port, timeoutMs) => {
      calls.push({ host, port, timeoutMs });
      return true;
    }
  );

  assert.equal(ready, true);
  assert.deepEqual(calls, [
    {
      host: '127.0.0.1',
      port: 7811,
      timeoutMs: 60_000,
    },
  ]);
});

test('AC-002 unbounded startup still supplies a child-process liveness guard', async () => {
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-unbounded-'));
  const pidFile = path.join(tempRoot, 'api-server.json');
  fs.writeFileSync(pidFile, JSON.stringify({ pid: 4242 }));
  const calls = [];

  const ready = await waitForServicePort(
    {
      probeHost: '127.0.0.1',
      port: 7800,
      startupTimeoutMs: null,
      pidFile,
    },
    async (host, port, timeoutMs, shouldContinue) => {
      calls.push({ host, port, timeoutMs, shouldContinue: shouldContinue() });
      return false;
    },
    () => true
  );

  assert.equal(ready, false);
  assert.deepEqual(calls, [
    {
      host: '127.0.0.1',
      port: 7800,
      timeoutMs: null,
      shouldContinue: true,
    },
  ]);
});

test('AC-002 unbounded health readiness stops when the child process exits', async () => {
  const service = {
    label: 'api-server',
    port: 7800,
    startupTimeoutMs: null,
    pidFile: '/tmp/oneflowbase-api-server.json',
    readinessProbe: { path: '/health' },
  };

  const readiness = await waitForServiceReadiness(service, {
    readPidRecordImpl: () => ({ pid: 4242 }),
    isProcessAliveImpl: () => false,
    probeHttpReadinessImpl: async () => {
      throw new Error('readiness probe must not run after process exit');
    },
    sleepImpl: async () => {},
  });

  assert.deepEqual(readiness, {
    ready: false,
    reason: 'api-server process exited before readiness',
  });
});

test('waitForPortToClose waits until a cleared port stops accepting connections', async () => {
  const probes = [true, true, false];
  const closed = await waitForPortToClose('127.0.0.1', 3100, 1000, async () => probes.shift());

  assert.equal(closed, true);
});

test('parseWindowsNetstatPortOccupants extracts unique listening pids for a port', () => {
  const output = [
    '  Proto  Local Address          Foreign Address        State           PID',
    '  TCP    0.0.0.0:3100           0.0.0.0:0              LISTENING       31856',
    '  TCP    127.0.0.1:3100         127.0.0.1:14248        TIME_WAIT       0',
    '  TCP    127.0.0.1:3100         127.0.0.1:16943        ESTABLISHED     31856',
    '  TCP    [::]:3100              [::]:0                 LISTENING       31856',
    '  TCP    0.0.0.0:7800           0.0.0.0:0              LISTENING       7800',
  ].join('\n');

  assert.deepEqual(parseWindowsNetstatPortOccupants(output, 3100), [31856]);
});

test('listPortOccupantPids uses netstat on Windows', () => {
  const calls = [];
  const occupants = listPortOccupantPids(3100, {
    platform: 'win32',
    runCommandImpl(command, args, options) {
      calls.push({ command, args, captureOutput: options.captureOutput });
      return {
        status: 0,
        stdout: 'TCP    0.0.0.0:3100           0.0.0.0:0              LISTENING       31856',
        stderr: '',
      };
    },
  });

  assert.deepEqual(occupants, [31856]);
  assert.deepEqual(calls, [
    {
      command: 'netstat',
      args: ['-ano'],
      captureOutput: true,
    },
  ]);
});

test('listPortOccupantPids falls back to ss when lsof cannot resolve listeners', () => {
  const calls = [];
  const occupants = listPortOccupantPids(3100, {
    platform: 'linux',
    commandExistsImpl(command) {
      return command === 'lsof' || command === 'ss';
    },
    runCommandImpl(command, args, options) {
      calls.push({ command, args, captureOutput: options.captureOutput });
      if (command === 'lsof') {
        return {
          status: 1,
          stdout: '',
          stderr: '',
        };
      }

      return {
        status: 0,
        stdout: [
          'State  Recv-Q Send-Q Local Address:Port Peer Address:Port Process',
          'LISTEN 0      511          0.0.0.0:3100      0.0.0.0:*     users:(("node",pid=2468,fd=22),("node",pid=1357,fd=23))',
        ].join('\n'),
        stderr: '',
      };
    },
  });

  assert.deepEqual(occupants, [2468, 1357]);
  assert.deepEqual(
    calls.map((call) => call.command),
    ['lsof', 'ss']
  );
});

test('resolveCommandPath prefers Windows command shims that spawn can execute', () => {
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-command-path-'));
  fs.writeFileSync(path.join(tempRoot, 'pnpm'), '');
  fs.writeFileSync(path.join(tempRoot, 'pnpm.CMD'), '');

  assert.equal(
    resolveCommandPath('pnpm', {
      platform: 'win32',
      sourceEnv: { PATH: tempRoot },
    }),
    path.join(tempRoot, 'pnpm.cmd')
  );
});

test('manageServices makes explicit start reuse healthy services', async () => {
  const service = {
    key: 'web',
    label: 'frontend',
  };
  const calls = [];

  await manageServices('start', [service], {
    async startServiceImpl(startedService, options) {
      calls.push({
        key: startedService.key,
        takeOverPortOwnership: options.takeOverPortOwnership,
      });
    },
  });

  assert.deepEqual(calls, [
    {
      key: 'web',
      takeOverPortOwnership: false,
    },
  ]);
});

test('manageDocker restart clears middleware port conflicts before bringing services up', async () => {
  const composeCalls = [];
  const clearCalls = [];

  await manageDocker('/repo-root', 'restart', {
    ensureMiddlewareEnvImpl() {},
    getMiddlewareHostPortsImpl() {
      return [35432];
    },
    async clearPortConflictsImpl(label, ports) {
      clearCalls.push({ label, ports });
    },
    runMiddlewareComposeImpl(_repoRoot, args) {
      composeCalls.push(args);
      return {
        status: 0,
        stdout: '',
        stderr: '',
      };
    },
  });

  assert.deepEqual(clearCalls, [
    {
      label: 'docker middleware',
      ports: [35432],
    },
  ]);
  assert.deepEqual(composeCalls, [['down'], ['up', '-d']]);
});

test('default middleware start reuses a running PostgreSQL without calling Compose', async () => {
  const calls = [];
  await manageDocker('/repo-root', 'start', {
    ensureMiddlewareEnvImpl() {},
    getMiddlewareHostPortsImpl: () => [35432],
    isPortOpenImpl: async () => true,
    waitForPostgresReadyImpl: async (port) => calls.push(['ready', port]),
    runMiddlewareComposeImpl: () => assert.fail('running database must not be recreated'),
    logImpl: () => {},
  });
  assert.deepEqual(calls, [['ready', 35432]]);
});

test('default middleware start creates a missing PostgreSQL and waits until ready', async () => {
  const calls = [];
  await manageDocker('/repo-root', 'start', {
    ensureMiddlewareEnvImpl() {},
    getMiddlewareHostPortsImpl: () => [35432],
    isPortOpenImpl: async () => false,
    waitForPostgresReadyImpl: async (port) => calls.push(['ready', port]),
    runMiddlewareComposeImpl(_repoRoot, args) {
      calls.push(args);
      return { status: 0 };
    },
    logImpl: () => {},
  });
  assert.deepEqual(calls, [['up', '-d'], ['ready', 35432]]);
});

test('default middleware start does not replace an occupied PostgreSQL port before readiness', async () => {
  await assert.rejects(manageDocker('/repo-root', 'start', {
    ensureMiddlewareEnvImpl() {},
    getMiddlewareHostPortsImpl: () => [35432],
    isPortOpenImpl: async () => true,
    waitForPostgresReadyImpl: async () => { throw new Error('database is still starting'); },
    runMiddlewareComposeImpl: () => assert.fail('occupied database port must not be replaced'),
    logImpl: () => {},
  }), /database is still starting/);
});

test('api-server example env files use workspace bootstrap naming', () => {
  const repoRoot = path.resolve(__dirname, '..', '..', '..', '..');
  const developmentExample = fs.readFileSync(
    path.join(repoRoot, 'api', 'apps', 'api-server', '.env.example'),
    'utf8'
  );
  const productionExample = fs.readFileSync(
    path.join(repoRoot, 'api', 'apps', 'api-server', '.env.production.example'),
    'utf8'
  );

  assert.match(developmentExample, /^BOOTSTRAP_WORKSPACE_NAME=/mu);
  assert.doesNotMatch(developmentExample, /^BOOTSTRAP_TEAM_NAME=/mu);
  assert.match(productionExample, /^BOOTSTRAP_WORKSPACE_NAME=/mu);
  assert.doesNotMatch(productionExample, /^BOOTSTRAP_TEAM_NAME=/mu);
});

test('ensureServiceEnvFile seeds api env defaults and buildServiceEnv loads them', () => {
  const tempRepoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-env-'));
  const apiServerDir = path.join(tempRepoRoot, 'api', 'apps', 'api-server');
  const envExamplePath = path.join(apiServerDir, '.env.example');

  fs.mkdirSync(apiServerDir, { recursive: true });
  fs.writeFileSync(
    envExamplePath,
    [
      '# api defaults',
      'API_DATABASE_URL=postgres://from-example',
      'BOOTSTRAP_WORKSPACE_NAME=\"1flowbase\"',
    ].join('\n')
  );

  const services = getServiceDefinitions(tempRepoRoot);
  const apiService = services['api-server'];

  assert.equal(fs.existsSync(apiService.envFile), false);
  assert.equal(ensureServiceEnvFile(apiService), true);
  assert.equal(fs.existsSync(apiService.envFile), true);

  const env = buildServiceEnv(apiService, {
    API_DATABASE_URL: 'postgres://from-shell',
    EXTRA_FLAG: 'enabled',
  });

  assert.equal(env.API_DATABASE_URL, 'postgres://from-shell');
  assert.equal(env.BOOTSTRAP_WORKSPACE_NAME, '1flowbase');
  assert.equal(env.EXTRA_FLAG, 'enabled');
});

test('buildServiceEnv applies service env overrides after shell env', () => {
  const env = buildServiceEnv(
    {
      envOverrides: {
        CI: 'true',
      },
    },
    {
      CI: 'false',
      PATH: '/bin',
    }
  );

  assert.equal(env.CI, 'true');
  assert.equal(env.PATH, '/bin');
});

test('buildServiceEnv supplies allocator defaults only for the Linux API launch', () => {
  const env = buildServiceEnv({ key: 'api-server' }, {}, { platform: 'linux' });
  assert.equal(env.MALLOC_ARENA_MAX, '8');
  assert.equal(env._RJEM_MALLOC_CONF, 'thp:never,background_thread:true');
  for (const [key, platform] of [['web', 'linux'], ['api-server', 'darwin'], ['api-server', 'win32']]) {
    const other = buildServiceEnv({ key }, { API_JEMALLOC_CONF: 'thp:always' }, { platform });
    assert.equal(other.MALLOC_ARENA_MAX, undefined);
    assert.equal(other._RJEM_MALLOC_CONF, undefined);
    assert.equal(buildServiceEnv({ key }, { MALLOC_ARENA_MAX: '16' }, { platform }).MALLOC_ARENA_MAX, '16');
  }
});

test('buildServiceEnv prefers explicit jemalloc config over API config at every layer', () => {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-jemalloc-env-'));
  try {
    const envFile = path.join(tempDir, '.env');
    const resolve = (sourceEnv = {}, envOverrides = {}) => buildServiceEnv(
      { key: 'api-server', envFile, envOverrides }, sourceEnv, { platform: 'linux' }
    )._RJEM_MALLOC_CONF;
    fs.writeFileSync(envFile, 'API_JEMALLOC_CONF=thp:always\n');
    const shell = { API_JEMALLOC_CONF: 'thp:default' };
    const overrides = { API_JEMALLOC_CONF: 'thp:never' };
    assert.equal(resolve(), 'thp:always');
    assert.equal(resolve(shell), 'thp:default');
    assert.equal(resolve(shell, overrides), 'thp:never');

    fs.appendFileSync(envFile, '_RJEM_MALLOC_CONF=background_thread:false\n');
    assert.equal(resolve(shell, overrides), 'background_thread:false');
    shell._RJEM_MALLOC_CONF = 'background_thread:true';
    assert.equal(resolve(shell, overrides), 'background_thread:true');
    assert.equal(resolve(shell, { ...overrides, _RJEM_MALLOC_CONF: '' }), '');
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
});

test('buildServiceEnv preserves explicit allocator settings in file, shell and service order', () => {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-allocator-env-'));
  try {
    const envFile = path.join(tempDir, '.env');
    fs.writeFileSync(envFile, 'MALLOC_ARENA_MAX=4\n');
    const service = { key: 'api-server', envFile };
    const platform = { platform: 'linux' };
    assert.equal(buildServiceEnv(service, {}, platform).MALLOC_ARENA_MAX, '4');
    const shell = { MALLOC_ARENA_MAX: '16', GLIBC_TUNABLES: 'glibc.malloc.arena_max=12' };
    assert.equal(buildServiceEnv(service, shell, platform).MALLOC_ARENA_MAX, '16');
    const env = buildServiceEnv({ ...service, envOverrides: { MALLOC_ARENA_MAX: '0' } }, shell, platform);
    assert.equal(env.MALLOC_ARENA_MAX, '0');
    assert.equal(env.GLIBC_TUNABLES, shell.GLIBC_TUNABLES);
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
});

test('ensureServiceEnvFile leaves existing api-server env values untouched even if they use old branding', () => {
  const tempRepoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-dev-up-legacy-env-'));
  const apiServerDir = path.join(tempRepoRoot, 'api', 'apps', 'api-server');
  const envExamplePath = path.join(apiServerDir, '.env.example');
  const envPath = path.join(apiServerDir, '.env');

  fs.mkdirSync(apiServerDir, { recursive: true });
  fs.writeFileSync(
    envExamplePath,
    [
      'API_DATABASE_URL=postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase',
      'API_COOKIE_NAME=flowbase_console_session',
      'BOOTSTRAP_WORKSPACE_NAME=1flowbase',
    ].join('\n')
  );
  fs.writeFileSync(
    envPath,
    [
      'API_DATABASE_URL=postgres://postgres:sevenflows@127.0.0.1:35432/sevenflows',
      'API_COOKIE_NAME=flowse_console_session',
      'BOOTSTRAP_WORKSPACE_NAME=1Flowse',
      'BOOTSTRAP_ROOT_PASSWORD=change-me',
    ].join('\n')
  );

  const services = getServiceDefinitions(tempRepoRoot);
  const apiService = services['api-server'];

  assert.equal(ensureServiceEnvFile(apiService), false);

  const env = buildServiceEnv(apiService, {});

  assert.equal(env.API_DATABASE_URL, 'postgres://postgres:sevenflows@127.0.0.1:35432/sevenflows');
  assert.equal(env.API_COOKIE_NAME, 'flowse_console_session');
  assert.equal(env.BOOTSTRAP_WORKSPACE_NAME, '1Flowse');
  assert.equal(env.BOOTSTRAP_ROOT_PASSWORD, 'change-me');
});

test('resolveComposeCommand falls back to standalone docker-compose v2', () => {
  const command = resolveComposeCommand({
    resetCache: true,
    runCommandImpl(command, args) {
      if (command === 'docker' && args[0] === 'compose') {
        return {
          status: 1,
          stdout: '',
          stderr: 'docker compose plugin missing\n',
        };
      }

      if (command === 'docker-compose') {
        return {
          status: 0,
          stdout: 'Docker Compose version v2.33.1\n',
          stderr: '',
        };
      }

      return {
        status: 1,
        stdout: '',
        stderr: '',
      };
    },
  });

  assert.deepEqual(command, { command: 'docker-compose', baseArgs: [] });
});
