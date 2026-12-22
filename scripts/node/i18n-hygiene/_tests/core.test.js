const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const {
  collectI18nHygieneFindings,
  main,
  scanJsonDuplicateKeys
} = require('../core.js');

function writeFile(repoRoot, relativePath, content) {
  const absolutePath = path.join(repoRoot, relativePath);
  fs.mkdirSync(path.dirname(absolutePath), { recursive: true });
  fs.writeFileSync(absolutePath, content, 'utf8');
}

function writeI18nPair(repoRoot, owner, zhContent, enContent) {
  writeFile(
    repoRoot,
    `${owner}/i18n/zh_Hans.json`,
    `${JSON.stringify(zhContent, null, 2)}\n`
  );
  writeFile(
    repoRoot,
    `${owner}/i18n/en_US.json`,
    `${JSON.stringify(enContent, null, 2)}\n`
  );
}

test('scanJsonDuplicateKeys reports duplicate keys with line evidence', () => {
  const findings = scanJsonDuplicateKeys({
    relativePath: 'web/app/src/features/example/i18n/zh_Hans.json',
    content: [
      '{',
      '  "actions": {',
      '    "save": "保存",',
      '    "save": "保存资料"',
      '  }',
      '}'
    ].join('\n')
  });

  assert.equal(findings.length, 1);
  assert.equal(findings[0].severity, 'error');
  assert.equal(findings[0].rule, 'duplicate-json-key');
  assert.equal(findings[0].key, 'actions.save');
  assert.equal(findings[0].line, 4);
});

test('scanJsonDuplicateKeys reports invalid i18n key naming', () => {
  const findings = scanJsonDuplicateKeys({
    relativePath: 'web/app/src/features/example/i18n/zh_Hans.json',
    content: [
      '{',
      '  "signIn": {',
      '    "primaryAction": "登录"',
      '  },',
      '  "k_1069127253": "自动 key"',
      '  "valid_key": "有效"',
      '}'
    ].join('\n')
  });

  const invalidKeyNames = findings.filter(
    (finding) => finding.rule === 'invalid-key-name'
  );

  assert.deepEqual(
    invalidKeyNames.map((finding) => finding.key),
    ['signIn', 'signIn.primaryAction', 'k_1069127253']
  );
  assert.deepEqual(
    invalidKeyNames.map((finding) => finding.line),
    [2, 3, 5]
  );
});

test('scanJsonDuplicateKeys reports generated i18n key names', () => {
  const findings = scanJsonDuplicateKeys({
    relativePath: 'web/app/src/features/example/i18n/en_US.json',
    content: [
      '{',
      '  "auto": {',
      '    "key_nddjpjflog": "Version switching failed",',
      '    "version_switching_failed": "Version switching failed"',
      '  }',
      '}'
    ].join('\n')
  });

  const generatedKeyNames = findings.filter(
    (finding) => finding.rule === 'generated-key-name'
  );

  assert.equal(generatedKeyNames.length, 1);
  assert.equal(generatedKeyNames[0].severity, 'error');
  assert.equal(generatedKeyNames[0].key, 'auto.key_nddjpjflog');
  assert.equal(generatedKeyNames[0].line, 3);
});

test('collectI18nHygieneFindings reports locale and key contract errors', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-hygiene-')
  );
  writeFile(
    repoRoot,
    'web/app/src/features/auth/i18n/zh-CN.json',
    '{"sign_in":{"title":"登录"}}\n'
  );
  writeFile(
    repoRoot,
    'web/app/src/features/auth/i18n/en_US.json',
    '{"sign_in":{"title":"Sign in","submit":"Sign in"}}\n'
  );

  const findings = collectI18nHygieneFindings({ repoRoot });

  assert.equal(
    findings.some((finding) => finding.rule === 'invalid-locale-file-name'),
    true
  );
  assert.equal(
    findings.some((finding) => finding.rule === 'missing-locale-file'),
    true
  );
  assert.equal(
    findings.some((finding) => finding.rule === 'locale-key-mismatch'),
    true
  );
});

test('collectI18nHygieneFindings accepts backend canonical locale names for frontend owners', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-canonical-')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/auth',
    { sign_in: { title: '登录' } },
    { sign_in: { title: 'Sign in' } }
  );

  const findings = collectI18nHygieneFindings({ repoRoot });

  assert.equal(
    findings.some((finding) => finding.rule === 'invalid-locale-file-name'),
    false
  );
  assert.equal(
    findings.some((finding) => finding.rule === 'missing-locale-file'),
    false
  );
});

