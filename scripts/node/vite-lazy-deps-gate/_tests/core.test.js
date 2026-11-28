const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const {
  analyzeStaticLazyDeps,
  detectRuntimeFailureSignals,
  discoverLazyImports,
  main,
  writeRuntimeSmokeReports,
} = require('../core.js');

function writeFile(repoRoot, relativePath, content) {
  const absolutePath = path.join(repoRoot, relativePath);
  fs.mkdirSync(path.dirname(absolutePath), { recursive: true });
  fs.writeFileSync(absolutePath, content, 'utf8');
}

function createFixtureRepo({
  optimizeDepsInclude = [],
  manifestEntries = [],
  lazyPageImport = "import PresentLazy from 'present-lazy';\n",
} = {}) {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-vite-lazy-deps-'));
  writeFile(
    repoRoot,
    'web/app/package.json',
    JSON.stringify({
      dependencies: {
        'eager-shared': '^1.0.0',
        'missing-lazy': '^1.0.0',
        'present-lazy': '^1.0.0',
      },
      devDependencies: {},
    }, null, 2)
  );
  writeFile(
    repoRoot,
    'web/app/vite.config.ts',
    [
      'export default {',
      '  optimizeDeps: {',
      `    include: [${optimizeDepsInclude.map((entry) => `'${entry}'`).join(', ')}]`,
      '  }',
      '};',
    ].join('\n')
  );
  writeFile(
    repoRoot,
    'web/app/src/main.tsx',
    [
      "import 'eager-shared';",
      "import { App } from './app/App';",
      'App();',
    ].join('\n')
  );
  writeFile(
    repoRoot,
    'web/app/src/app/App.tsx',
    [
      "import { AppRouterProvider } from './router';",
      'export function App() { return AppRouterProvider(); }',
    ].join('\n')
  );
  writeFile(
    repoRoot,
    'web/app/src/app/router.tsx',
    [
      "import { lazy } from 'react';",
      "const LazyPage = lazy(() => import('../features/lazy/LazyPage'));",
      "const lazyRoute = createRoute({ path: '/lazy/$itemId', component: LazyPage });",
      'export function AppRouterProvider() { return lazyRoute; }',
    ].join('\n')
  );
  writeFile(
    repoRoot,
    'web/app/src/features/lazy/LazyPage.tsx',
    [
      lazyPageImport,
      'export function LazyPage() { return null; }',
    ].join('\n')
  );
  const manifestPath = path.join(repoRoot, 'scripts/node/vite-lazy-deps-gate/manifest.json');
  writeFile(
    repoRoot,
    'scripts/node/vite-lazy-deps-gate/manifest.json',
    JSON.stringify({ version: 1, entries: manifestEntries }, null, 2)
  );

  return { repoRoot, manifestPath };
}

test('analyzeStaticLazyDeps passes when lazy-only dependencies are listed in optimizeDeps.include', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    optimizeDepsInclude: ['present-lazy'],
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
  });

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, true);
  assert.deepEqual(result.findings, []);
  assert.deepEqual(result.lazyOnlyDependencies, ['present-lazy']);
});

test('analyzeStaticLazyDeps reads optimizeDeps.include after nested options', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    optimizeDepsInclude: ['present-lazy'],
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
  });
  writeFile(
    repoRoot,
    'web/app/vite.config.ts',
    [
      'export default {',
      '  optimizeDeps: {',
      '    rolldownOptions: {',
      '      output: { minify: true }',
      '    },',
      "    include: ['present-lazy']",
      '  }',
      '};',
    ].join('\n')
  );

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, true);
  assert.deepEqual(result.findings, []);
});

test('analyzeStaticLazyDeps fails when a lazy-only bare npm import is not optimized', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
    lazyPageImport: "import MissingLazy from 'missing-lazy';\n",
  });

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, false);
  assert.deepEqual(result.findings.map((finding) => finding.code), [
    'missing-optimize-dep',
  ]);
  assert.equal(result.findings[0].dependency, 'missing-lazy');
});

