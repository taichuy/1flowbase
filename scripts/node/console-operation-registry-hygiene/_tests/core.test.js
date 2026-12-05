const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const {
  DEFAULT_BASELINE_INVENTORY_PATH,
  collectConsoleOperationRegistryInventory,
  evaluateConsoleOperationRegistryHygiene,
  generateCompiledInventorySnapshot,
  main,
  runCompiledAssemblyChecks,
} = require('../core.js');

const FIXTURE_PATH = path.join(__dirname, 'fixtures', 'compiled-healthy.json');

const LOCALE_SOURCE = {
  console: {
    resources: {
      applications: {
        label: '应用',
        description: '当前空间应用',
        actions: {
          view: { label: '查看', description: '查看应用记录' },
        },
      },
    },
  },
};

function writeJson(repoRoot, relativePath, value) {
  const absolutePath = path.join(repoRoot, relativePath);
  fs.mkdirSync(path.dirname(absolutePath), { recursive: true });
  fs.writeFileSync(absolutePath, `${JSON.stringify(value, null, 2)}\n`, 'utf8');
}

function writeText(repoRoot, relativePath, content) {
  const absolutePath = path.join(repoRoot, relativePath);
  fs.mkdirSync(path.dirname(absolutePath), { recursive: true });
  fs.writeFileSync(absolutePath, content, 'utf8');
}

function readFixture() {
  return JSON.parse(fs.readFileSync(FIXTURE_PATH, 'utf8'));
}

function createFixtureRepo({ drift = false } = {}) {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-console-operation-'));
  const baseline = readFixture();
  const current = structuredClone(baseline);

  if (drift) {
    current.resources[0].actions[0].label_ref =
      'console.resources.applications.actions.missing.label';
    current.operations = current.operations.filter(
      (operation) => operation.operation_id !== 'applications.view'
    );
    current.route_assembly = current.route_assembly.filter(
      (binding) => ![
        'applications.view',
        'applications.run',
      ].includes(binding.ownership.operation_id)
    );
    current.operations.push({
      operation_id: 'applications.publish',
      owner: {
        kind: 'core',
        owner_id: 'boot-core',
        version: 'test',
      },
      lifecycle: 'active',
      policy_group: { Other: 'other.applications' },
      order: 200,
      routes: [{ method: 'POST', path: '/api/console/applications/:id/publish' }],
      authorization: { kind: 'simple' },
    });
    current.route_assembly.push({
      route: { method: 'POST', path: '/api/console/applications/:application_id/publish' },
      ownership: { kind: 'console_operation', operation_id: 'applications.publish' },
    });
    current.interfaces.push({
      interface_id: 'applications.publish',
      route: { method: 'POST', path: '/api/console/applications/:id/publish' },
      summary: 'Publish application',
      description: 'Publish an application in the system backend.',
      authorization_operation_id: 'applications.publish',
    });
    current.migration = {
      unknown_permissions: ['applications.publish.all'],
      authorization_delta: [{
        role_id: 'editor',
        operation_id: 'applications.view',
        before: { scope: 'own' },
        after: { scope: 'scope_all' },
      }],
      rollback_verified: false,
    };
  }

  writeJson(repoRoot, 'tmp/current.json', current);
  writeJson(repoRoot, 'tmp/baseline.json', baseline);
  writeJson(repoRoot, 'web/locales/zh_Hans.json', LOCALE_SOURCE);
  writeJson(repoRoot, 'web/locales/en_US.json', LOCALE_SOURCE);
  writeText(
    repoRoot,
    'api/crates/api/kernel/src/host/middleware/require_settings_feature_permission.rs',
    drift
      ? 'registry.access_for_console_route(method, path);\nlet fallback = legacy_permission_code;\nnext.run(request).await;\n'
      : 'registry.access_for_console_route(method, path);\n'
  );
  writeText(
    repoRoot,
    'api/apps/api-server/src/lib.rs',
    'route_assembly.into_router();\n'
  );
  writeText(
    repoRoot,
    'web/app/src/features/settings/components/RolePermissionPanel.tsx',
    drift
      ? 'const RESOURCE_MAP = {};\nconst category = "基础通用";\nconst registry = legacy_permission_code;\n'
      : 'export function RolePermissionPanel() { return <div>console policy catalog</div>; }\n'
  );

  return repoRoot;
}