test('collectI18nHygieneFindings ignores generated plugin install artifacts', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-plugin-install-artifact-')
  );
  writeFile(
    repoRoot,
    'api/plugins/installed/fixture_provider/0.1.0/i18n/en_US.json',
    '{"plugin":{"label":"Fixture Provider"}}\n'
  );

  const findings = collectI18nHygieneFindings({ repoRoot });

  assert.deepEqual(findings, []);
});

test('collectI18nHygieneFindings fails repeated canonical translation vectors', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-value-')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/me',
    {
      actions: {
        save: '保存',
        submit: '保存'
      }
    },
    {
      actions: {
        save: 'Save',
        submit: 'Save'
      }
    }
  );

  const findings = collectI18nHygieneFindings({ repoRoot });
  const duplicates = findings.filter((finding) => finding.rule === 'duplicate-value-in-owner');
  assert.equal(duplicates.length, 2);
  for (const [locale, value] of [['en_US', 'Save'], ['zh_Hans', '保存']]) {
    const duplicate = duplicates.find((finding) => finding.locale === locale);
    assert.equal(duplicate?.severity, 'error', locale);
    assert.equal(duplicate?.value, value, locale);
    assert.deepEqual(duplicate?.keys, ['actions.save', 'actions.submit'], locale);
  }
});

test('collectI18nHygieneFindings reports distinct canonical translations as a collision warning', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-locale-collision-')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/network',
    {
      actions: {
        operation: '操作',
        action_menu: '操作'
      }
    },
    {
      actions: {
        operation: 'Operation',
        action_menu: 'Actions'
      }
    }
  );

  const duplicateValue = collectI18nHygieneFindings({ repoRoot }).find(
    (finding) => finding.rule === 'locale-value-collision'
  );

  assert.equal(duplicateValue?.severity, 'warning');
  assert.equal(duplicateValue?.locale, 'zh_Hans');
  assert.equal(duplicateValue?.value, '操作');
  assert.deepEqual(duplicateValue?.keys, [
    'actions.action_menu',
    'actions.operation'
  ]);
});

test('AC-009 settings labels retain distinct tuned bilingual meanings', () => {
  const repoRoot = path.resolve(__dirname, '../../../..');
  const settingsOwner = 'web/app/src/features/settings';
  const expectedValues = {
    zh_Hans: {
      actions: '操作',
      requestLogApplication: '应用',
      operation: '操作'
    },
    en_US: {
      actions: 'Actions',
      requestLogApplication: 'Application',
      operation: 'Operation'
    }
  };
  for (const [locale, expected] of Object.entries(expectedValues)) {
    const settingsResource = JSON.parse(
      fs.readFileSync(
        path.join(repoRoot, settingsOwner, 'i18n', `${locale}.json`),
        'utf8'
      )
    );
    const applicationManagementResource = JSON.parse(
      fs.readFileSync(
        path.join(
          repoRoot,
          settingsOwner,
          'components/application-management/i18n',
          `${locale}.json`
        ),
        'utf8'
      )
    );

    assert.equal(
      Object.hasOwn(applicationManagementResource.auto, 'application_management_application'),
      false,
      'retired application label must not return after its UI consumer is removed'
    );
    assert.equal(
      applicationManagementResource.auto.application_management_actions,
      expected.actions
    );
    assert.equal(
      settingsResource.auto.request_log_application,
      expected.requestLogApplication
    );
    assert.equal(settingsResource.auto.operation, expected.operation);
  }
});

test('AC-009 retired role permission technical-tab locale keys stay removed', () => {
  const repoRoot = path.resolve(__dirname, '../../../..');
  const localeDirectory = path.join(
    repoRoot,
    'web/app/src/features/settings/i18n'
  );
  const retiredKeys = [
    'agent_application',
    'application',
    'basic_configuration',
    'basic_general',
    'data_source_external_data_source',
    'model_supplier_state_model',
    'permission_role_permission',
    'permission_update_failed',
    'permissions_updated_successfully',
    'plugin_configuration_plugin_config',
    'publish_endpoint',
    'subsystem_embedded_app',
    'system_management',
    'team',
    'user',
    'workflow'
  ];

  for (const locale of ['zh_Hans', 'en_US']) {
    const resource = JSON.parse(
      fs.readFileSync(path.join(localeDirectory, `${locale}.json`), 'utf8')
    );
    for (const key of retiredKeys) {
      assert.equal(
        Object.hasOwn(resource.auto, key),
        false,
        `${locale} still contains retired role permission key auto.${key}`
      );
    }
  }
});