test('lazy roots share cyclic paths without reclassifying dynamic imports as eager', (t) => {
  const fixture = createFixtureRepo({
    manifestEntries: [
      { source: 'web/app/src/app/router.tsx', specifier: '../features/lazy/LazyPage', smokePaths: ['/lazy/one'] },
      { source: 'web/app/src/app/router.tsx', specifier: '../features/lazy/OtherPage', smokePaths: ['/lazy/two'] },
    ],
    lazyPageImport: "import './shared';\nimport 'missing-lazy';\n",
  });
  t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));
  const source = 'web/app/src';
  fs.appendFileSync(path.join(fixture.repoRoot, `${source}/app/router.tsx`),
    "\nconst Other = lazy(() => import('../features/lazy/OtherPage'));\n");
  fs.appendFileSync(path.join(fixture.repoRoot, `${source}/main.tsx`),
    "\nimport './features/lazy/shared';\n");
  writeFile(fixture.repoRoot, `${source}/features/lazy/OtherPage.tsx`, "import './shared';\n");
  writeFile(fixture.repoRoot, `${source}/features/lazy/shared.ts`,
    "import './OtherPage';\nvoid import('./dynamic');\n");
  writeFile(fixture.repoRoot, `${source}/features/lazy/dynamic.ts`, "import 'missing-lazy';\n");

  const { findings } = analyzeStaticLazyDeps(fixture);
  assert.deepEqual(findings.map(({ code, dependency, files }) => ({ code, dependency, files })), [{
    code: 'missing-optimize-dep',
    dependency: 'missing-lazy',
    files: [`${source}/features/lazy/dynamic.ts`, `${source}/features/lazy/LazyPage.tsx`],
  }]);
});

test('analyzeStaticLazyDeps accepts a lazy-only dependency explicitly excluded by Vite', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
  });
  writeFile(
    repoRoot,
    'web/app/vite.config.ts',
    [
      'export default {',
      '  optimizeDeps: {',
      "    exclude: ['present-lazy'],",
      '    include: []',
      '  }',
      '};',
    ].join('\n')
  );

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, true);
  assert.deepEqual(result.findings, []);
});

test('analyzeStaticLazyDeps does not require optimizeDeps for dependencies already loaded eagerly', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
    lazyPageImport: "import EagerShared from 'eager-shared';\n",
  });

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, true);
  assert.deepEqual(result.findings, []);
  assert.deepEqual(result.lazyOnlyDependencies, []);
});

test('analyzeStaticLazyDeps treats local @1flowbase aliases as workspace imports', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
    lazyPageImport: "import ContractFixtures from '@1flowbase/model-provider-contracts';\n",
  });

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, true);
  assert.deepEqual(result.findings, []);
  assert.deepEqual(result.lazyOnlyDependencies, []);
});

test('analyzeStaticLazyDeps ignores virtual and interpolated lazy graph specifiers', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
    lazyPageImport: [
      "import 'virtual:generated-module';",
      "const moduleName = import('${packageRoot}/generated-module');",
    ].join('\n'),
  });

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, true);
  assert.deepEqual(result.lazyOnlyDependencies, []);
});