function passingCompiledChecks() {
  return {
    status: 0,
    authoritative: true,
    commands: [
      {
        label: 'console-route-assembly',
        status: 'passed',
        exitCode: 0,
        passedCount: 3,
        failedCount: 0,
      },
    ],
  };
}

test('healthy compiled fixture settles route, locale, migration, and diff checks', () => {
  const repoRoot = createFixtureRepo();
  const inventory = collectConsoleOperationRegistryInventory({
    repoRoot,
    compiledInventoryPath: 'tmp/current.json',
    baselineInventoryPath: 'tmp/baseline.json',
    localeDir: 'web/locales',
  });
  const report = evaluateConsoleOperationRegistryHygiene({
    repoRoot,
    inventory,
    compiledChecks: passingCompiledChecks(),
  });

  assert.equal(report.summary.errors, 0);
  assert.equal(report.summary.warnings, 0);
  assert.deepEqual(report.diff.missing, []);
  assert.deepEqual(report.diff.expansion, []);
  assert.equal(report.compiled_checks.authoritative, true);
  assert.equal(report.checks.inventory.status, 'passed');
  assert.equal(report.checks.locale.status, 'passed');
  assert.equal(report.checks.diff.status, 'passed');
  assert.ok(report.checks.locale.reference_count > 0);
  assert.ok(report.checks.diff.compared_operation_count > 0);
});

test('optional role-permission split sources preserve legacy-map diagnostics when present', (t) => {
  const repoRoot = createFixtureRepo();
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  writeText(
    repoRoot,
    'web/app/src/features/settings/components/role-permissions/console-policy-draft.ts',
    'const RESOURCE_MAP = {};\n'
  );
  const inventory = collectConsoleOperationRegistryInventory({
    repoRoot,
    compiledInventoryPath: 'tmp/current.json',
    baselineInventoryPath: 'tmp/baseline.json',
    localeDir: 'web/locales',
  });
  const report = evaluateConsoleOperationRegistryHygiene({
    repoRoot,
    inventory,
    compiledChecks: passingCompiledChecks(),
  });

  assert.equal(report.summary.errors, 0);
  assert.ok(report.findings.some((finding) => (
    finding.rule === 'frontend-role-permission-legacy-map'
      && finding.subject === 'RESOURCE_MAP'
  )));
});

test('missing compiled operation owner and unregistered route owner remain errors without optional split sources', (t) => {
  const repoRoot = createFixtureRepo();
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const current = readFixture();
  delete current.operations[0].owner;
  current.route_assembly[0].ownership = {
    kind: 'console_operation',
    operation_id: 'unregistered.owner',
  };
  writeJson(repoRoot, 'tmp/current.json', current);
  const inventory = collectConsoleOperationRegistryInventory({
    repoRoot,
    compiledInventoryPath: 'tmp/current.json',
    baselineInventoryPath: 'tmp/baseline.json',
    localeDir: 'web/locales',
  });
  const report = evaluateConsoleOperationRegistryHygiene({
    repoRoot,
    inventory,
    compiledChecks: passingCompiledChecks(),
  });

  for (const rule of ['compiled-operation-contract-incomplete', 'compiled-route-owner-missing']) {
    assert.ok(report.findings.some((finding) => finding.rule === rule && finding.severity === 'error'), rule);
  }
  assert.ok(report.summary.errors > 0);
});

test('missing compiled snapshot fails closed even when authoritative assembly tests pass', () => {
  const report = evaluateConsoleOperationRegistryHygiene({
    repoRoot: '/repo-root',
    inventory: { current: null, baseline: null, localeSources: {} },
    compiledChecks: passingCompiledChecks(),
  });

  assert.equal(report.summary.errors, 1);
  assert.equal(report.checks.inventory.status, 'failed');
  assert.ok(report.findings.some((finding) => (
    finding.rule === 'compiled-inventory-snapshot-missing'
      && finding.severity === 'error'
  )));
});

