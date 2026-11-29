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

const settingsShell = 'web/app/src/features/settings/pages/settings-page/shell';

function createSettingsRegistryFixture(t) {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-vite-registry-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const manifestPath = path.join(repoRoot, 'manifest.json');
  const registry = `${settingsShell}/settings-section-registry.ts`;
  const alternate = `${settingsShell}/alternate-registry.ts`;
  const page = `${settingsShell}/SettingsSectionBody.tsx`;
  const writeManifest = (source, specifier) => writeFile(repoRoot, 'manifest.json', JSON.stringify({
    entries: [{ source, specifier, smokePaths: ['/settings/ui'] }],
  }));
  const writeOptimization = (...dependencies) => writeFile(repoRoot, 'web/app/vite.config.ts',
    `export default { optimizeDeps: { include: ${JSON.stringify(dependencies)} } };`);
  const writePage = (registryImport) => writeFile(repoRoot, page, [
    "import {lazy} from 'react';",
    `import {settingsSections} from '${registryImport}';`,
    'const View=lazy(settingsSections.ui);',
    'export function Body(){return <View/>;}',
  ].join('\n'));

  writeFile(repoRoot, 'web/app/package.json', JSON.stringify({
    dependencies: { 'present-lazy': '1.0.0', 'missing-lazy': '1.0.0' },
  }));
  writeFile(repoRoot, 'web/app/src/main.tsx', [
    "import { Body } from './features/settings/pages/settings-page/shell/SettingsSectionBody';",
    'export { Body };',
  ].join('\n'));
  writeFile(repoRoot, registry, "export const settingsSections = { ui: () => import('./Covered') };\n");
  writeFile(repoRoot, alternate, "export const settingsSections = { ui: () => import('./Actual') };\n");
  writeFile(repoRoot, `${settingsShell}/Covered.tsx`,
    "import 'present-lazy'; export default function Covered(){return null;}\n");
  writeFile(repoRoot, `${settingsShell}/Actual.tsx`,
    "import 'missing-lazy'; export default function Actual(){return null;}\n");
  writeManifest(registry, './Covered');
  writeOptimization('present-lazy');
  writePage('./settings-section-registry');
  return { repoRoot, manifestPath, registry, alternate, page, writeManifest, writeOptimization, writePage };
}

test('settings smoke evidence follows the import changed by the exact QA probe', (t) => {
  const { repoRoot, manifestPath, registry, alternate, page, writeManifest, writeOptimization, writePage } =
    createSettingsRegistryFixture(t);
  const analyze = () => analyzeStaticLazyDeps({ repoRoot, manifestPath });
  const entries = (result) => result.lazyEntries.map(({ source, specifier, resolved, line }) =>
    [source, specifier, resolved, line]);
  const findings = (result) => result.findings.map(({ code, dependency, files, source, specifier }) =>
    code === 'missing-optimize-dep' ? [code, dependency, files] : [code, source, specifier]);
  const missingOptimization = ['missing-optimize-dep', 'missing-lazy', [`${settingsShell}/Actual.tsx`]];
  const staleCoverage = ['stale-smoke-manifest', registry, './Covered'];

  const intended = analyze();
  assert.equal(intended.ok, true);
  assert.deepEqual(entries(intended), [[registry, './Covered', `${settingsShell}/Covered.tsx`, 1]]);

  // Only the imported module changes; the old smoke receipt remains in place.
  writePage('./alternate-registry');
  const switched = analyze();
  assert.deepEqual(findings(switched), [
    missingOptimization, ['missing-smoke-manifest', alternate, './Actual'], staleCoverage,
  ]);
  assert.equal(switched.ok, false);
  assert.deepEqual(entries(switched), [[alternate, './Actual', `${settingsShell}/Actual.tsx`, 1]]);

  writeFile(repoRoot, page, [
    "import {lazy} from 'react';",
    "const View=lazy(() => import('./Actual'));",
    'export function Body(){return <View/>;}',
  ].join('\n'));
  const direct = analyze();
  assert.equal(direct.ok, false);
  assert.deepEqual(findings(direct), [
    missingOptimization, ['missing-smoke-manifest', page, './Actual'], staleCoverage,
  ]);
  assert.deepEqual(entries(direct), [[page, './Actual', `${settingsShell}/Actual.tsx`, 2]]);

  writePage('./alternate-registry');
  writeManifest(alternate, './Actual');
  writeOptimization('present-lazy', 'missing-lazy');
  const repaired = analyze();
  assert.equal(repaired.ok, true);
  assert.deepEqual(findings(repaired), []);
  assert.deepEqual(entries(repaired), entries(switched));
});