test('settings section loaders require smoke evidence and surface lazy dependencies', (t) => {
  const fixture = createFixtureRepo({
    optimizeDepsInclude: ['present-lazy'],
    manifestEntries: [{
      source: 'web/app/src/app/router.tsx',
      specifier: '../features/lazy/LazyPage',
      smokePaths: ['/lazy/example']
    }]
  });
  t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));
  const owner = 'web/app/src/features/settings/pages/settings-page/shell';
  const registrySource = `${owner}/settings-section-registry.ts`;
  writeFile(fixture.repoRoot, registrySource, [
    'export const settingsSections = {',
    "  'ui-section': () => import('./UiSection').then(({ UiSection }) => ({ default: UiSection }))",
    '};',
    "export const unrelatedPrefetch = () => import('./OtherSection');"
  ].join('\n'));
  writeFile(fixture.repoRoot, `${owner}/SettingsSectionBody.tsx`, [
    "import { lazy } from 'react';",
    "import { settingsSections } from './settings-section-registry';",
    "const View = lazy(settingsSections['ui-section']);",
    "export const Section = () => <View />;"
  ].join('\n'));
  writeFile(fixture.repoRoot, `${owner}/UiSection.tsx`, "import 'missing-lazy';\n");
  writeFile(fixture.repoRoot, `${owner}/OtherSection.tsx`, 'export const ignored = true;\n');

  const { findings, lazyEntries } = analyzeStaticLazyDeps(fixture);
  assert.deepEqual(
    lazyEntries.filter(({ source }) => source.startsWith(owner))
      .map(({ source, specifier, line }) => [source, specifier, line]),
    [[registrySource, './UiSection', 2]],
  );
  assert.ok(findings.some(({ code, specifier }) =>
    code === 'missing-smoke-manifest' && specifier === './UiSection'));
  assert.ok(findings.some(({ code, dependency }) =>
    code === 'missing-optimize-dep' && dependency === 'missing-lazy'));

  const manifest = JSON.parse(fs.readFileSync(fixture.manifestPath, 'utf8'));
  manifest.entries.push({ source: registrySource,
    specifier: './UiSection', smokePaths: ['/settings/ui-section'] });
  fs.writeFileSync(fixture.manifestPath, JSON.stringify(manifest));
  writeFile(fixture.repoRoot, `${owner}/SettingsSectionBody.tsx`,
    "export { default as View } from './UiSection';\n");
  const eager = analyzeStaticLazyDeps(fixture);
  assert.ok(!eager.lazyEntries.some(({ specifier }) => specifier === './UiSection'));
  assert.ok(eager.findings.some(({ code, specifier }) =>
    code === 'stale-smoke-manifest' && specifier === './UiSection'));
  writeFile(fixture.repoRoot, `${owner}/SettingsSectionBody.tsx`, [
    "import { lazy } from 'react';",
    "import { settingsSections } from './settings-section-registry';",
    "const View = lazy(settingsSections['ui-section']);",
    "export const Section = () => null;"
  ].join('\n'));
  const unused = analyzeStaticLazyDeps(fixture);
  assert.ok(unused.findings.some(({ code, specifier }) =>
    code === 'stale-smoke-manifest' && specifier === './UiSection'));
});

test('analyzeStaticLazyDeps reports lazy route imports missing smoke manifest coverage', () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    optimizeDepsInclude: ['present-lazy'],
    manifestEntries: [],
  });

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });

  assert.equal(result.ok, false);
  assert.deepEqual(result.findings.map((finding) => finding.code), [
    'missing-smoke-manifest',
  ]);
  assert.equal(result.findings[0].source, 'web/app/src/app/router.tsx');
  assert.equal(result.findings[0].specifier, '../features/lazy/LazyPage');
});

const fixtureManifestEntry = {
  source: 'web/app/src/app/router.tsx',
  specifier: '../features/lazy/LazyPage',
  smokePaths: ['/lazy/example'],
};

for (const [name, routerSource] of [
  ['deleted import with target still on disk', 'export const page = null;'],
  ['eager import', "import { LazyPage } from '../features/lazy/LazyPage';"],
  ['type-only import', "type Page = typeof import('../features/lazy/LazyPage');"],
  ['unrelated dynamic import', "void import('../features/lazy/LazyPage');"],
  ['unused loader', "function loadPage() { return import('../features/lazy/LazyPage'); }"],
  ['helper returning a different value', [
    "function loadPage() { void import('../features/lazy/LazyPage'); return Promise.resolve({}); }",
    'const Page = lazy(() => loadPage());',
  ].join('\n')],
  ['memoized helper returning a different flight', [
    "function loadPage() { flight ??= import('../features/lazy/LazyPage'); return otherFlight; }",
    'const Page = lazy(() => loadPage());',
  ].join('\n')],
]) {
  test(`stale manifest rejects ${name}`, (t) => {
    const fixture = createFixtureRepo({
      optimizeDepsInclude: ['present-lazy'],
      manifestEntries: [fixtureManifestEntry],
    });
    t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));
    writeFile(fixture.repoRoot, fixtureManifestEntry.source, routerSource);

    const result = analyzeStaticLazyDeps(fixture);

    assert.equal(result.ok, false);
    assert.deepEqual(result.findings.map((finding) => finding.code), ['stale-smoke-manifest']);
    assert.equal(result.findings[0].specifier, fixtureManifestEntry.specifier);
  });
}