test('collectI18nHygieneFindings keeps cross-owner duplicate keys and values out of the default gate', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-cross-owner-')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/auth',
    { actions: { save: '保存' } },
    { actions: { save: 'Save' } }
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/me',
    { actions: { save: '保存' } },
    { actions: { save: 'Save profile' } }
  );

  const findings = collectI18nHygieneFindings({ repoRoot });

  assert.equal(
    findings.some((finding) => finding.rule === 'duplicate-key-across-owners'),
    false
  );
  assert.equal(
    findings.some(
      (finding) => finding.rule === 'duplicate-value-across-owners'
    ),
    false
  );
});

test('collectI18nHygieneFindings can include cross-owner advisory findings on demand', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-cross-owner-advisory-')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/auth',
    { actions: { save: '保存' } },
    { actions: { save: 'Save' } }
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/me',
    { actions: { save: '保存' } },
    { actions: { save: 'Save profile' } }
  );

  const findings = collectI18nHygieneFindings({
    repoRoot,
    includeCrossOwnerWarnings: true
  });

  assert.equal(
    findings.some(
      (finding) =>
        finding.rule === 'duplicate-key-across-owners' &&
        finding.severity === 'warning'
    ),
    true
  );
  assert.equal(
    findings.some(
      (finding) =>
        finding.rule === 'duplicate-value-across-owners' &&
        finding.severity === 'warning'
    ),
    true
  );
});

test('collectI18nHygieneFindings warns on frontend i18n keys without code references', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-unused-')
  );
  writeFile(
    repoRoot,
    'web/app/src/shared/i18n/app-i18n.ts',
    [
      'const appTranslationLoaders = {',
      '  example: {',
      "    zh_Hans: () => import('../../features/example/i18n/zh_Hans.json'),",
      "    en_US: () => import('../../features/example/i18n/en_US.json')",
      '  }',
      '} as const;'
    ].join('\n')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/example',
    {
      actions: {
        save: '保存',
        stale: '废弃'
      }
    },
    {
      actions: {
        save: 'Save',
        stale: 'Stale'
      }
    }
  );
  writeFile(
    repoRoot,
    'web/app/src/features/example/pages/ExamplePage.tsx',
    [
      "import { i18nText } from '../../../shared/i18n/text';",
      '',
      'export function ExamplePage() {',
      "  return i18nText('example', 'actions.save');",
      '}'
    ].join('\n')
  );

  const findings = collectI18nHygieneFindings({ repoRoot });
  const unusedKeys = findings
    .filter((finding) => finding.rule === 'unused-i18n-key')
    .map((finding) => finding.key);

  assert.deepEqual(unusedKeys, ['actions.stale']);
  assert.equal(
    findings.some(
      (finding) =>
        finding.rule === 'unused-i18n-key' && finding.severity === 'warning'
    ),
    true
  );
});

test('collectI18nHygieneFindings resolves statically imported frontend namespaces', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-static-imports-')
  );
  writeFile(
    repoRoot,
    'web/app/src/shared/i18n/app-i18n.ts',
    [
      "import appShellZhHans from '../../app-shell/i18n/zh_Hans.json';",
      "import appShellEnUS from '../../app-shell/i18n/en_US.json';",
      '',
      'const appTranslationResources = {',
      '  zh_Hans: {',
      '    appShell: appShellZhHans',
      '  },',
      '  en_US: {',
      '    appShell: appShellEnUS',
      '  }',
      '} as const;'
    ].join('\n')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/app-shell',
    {
      auto: {
        workbench: '工作台',
        stale: '废弃'
      }
    },
    {
      auto: {
        workbench: 'Workbench',
        stale: 'Stale'
      }
    }
  );
  writeFile(
    repoRoot,
    'web/app/src/routes/route-config.ts',
    [
      'export const APP_ROUTES = [',
      "  { id: 'home', navLabelKey: 'auto.workbench' }",
      '];'
    ].join('\n')
  );

  const findings = collectI18nHygieneFindings({ repoRoot });
  const unusedKeys = findings
    .filter((finding) => finding.rule === 'unused-i18n-key')
    .map((finding) => finding.key);

  assert.deepEqual(unusedKeys, ['auto.stale']);
});