test('default main generates and consumes the Rust compiled inventory snapshot and baseline', async () => {
  const repoRoot = createFixtureRepo();
  const current = readFixture();
  current.locales = {
    zh_Hans: LOCALE_SOURCE,
    en_US: LOCALE_SOURCE,
  };
  writeJson(repoRoot, 'tmp/generated-current.json', current);
  writeJson(repoRoot, DEFAULT_BASELINE_INVENTORY_PATH, current);
  const generated = [];

  const status = await main([], {
    repoRoot,
    generateCompiledInventoryImpl() {
      generated.push(true);
      return 'tmp/generated-current.json';
    },
    runCompiledChecksImpl: passingCompiledChecks,
  });

  assert.equal(status, 0);
  assert.equal(generated.length, 1);
  const report = JSON.parse(fs.readFileSync(path.join(
    repoRoot,
    'tmp/test-governance/console-operation-registry-hygiene.json'
  ), 'utf8'));
  assert.equal(report.inventory.source, 'tmp/generated-current.json');
  assert.equal(report.checks.inventory.status, 'passed');
  assert.equal(report.checks.locale.status, 'passed');
  assert.equal(report.checks.diff.status, 'passed');
});

test('Rust snapshot generator fails when cargo exits successfully without writing inventory', () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-console-generator-'));

  assert.throws(
    () => generateCompiledInventorySnapshot({
      repoRoot,
      spawnSyncImpl() {
        return { status: 0, stdout: '', stderr: '' };
      },
    }),
    /did not write/u
  );
});

test('drift fixture reports missing coverage, permission expansion, migration delta, locale gaps, and source warnings', () => {
  const repoRoot = createFixtureRepo({ drift: true });
  const inventory = collectConsoleOperationRegistryInventory({
    repoRoot,
    compiledInventoryPath: 'tmp/current.json',
    baselineInventoryPath: 'tmp/baseline.json',
    localeDir: 'web/locales',
  });
  const report = evaluateConsoleOperationRegistryHygiene({
    repoRoot,
    inventory,
    compiledChecks: passingCompiledChecks(),
  });
  const rules = report.findings.map((finding) => finding.rule);

  assert.ok(report.summary.errors > 0);
  assert.ok(report.diff.missing.some((item) => item.kind === 'operation'));
  assert.ok(report.diff.expansion.some((item) => item.key === 'applications.publish'));
  assert.ok(rules.includes('compiled-inventory-route-missing'));
  assert.ok(rules.includes('permission-expansion-detected'));
  assert.ok(rules.includes('migration-authorization-delta'));
  assert.ok(rules.includes('locale-ref-missing'));
  assert.ok(rules.includes('frontend-role-permission-legacy-map'));
  assert.ok(rules.includes('runtime-legacy-permission-fallback'));
  assert.equal(
    report.findings.find((finding) => finding.rule === 'frontend-role-permission-legacy-map').severity,
    'warning'
  );
});

test('main writes stable JSON and Markdown reports and returns a failure exit code', async () => {
  const repoRoot = createFixtureRepo({ drift: true });
  const stdout = [];
  const stderr = [];

  const status = await main([
    '--compiled-inventory', 'tmp/current.json',
    '--baseline-inventory', 'tmp/baseline.json',
    '--locale-dir', 'web/locales',
  ], {
    repoRoot,
    runCompiledChecksImpl: passingCompiledChecks,
    writeStdout(text) { stdout.push(text); },
    writeStderr(text) { stderr.push(text); },
  });

  assert.equal(status, 1);
  assert.match(stdout.join(''), /console-operation-registry-hygiene\.json/u);
  assert.match(stdout.join(''), /console-operation-registry-hygiene\.md/u);
  assert.match(stderr.join(''), /permission-expansion-detected/u);

  const reportPath = path.join(
    repoRoot,
    'tmp',
    'test-governance',
    'console-operation-registry-hygiene.json'
  );
  const markdownPath = path.join(
    repoRoot,
    'tmp',
    'test-governance',
    'console-operation-registry-hygiene.md'
  );
  assert.equal(fs.existsSync(reportPath), true);
  assert.equal(fs.existsSync(markdownPath), true);
  assert.match(fs.readFileSync(markdownPath, 'utf8'), /Permission Expansion Diff/u);
});