test('stale manifest rejects deleted source files and obsolete targets', (t) => {
  const fixture = createFixtureRepo({
    optimizeDepsInclude: ['present-lazy'],
    manifestEntries: [
      fixtureManifestEntry,
      { ...fixtureManifestEntry, source: 'web/app/src/app/deleted.tsx' },
      { ...fixtureManifestEntry, specifier: '../features/deleted/DeletedPage' },
    ],
  });
  t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));

  const result = analyzeStaticLazyDeps(fixture);

  assert.equal(result.ok, false);
  assert.deepEqual(result.findings.map((finding) => finding.code), [
    'stale-smoke-manifest', 'stale-smoke-manifest',
  ]);
  assert.equal(result.findings[0].source, 'web/app/src/app/deleted.tsx');
  assert.equal(result.findings[1].specifier, '../features/deleted/DeletedPage');
});

for (const [name, loader] of [
  ['direct return', "function loadPage() { return import('../features/lazy/LazyPage'); }"],
  ['memoized flight', [
    "let flight: Promise<typeof import('../features/lazy/LazyPage')> | undefined;",
    "function loadPage() { flight ??= import('../features/lazy/LazyPage'); return flight; }",
  ].join('\n')],
]) {
  for (const covered of [true, false]) {
    test(`lazy helper ${name} ${covered ? 'accepts coverage' : 'requires coverage'}`, (t) => {
      const fixture = createFixtureRepo({
        optimizeDepsInclude: ['present-lazy'],
        manifestEntries: covered ? [fixtureManifestEntry] : [],
      });
      t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));
      writeFile(fixture.repoRoot, fixtureManifestEntry.source, [
        loader,
        'const Page = lazy(() => loadPage().then((module) => ({ default: module.LazyPage })));',
        'void loadPage();',
      ].join('\n'));

      const result = analyzeStaticLazyDeps(fixture);

      assert.equal(result.ok, covered);
      assert.deepEqual(result.findings.map((finding) => finding.code), covered ? [] : ['missing-smoke-manifest']);
      assert.deepEqual(result.lazyOnlyDependencies, ['present-lazy']);
      assert.equal(result.lazyEntries.length, 1);
      assert.equal(result.lazyEntries[0].specifier, fixtureManifestEntry.specifier);
    });
  }
}

test('helper-backed lazy imports still reject unoptimized dependencies', (t) => {
  const fixture = createFixtureRepo({ manifestEntries: [fixtureManifestEntry] });
  t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));
  writeFile(fixture.repoRoot, fixtureManifestEntry.source, [
    "function loadPage() { return import('../features/lazy/LazyPage'); }",
    'const Page = lazy(() => loadPage());',
  ].join('\n'));

  const result = analyzeStaticLazyDeps(fixture);

  assert.equal(result.ok, false);
  assert.deepEqual(result.findings.map((finding) => finding.code), ['missing-optimize-dep']);
  assert.equal(result.findings[0].dependency, 'present-lazy');
});

test('helper-backed lazy imports reject unresolved source targets', (t) => {
  const fixture = createFixtureRepo({ manifestEntries: [fixtureManifestEntry] });
  t.after(() => fs.rmSync(fixture.repoRoot, { recursive: true, force: true }));
  writeFile(fixture.repoRoot, fixtureManifestEntry.source, [
    "function loadPage() { return import('../features/lazy/LazyPage'); }",
    'const Page = lazy(() => loadPage());',
  ].join('\n'));
  fs.rmSync(path.join(fixture.repoRoot, 'web/app/src/features/lazy/LazyPage.tsx'));

  const result = analyzeStaticLazyDeps(fixture);

  assert.equal(result.ok, false);
  assert.deepEqual(result.findings.map((finding) => finding.code), ['unresolved-lazy-import']);
  assert.equal(result.findings[0].specifier, fixtureManifestEntry.specifier);
});