for (const [entryKind, entrySource] of [
  ['lazy resource import', "void import('./resources/registry').then(({ applicationTranslationResources }) => register(applicationTranslationResources));"],
  ['static resource import', "import { applicationTranslationResources } from './resources/registry'; register(applicationTranslationResources);"],
  ['resource re-export', "export { applicationTranslationResources } from './resources/registry';"],
]) {
  test(`collectI18nHygieneFindings follows ${entryKind} across owners without suppressing unused keys`, (t) => {
    const repoRoot = fs.mkdtempSync(
      path.join(os.tmpdir(), 'oneflowbase-i18n-split-registry-')
    );
    t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
    writeFile(repoRoot, 'web/app/src/shared/i18n/app-i18n.ts', entrySource);
    writeFile(repoRoot, 'web/app/src/shared/i18n/resources/registry.ts', [
      "import '../app-i18n';", // Cycle must not loop or lose the resource owner.
      "import shellZh from '../../../app-shell/i18n/zh_Hans.json';",
      "import shellEn from '../../../app-shell/i18n/en_US.json';",
      'export const applicationTranslationResources = {',
      '  zh_Hans: { appShell: shellZh },',
      '  en_US: { appShell: shellEn }',
      '};',
    ].join('\n'));
    // A locale import in a disconnected module is not an application namespace.
    writeFile(repoRoot, 'web/app/src/shared/i18n/disconnected-registry.ts', [
      "import shellZh from '../../app-shell/i18n/zh_Hans.json';",
      'const resources = { zh_Hans: { disconnected: shellZh } };',
    ].join('\n'));
    writeI18nPair(repoRoot, 'web/app/src/app-shell', {
      auto: {
        assistant_activity_duration_minutes: '耗时',
        assistant_settings_refresh_failed: '刷新失败',
        stale: '失效',
        disconnected_only: '未注册',
        unknown_namespace_only: '未知命名空间',
      },
    }, {
      auto: {
        assistant_activity_duration_minutes: 'Duration',
        assistant_settings_refresh_failed: 'Refresh failed',
        stale: 'Stale',
        disconnected_only: 'Not registered',
        unknown_namespace_only: 'Unknown namespace',
      },
    });
    writeFile(repoRoot, 'web/app/src/features/agent-flow/Assistant.tsx', [
      "const duration = i18nText('appShell', 'auto.assistant_activity_duration_minutes');",
      "const disconnected = i18nText('disconnected', 'auto.disconnected_only');",
      "const unknown = i18nText('missingNamespace', 'auto.unknown_namespace_only');",
    ].join('\n'));
    writeFile(repoRoot, 'web/app/src/features/agent-flow/AssistantError.tsx', [
      "const { t } = useTranslation('appShell');",
      "const failure = t('auto.assistant_settings_refresh_failed');",
    ].join('\n'));

    const findings = collectI18nHygieneFindings({ repoRoot });
    const unused = findings.filter((finding) => finding.rule === 'unused-i18n-key');

    assert.deepEqual(unused.map((finding) => finding.key).sort(), [
      'auto.disconnected_only', 'auto.stale', 'auto.unknown_namespace_only',
    ]);
    assert.ok(unused.every((finding) => finding.severity === 'warning'));
    assert.ok(unused.every((finding) => finding.owner === 'web/app/src/app-shell'));
    assert.equal(findings.some((finding) => finding.severity === 'error'), false);
  });
}