const ownerCase = 'routes::console_route_assembly::tests::migrated_assembly_contains_every_console_router_owner_assembly';
const routeCase = 'routes::_tests::console_route_assembly_tests::migrated_real_core_console_route_assembly_has_compiled_coverage';

function simulateAssembly(rows, status = 0) {
  const calls = [];
  const stdout = [
    ...rows.map(([name, verdict]) => `test ${name} ... ${verdict}`),
    `test result: ok. ${rows.filter(([, v]) => v === 'ok').length} passed; 0 failed; ${rows.filter(([, v]) => v === 'ignored').length} ignored;`,
  ].join('\n');
  const result = runCompiledAssemblyChecks({
    repoRoot: '/repo-root',
    spawnSyncImpl(command, args, options) {
      calls.push({ command, args, cwd: options.cwd });
      return { status, stdout };
    },
  });
  return { calls, result };
}

test('one assembly invocation covers both required assertions', () => {
  const { calls, result } = simulateAssembly([[ownerCase, 'ok'], [routeCase, 'ok']]);
  assert.deepEqual(calls, [{ command: 'cargo', cwd: path.join('/repo-root', 'api'), args: [
    'test', '-p', 'api-server', '--test', 'console_core_registry_tests', '--features',
    'test-support', 'console_route_assembly', '--', '--format=pretty',
  ] }]);
  assert.equal(result.status, 0);
  assert.equal(result.commands.length, 1);
  assert.equal(result.commands[0].passedCount, 2);
});

for (const [required, other] of [[ownerCase, routeCase], [routeCase, ownerCase]]) {
  for (const verdict of ['missing', 'ignored']) {
    test(`assembly fails when ${required} is ${verdict} despite other passes`, () => {
      const rows = [[other, 'ok'], [`${required}_unrelated`, 'ok']];
      if (verdict !== 'missing') rows.push([required, verdict]);
      const { result } = simulateAssembly(rows);
      assert.notEqual(result.status, 0);
      assert.equal(result.commands[0].status, 'failed');
      assert.deepEqual(result.commands[0].missingPassedTests, [required]);
    });
  }
}

test('assembly rejects zero tests and propagates process failure', () => {
  assert.notEqual(simulateAssembly([]).result.status, 0);
  assert.equal(simulateAssembly([[ownerCase, 'ok'], [routeCase, 'ok']], 101).result.status, 101);
});

test('source advisories follow private role controllers and startup assembly but exclude test fixtures', (t) => {
  const repoRoot = createFixtureRepo();
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const roleRoot = 'web/app/src/features/settings/components/role-permissions';
  const startupRoot = 'api/apps/api-server/src/internal';
  writeText(repoRoot, `${roleRoot}/_tests/negative.ts`, 'const RESOURCE_MAP = {};');
  writeText(repoRoot, `${startupRoot}/_tests/negative.rs`, '.route("/api/console/test", get(handler))');
  const evaluate = () => evaluateConsoleOperationRegistryHygiene({
    repoRoot,
    inventory: collectConsoleOperationRegistryInventory({
      repoRoot, compiledInventoryPath: 'tmp/current.json',
      baselineInventoryPath: 'tmp/baseline.json', localeDir: 'web/locales',
    }),
    compiledChecks: passingCompiledChecks(),
  });
  assert.equal(evaluate().summary.warnings, 0);
  writeText(repoRoot, `${roleRoot}/nested/useRolePermissionController.tsx`, 'const RESOURCE_MAP = {};');
  writeText(repoRoot, `${startupRoot}/startup_assembly.rs`, '.route("/api/console/bypass", get(handler))');
  const report = evaluate();
  assert.ok(report.findings.some((finding) => finding.rule === 'frontend-role-permission-legacy-map'));
  assert.ok(report.findings.some((finding) => finding.rule === 'console-route-outside-assembly'));
  assert.equal(report.summary.errors, 0, 'source advisories do not replace compiled authorization evidence');
});