test('detectRuntimeFailureSignals catches Vite dev optimized dep failures', () => {
  const signals = detectRuntimeFailureSignals({
    responses: [
      {
        url: 'http://127.0.0.1:3100/node_modules/.vite/deps/chunk.js?v=old',
        status: 504,
        statusText: 'Outdated Optimize Dep',
      },
    ],
    consoleMessages: [
      'TypeError: Failed to fetch dynamically imported module',
    ],
    pageErrors: [],
  });

  assert.deepEqual(signals.map((signal) => signal.code), [
    'outdated-optimize-dep',
    'dynamic-import-fetch-failed',
  ]);
});

test('writeRuntimeSmokeReports stores smoke evidence under tmp/test-governance', () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-vite-lazy-report-'));
  const result = {
    ok: false,
    smokePaths: ['/settings/docs'],
    signals: [
      {
        code: 'dynamic-import-fetch-failed',
        message: 'Failed to fetch dynamically imported module',
      },
    ],
    responseCount: 2,
    consoleErrorCount: 1,
    pageErrorCount: 0,
  };

  const written = writeRuntimeSmokeReports({ repoRoot, result });

  assert.equal(
    written.jsonPath,
    path.join(repoRoot, 'tmp/test-governance/vite-lazy-deps-gate-smoke.json')
  );
  assert.equal(fs.existsSync(written.markdownPath), true);
  const report = JSON.parse(fs.readFileSync(written.jsonPath, 'utf8'));
  assert.equal(report.status, 'failed');
  assert.deepEqual(report.smokePaths, ['/settings/docs']);
  assert.equal(report.signals[0].code, 'dynamic-import-fetch-failed');
});

test('main runs the static gate and returns failure for missing lazy optimizeDeps', async () => {
  const { repoRoot, manifestPath } = createFixtureRepo({
    manifestEntries: [
      {
        source: 'web/app/src/app/router.tsx',
        specifier: '../features/lazy/LazyPage',
        smokePaths: ['/lazy/example'],
      },
    ],
    lazyPageImport: "import MissingLazy from 'missing-lazy';\n",
  });
  let stderr = '';

  const status = await main(['--manifest', manifestPath], {
    repoRoot,
    writeStdout() {},
    writeStderr(text) {
      stderr += text;
    },
  });

  assert.equal(status, 1);
  assert.match(stderr, /missing-optimize-dep/u);
  assert.match(stderr, /missing-lazy/u);
});


test('resolves local and imported named loaders but never treats an eager import as a lazy boundary', (t) => {
  const { repoRoot } = createFixtureRepo();
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  writeFile(repoRoot, 'web/app/src/app/router.tsx', `
    import { lazy } from 'react';
    import { loadRemote as loadAliased } from './loaders';
    import Eager from './Eager';
    const loadFoo = () => import('./Foo');
    const loadUnused = () => import('./Unused');
    const Foo = lazy(loadFoo);
    const Remote = lazy(() => loadAliased().then((module) => ({ default: module.Remote })));
    const NotLazy = lazy(() => Promise.resolve({ default: Eager }));
  `);
  writeFile(repoRoot, 'web/app/src/app/loaders.ts', `
    export function loadRemote() {
      return Promise.all([import('./Remote'), i18nReady()]).then(([module]) => module);
    }
  `);
  for (const name of ['Foo', 'Remote', 'Eager', 'Unused']) writeFile(repoRoot, `web/app/src/app/${name}.tsx`, 'export default null;');
  assert.deepEqual(discoverLazyImports({ repoRoot }).map((entry) => entry.specifier), ['./Foo', './Remote']);
});