test('collectI18nHygieneFindings keeps same-owner labelKey literals as frontend i18n references', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-label-key-')
  );
  writeFile(
    repoRoot,
    'web/app/src/shared/i18n/app-i18n.ts',
    [
      'const appTranslationLoaders = {',
      '  applications: {',
      "    zh_Hans: () => import('../../features/applications/i18n/zh_Hans.json'),",
      "    en_US: () => import('../../features/applications/i18n/en_US.json')",
      '  }',
      '} as const;'
    ].join('\n')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/applications',
    {
      auto: {
        api: 'API',
        logs: '日志',
        stale: '废弃'
      }
    },
    {
      auto: {
        api: 'API',
        logs: 'Logs',
        stale: 'Stale'
      }
    }
  );
  writeFile(
    repoRoot,
    'web/app/src/features/applications/lib/application-sections.ts',
    [
      "const SECTION_DEFINITIONS = [{ labelKey: 'auto.api' }];",
      '',
      'export function getSections(t) {',
      '  return SECTION_DEFINITIONS.map((section) => t(section.labelKey));',
      '}'
    ].join('\n')
  );
  writeFile(
    repoRoot,
    'web/app/src/features/applications/pages/ApplicationLogsPage.tsx',
    [
      "import { useTranslation } from 'react-i18next';",
      '',
      'export function ApplicationLogsPage() {',
      "  const { t } = useTranslation('applications');",
      "  return t('auto.logs');",
      '}'
    ].join('\n')
  );

  const findings = collectI18nHygieneFindings({ repoRoot });
  const unusedKeys = findings
    .filter((finding) => finding.rule === 'unused-i18n-key')
    .map((finding) => finding.key);

  assert.deepEqual(unusedKeys, ['auto.stale']);
});

test('collectI18nHygieneFindings retains nested owners without matching adjacent prefixes', (t) => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-i18n-nested-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const parent = 'web/app/src/features/example';
  const child = `${parent}/nested`;
  const adjacent = `${parent}-other`;
  for (const owner of [parent, child, adjacent]) {
    writeI18nPair(repoRoot, owner,
      { shared: '共享', stale: '废弃' },
      { shared: 'Shared', stale: 'Stale' });
  }
  writeFile(repoRoot, `${child}/component.ts`, "export const labelKey = 'shared';\n");
  writeFile(repoRoot, `${adjacent}/component.ts`, "export const labelKey = 'stale';\n");

  const unused = collectI18nHygieneFindings({ repoRoot })
    .filter((finding) => finding.rule === 'unused-i18n-key');

  assert.deepEqual(unused.map(({ owner, key }) => `${owner}:${key}`).sort(), [
    `${parent}:stale`, `${child}:stale`, `${adjacent}:shared`
  ].sort());
  assert.ok(unused.every((finding) => finding.severity === 'warning'));
});

test('collectI18nHygieneFindings does not report provider i18n keys as unused frontend keys', () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-provider-unused-')
  );
  writeI18nPair(
    repoRoot,
    'api/plugins/templates/provider_fixture',
    { provider: { label: '供应商' } },
    { provider: { label: 'Provider' } }
  );

  const findings = collectI18nHygieneFindings({ repoRoot });

  assert.equal(
    findings.some((finding) => finding.rule === 'unused-i18n-key'),
    false
  );
});

test('main writes i18n hygiene report and fails on blocking findings', async () => {
  const repoRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'oneflowbase-i18n-main-')
  );
  writeI18nPair(
    repoRoot,
    'web/app/src/features/auth',
    { title: '登录', submit: '登录' },
    { title: 'Sign in', submit: 'Sign in' }
  );

  let stderr = '';
  const status = await main([], {
    repoRoot,
    writeStdout() {},
    writeStderr(text) {
      stderr += text;
    }
  });

  assert.equal(status, 1);
  assert.match(stderr, /duplicate-value-in-owner/u);
  assert.equal(
    fs.existsSync(
      path.join(repoRoot, 'tmp', 'test-governance', 'i18n-hygiene.json')
    ),
    true
  );
});


test('missing translations cannot downgrade a duplicate value to a collision warning', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-incomplete-vector-'));
  try {
    writeI18nPair(root, 'web/app/src/features/me',
      { actions: { save: '保存', submit: '保存' } },
      { actions: { save: 'Save' } });
    const findings = collectI18nHygieneFindings({ repoRoot: root });
    assert.ok(findings.some((finding) => finding.rule === 'locale-key-mismatch' && finding.severity === 'error'));
    assert.ok(findings.some((finding) => finding.rule === 'duplicate-value-in-owner' && finding.severity === 'error'));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a distinct third translation does not hide a repeated vector', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-mixed-vectors-'));
  try {
    writeI18nPair(root, 'web/app/src/features/me',
      { actions: { save: '保存', submit: '保存', archive: '保存' } },
      { actions: { save: 'Save', submit: 'Save', archive: 'Archive' } });
    const findings = collectI18nHygieneFindings({ repoRoot: root });
    assert.ok(findings.some((finding) => finding.rule === 'duplicate-value-in-owner' && finding.severity === 'error'));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});