test('published workflow consumer witness requires one active simple core policy and no console binding', (t) => {
  const repoRoot = createFixtureRepo();
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const target = { ...JSON.parse(fs.readFileSync(FIXTURE_PATH)).operations[0],
    operation_id: 'published.invoke', authorization_profile_id: 'published.invoke',
    policy_group: { settings_feature: 'system.applications' }, authorization: { kind: 'simple' }, routes: [] };
  function rules(mutate) {
    const raw = JSON.parse(fs.readFileSync(FIXTURE_PATH));
    raw.published_workflow_policy_target = target.operation_id;
    raw.operations.push(structuredClone(target));
    mutate?.(raw, raw.operations.at(-1));
    writeJson(repoRoot, 'tmp/current.json', raw);
    const inventory = collectConsoleOperationRegistryInventory({ repoRoot, compiledInventoryPath: 'tmp/current.json',
      baselineInventoryPath: 'tmp/baseline.json', localeDir: 'web/locales' });
    return evaluateConsoleOperationRegistryHygiene({ repoRoot, inventory }).findings.map(f => f.rule);
  }
  assert.deepEqual(rules(), ['permission-expansion-detected']);
  assert.ok(rules(r => delete r.published_workflow_policy_target).includes('compiled-operation-route-missing'));
  for (const mutate of [r => r.operations.pop(), (_, op) => { op.routes.push({ method: 'GET', path: '/api/console/fake' }); },
    (_, op) => { op.authorization.kind = 'authenticated'; }, (_, op) => { op.owner.kind = 'host_extension'; },
    (_, op) => { op.lifecycle = 'inactive'; }, (_, op) => { op.authorization_profile_id = 'other'; },
    (_, op) => { delete op.authorization_profile_id; }, (_, op) => { op.policy_group = { other: 'other' }; }, (_, op) => { delete op.routes; },
    r => { r.operations[0].authorization_profile_id = target.operation_id; },
    r => { r.route_assembly[0].ownership = { kind: 'console_operation', operation_id: target.operation_id }; },
    r => { r.interfaces[0].authorization_operation_id = target.operation_id; }]) {
    assert.ok(rules(mutate).includes('compiled-policy-target-invalid'), String(mutate));
  }
});

test('approved installation theme snapshot grants five separate methods, not an authenticated route family', () => {
  const snapshot = require('../compiled-inventory-baseline.json');
  const base = '/api/console/settings/themes';
  const expected = new Map([
    ['list', ['GET', base]], ['create', ['POST', base]],
    ['update', ['PUT', `${base}/:theme_id`]], ['delete', ['DELETE', `${base}/:theme_id`]],
    ['activate', ['POST', `${base}/:theme_id/activate`]],
  ]);
  const ops = snapshot.compiled_inventory.operations.filter(op => op.policy_group.settings_feature === 'system.theme');
  assert.equal(ops.length, expected.size);
  for (const [action, [method, path]] of expected) {
    const id = `system.theme.${action}`;
    const op = ops.find(op => op.operation_id === id);
    assert.equal(op?.authorization_profile_id, id);
    assert.deepEqual(op.authorization, { kind: 'simple' });
    assert.deepEqual(op.routes, [{ method, path }]);
    const atRoute = entry => entry.route.method === method && entry.route.path === path;
    assert.deepEqual(snapshot.route_assembly.filter(atRoute).map(entry => entry.ownership),
      [{ kind: 'console_operation', operation_id: id }]);
    assert.deepEqual(snapshot.compiled_inventory.interfaces.filter(atRoute).map(entry => entry.authorization_operation_id), [id]);
  }
});