for (const [shape, prelude, overwrite] of [
  ['later spread',
    "const overrides: Partial<Record<string, () => Promise<typeof import('./Actual')>>> = { ui: () => import('./Actual') };",
    '...overrides'],
  ['duplicate identifier', '', "ui: () => import('./Actual')"],
  ['duplicate quoted key with a non-inline loader', "const actual = () => import('./Actual');", "'ui': actual"],
  ['computed key', "const key = 'ui';", "[key]: () => import('./Actual')"],
  ['escaped key', '', String.raw`'u\u0069': () => import('./Actual')`],
]) {
  test(`settings registry refuses to certify a loader overwritten by a ${shape}`, (t) => {
    const { repoRoot, manifestPath, registry } = createSettingsRegistryFixture(t);
    const analyze = () => analyzeStaticLazyDeps({ repoRoot, manifestPath });
    const covered = analyze();
    assert.equal(covered.ok, true);
    assert.deepEqual(covered.lazyEntries.map(({ specifier }) => specifier), ['./Covered']);

    // Only the imported registry changes: the renderer and old smoke receipt are unchanged.
    writeFile(repoRoot, registry, [
      ...(prelude ? [prelude] : []),
      'export const settingsSections = {',
      "  ui: () => import('./Covered'),",
      `  ${overwrite},`,
      '};',
    ].join('\n'));
    const overwritten = analyze();
    assert.equal(overwritten.ok, false);
    assert.deepEqual(overwritten.lazyEntries, []);
    assert.deepEqual(overwritten.findings.map(({ code, source, specifier }) => [code, source, specifier]), [
      ['unsupported-settings-registry-shape', registry, undefined],
      ['stale-smoke-manifest', registry, './Covered'],
    ]);

    fs.writeFileSync(manifestPath, JSON.stringify({ entries: [] }));
    const withoutReceipt = analyze();
    assert.equal(withoutReceipt.ok, false);
    assert.deepEqual(withoutReceipt.findings.map(({ code }) => code), ['unsupported-settings-registry-shape']);
  });
}

test('settings registry proves the complete rendered loader, not an import prefix', (t) => {
  const { repoRoot, manifestPath, registry } = createSettingsRegistryFixture(t);
  const analyze = () => analyzeStaticLazyDeps({ repoRoot, manifestPath });
  const writeLoader = (expression) => writeFile(repoRoot, registry,
    `export const settingsSections = { ui: ${expression} };`);

  writeLoader("() => import('./Covered').then(({ Covered }) => ({ default: Covered }))");
  assert.equal(analyze().ok, true);
  assert.deepEqual(analyze().lazyEntries.map(({ specifier }) => specifier), ['./Covered']);

  for (const expression of [
    "() => import('./Covered').then(() => import('./Actual'))",
    "() => import('./Covered').then(({ Covered }) => ({ default: Covered })).then(() => import('./Actual'))",
    "() => import('./Covered').then(({ Covered }) => ({ default: import('./Actual') }))",
    "() => import('./Covered') && import('./Actual')",
  ]) {
    writeLoader(expression);
    const result = analyze();
    assert.equal(result.ok, false, expression);
    assert.deepEqual(result.lazyEntries, []);
    assert.deepEqual(result.findings.map(({ code }) => code), [
      'unsupported-settings-registry-shape',
      'stale-smoke-manifest',
    ]);
  }
});

test('settings registry honors a named alias and resolves only rendered members relative to their owner', (t) => {
  const { repoRoot, manifestPath, page, writeManifest } = createSettingsRegistryFixture(t);
  const registry = 'web/app/src/features/settings/lib/registries/index.ts';
  const target = '../../pages/settings-page/shell/Covered';
  writeFile(repoRoot, registry, [
    "export const settingsSections = { 'ui-view': () => import('../../pages/settings-page/shell/Actual') };",
    'export const sectionLoaders = {',
    `  'ui-view': () => import('${target}'),`,
    "  prefetch: () => import('../../pages/settings-page/shell/Actual'),",
    '};',
  ].join('\n'));
  writeFile(repoRoot, page, [
    "import {lazy} from 'react';",
    "import { type Metadata, sectionLoaders as registry } from '../../../lib/registries';",
    "const View = lazy(registry['ui-view']);",
    'const Unused = lazy(registry.prefetch);',
    'export function Body(){return <View/>;}',
  ].join('\n'));
  const uncovered = analyzeStaticLazyDeps({ repoRoot, manifestPath });
  assert.deepEqual(uncovered.findings.map(({ code }) => code), ['missing-smoke-manifest', 'stale-smoke-manifest']);
  writeManifest(registry, target);

  const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });
  assert.deepEqual(result.findings, []);
  assert.equal(result.ok, true);
  assert.deepEqual(result.lazyEntries, [{
    source: registry,
    line: 3,
    specifier: target,
    resolved: `${settingsShell}/Covered.tsx`,
    requiresSmokeManifest: true,
  }]);
});

test('settings registry rejects shadowed loaders and JSX lookalikes in strings', (t) => {
  const { repoRoot, manifestPath, page, registry } = createSettingsRegistryFixture(t);
  for (const body of [
    'export function Body(settingsSections) { const View = lazy(settingsSections.ui); return <View/>; }',
    "const View = lazy(settingsSections.ui); export function Body(){return '<View/>';}",
  ]) {
    writeFile(repoRoot, page, [
      "import {lazy} from 'react';",
      "import {settingsSections} from './settings-section-registry';",
      body,
    ].join('\n'));
    const result = analyzeStaticLazyDeps({ repoRoot, manifestPath });
    assert.equal(result.ok, false);
    assert.deepEqual(result.lazyEntries, []);
    assert.deepEqual(result.findings.map(({ code, source, specifier }) => [code, source, specifier]), [
      ['stale-smoke-manifest', registry, './Covered'],
    ]);
  }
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