test('one scan reuses its frontend inventory and bootstrap reads without caching later edits', (t) => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-scan-reuse-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const owner = 'web/app/src/features/example';
  const bootstrap = 'web/app/src/shared/i18n/app-i18n.ts';
  const registry = 'web/app/src/shared/i18n/registry.ts';
  writeI18nPair(repoRoot, owner, { title: '标题' }, { title: 'Title' });
  writeFile(repoRoot, bootstrap, "import './registry';");
  writeFile(repoRoot, registry, "import './app-i18n';\nimport exampleZh from '../../features/example/i18n/zh_Hans.json';\nconst resources = { example: exampleZh };\ni18nText('example', 'title');");
  const reads = new Map();
  const walks = new Map();
  for (const [method, counts] of [['readFileSync', reads], ['readdirSync', walks]]) {
    const original = fs[method];
    t.mock.method(fs, method, (...args) => {
      const file = String(args[0]);
      counts.set(file, (counts.get(file) || 0) + 1);
      return original(...args);
    });
  }

  assert.deepEqual(collectI18nHygieneFindings({ repoRoot }), []);
  assert.equal(walks.get(path.join(repoRoot, 'web/app/src')), 1);
  assert.equal(reads.get(path.join(repoRoot, bootstrap)), 1);
  assert.equal(reads.get(path.join(repoRoot, registry)), 1);
  assert.ok([...walks.values()].every((count) => count === 1));

  writeFile(repoRoot, registry, "import './app-i18n';");
  const nextFindings = collectI18nHygieneFindings({ repoRoot });
  assert.deepEqual(nextFindings.map(({ rule, severity, key }) => ({ rule, severity, key })), [
    { rule: 'unused-i18n-key', severity: 'warning', key: 'title' }
  ]);
});

test('locale pairs require nonblank leaves and the same interpolation inputs, not word order or multiplicity', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'locale-inputs-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  writeI18nPair(root, 'web/app/src/features/fixtures',
    { blank: '　', same: '{{a}}/{{b}}/{{a}}', name: '你好 {{name}}', absent: '共计' },
    { blank: 'Clear', same: '{{ b }} / {{a}}', name: 'Hello {{nane}}', absent: '{{count}} total' });
  const errors = collectI18nHygieneFindings({ repoRoot: root }).filter(f => f.severity === 'error');
  assert.deepEqual(errors.map(f => `${f.rule}:${f.key}`).sort(), [
    'empty-translation:blank', 'interpolation-mismatch:absent', 'interpolation-mismatch:name'
  ]);
});

test('static consumers catch bilingual deletion even when the last key disappears', (t) => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-missing-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const owner = 'web/app/src/features/example';
  writeI18nPair(repoRoot, owner, {}, {});
  writeFile(repoRoot, 'web/app/src/shared/i18n/app-i18n.ts', [
    "import exampleZh from '../../features/example/i18n/zh_Hans.json';",
    'const resources = { example: exampleZh };'
  ].join('\n'));
  writeFile(repoRoot, `${owner}/Page.tsx`, [
    "const { t } = useTranslation('example');",
    "t('actions.missing');",
    "i18nText('example', 'title');",
    "const status = 'pending';",
    't(`status.${status}`);',
    "other.t('unrelated');",
    "t('from_another_bundle', { ns: 'other' });",
    "t('optional', { defaultValue: 'Optional' });",
    "// t('retired');"
  ].join('\n'));
  const errors = collectI18nHygieneFindings({ repoRoot }).filter(f => f.severity === 'error');
  assert.deepEqual(errors.map(f => [f.rule, f.key, f.line]).sort(), [
    ['missing-i18n-key', 'actions.missing', 2],
    ['missing-i18n-key', 'title', 3]
  ]);
});

test('nested frontend messages count as references and report missing targets', (t) => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-nested-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const owner = 'web/app/src/features/example';
  writeI18nPair(repoRoot, owner,
    { action: '删除', button: '$t(action)' },
    { action: 'Delete', button: '$t(removed)' });
  writeFile(repoRoot, `${owner}/Page.tsx`, "const labelKey = 'button';");
  const findings = collectI18nHygieneFindings({ repoRoot });
  assert.deepEqual(findings.map(f => [f.rule, f.key, f.locale, f.severity]), [
    ['missing-i18n-key', 'removed', 'en_US', 'error']
  ]);
});
