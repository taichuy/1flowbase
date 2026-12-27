const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { exportApplicationTemplate, replaceDirectory, selectionOf } = require('../core.js');

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'template-export-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const target = path.join(root, '@test/demo');
  let pkg = { schema_version: '1flowbase.portable-template/v1', pages: [{ id: 'page-1', title: 'before' }], applications: [], data_models: [], plugins: [], mcp_bundle: { manifest: { exported_at: 'first' } } };
  let disposed = 0;
  let exportFailure = false;
  const requests = [];
  const archiveTools = {
    async splitPackage(value, directory) { fs.mkdirSync(directory, { recursive: true }); fs.writeFileSync(path.join(directory, 'manifest.json'), JSON.stringify({ package: value })); },
    async readPackage(directory) { return JSON.parse(fs.readFileSync(path.join(directory, 'manifest.json'))).package; },
  };
  const dependencies = { archiveTools, loadRootCredentials: () => ({ account: 'fixture', password: 'never-persist' }),
    openTemporaryOwnerSession: async () => ({ cookie: 'fixture-cookie', csrfToken: 'fixture-token', dispose: async () => { disposed++; } }),
    fetchImpl: async (url, options) => {
      if (url.endsWith('/health')) return { ok: true, json: async () => ({ version: '0.4.1' }) };
      requests.push(JSON.parse(options.body));
      if (exportFailure) return { ok: false, status: 503, text: async () => 'fixture unavailable' };
      pkg.mcp_bundle.manifest.exported_at = `export-${requests.length}`;
      return { ok: true, json: async () => ({ data: structuredClone(pkg) }) };
    } };
  const initial = { target, selection: { page_ids: ['page-1'], mcp_instance_ids: ['1flowbase'] }, name: 'Demo' };
  return { target, initial, dependencies, archiveTools, requests, pkg, disposed: () => disposed,
    change: () => { pkg.pages[0].title = 'after'; }, translate: () => { pkg.schema_version = '1flowbase.portable-template/v2'; pkg.i18n_entries = [{ key: 'Reports', locale: 'zh_Hans', translation: '报表' }]; }, fail: () => { exportFailure = true; } };
}

test('first export saves canonical selection without credentials; update reuses it and increments only for changed content', async (t) => {
  const f = fixture(t);
  assert.equal((await exportApplicationTemplate(f.initial, f.dependencies)).release_version, 1);
  const savedBytes = fs.readFileSync(path.join(f.target, 'export.config.json'), 'utf8');
  assert.doesNotMatch(savedBytes, /never-persist|fixture-cookie|fixture-token/);
  assert.equal((await exportApplicationTemplate({ target: f.target }, f.dependencies)).changed, false);
  assert.equal((await f.archiveTools.readPackage(f.target)).release.release_version, 1);
  f.change();
  const updated = await exportApplicationTemplate({ target: f.target }, f.dependencies);
  assert.equal(updated.release_version, 2);
  assert.equal(updated.changed, true);
  assert.deepEqual(f.requests[0], f.requests[2]);
  assert.equal(f.disposed(), 3);
});

test('failed export preserves previous source and reclaims the session', async (t) => {
  const f = fixture(t);
  await exportApplicationTemplate(f.initial, f.dependencies);
  const before = fs.readFileSync(path.join(f.target, 'manifest.json'));
  f.fail();
  await assert.rejects(exportApplicationTemplate({ target: f.target }, f.dependencies), /503/);
  assert.deepEqual(fs.readFileSync(path.join(f.target, 'manifest.json')), before);
  assert.equal(f.disposed(), 2);
  assert.deepEqual(fs.readdirSync(path.dirname(f.target)), ['demo']);
});

test('atomic replacement restores old directory when the final rename fails', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'template-replace-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const target = path.join(root, 'target');
  const staged = path.join(root, 'staged');
  fs.mkdirSync(target); fs.mkdirSync(staged);
  fs.writeFileSync(path.join(target, 'sentinel'), 'old');
  assert.throws(() => replaceDirectory(staged, target, (from, to) => {
    if (from === staged) throw new Error('disk fixture');
    fs.renameSync(from, to);
  }), /disk fixture/);
  assert.equal(fs.readFileSync(path.join(target, 'sentinel'), 'utf8'), 'old');
});

test('rejects empty selections and noncanonical fields before network activity', () => {
  assert.throws(() => selectionOf({}), /at least one/);
  assert.throws(() => selectionOf({ app_ids: ['id'] }), /unknown/);
});


test('translation-only selection is persisted and forwarded without changing message keys', async (t) => {
  const f = fixture(t);
  const selection = { i18n_keys: ['Reports', 'Daily reports', 'Reports'] };
  await exportApplicationTemplate({ ...f.initial, selection }, f.dependencies);
  assert.deepEqual(f.requests[0], {
    page_ids: [], application_ids: [], data_model_ids: [], mcp_instance_ids: [],
    i18n_keys: ['Reports', 'Daily reports'], theme_preset_ids: [], role_codes: [],
  });
  await exportApplicationTemplate({ target: f.target }, f.dependencies);
  assert.deepEqual(f.requests[1], f.requests[0]);
  assert.throws(() => selectionOf({ i18n_keys: [42] }), /invalid selection i18n_keys/);
});


test('v2 translation export is retained in the package and increments the immutable release', async (t) => {
  const f = fixture(t);
  await exportApplicationTemplate(f.initial, f.dependencies);
  f.translate();
  const result = await exportApplicationTemplate({ target: f.target, selection: { i18n_keys: ['Reports'] } }, f.dependencies);
  assert.equal(result.release_version, 2);
  const pkg = await f.archiveTools.readPackage(f.target);
  assert.equal(pkg.schema_version, '1flowbase.portable-template/v2');
  assert.deepEqual(pkg.i18n_entries, [{ key: 'Reports', locale: 'zh_Hans', translation: '报表' }]);
  assert.equal((await exportApplicationTemplate({ target: f.target }, f.dependencies)).changed, false);
});

test('localized page template export rejects missing bilingual translations for sidebar pages, tooltips, tabs, blocks, and block t() literals while exempting slug topbar groups', async (t) => {
  const f = fixture(t);
  let exportedPkg = {
    schema_version: '1flowbase.portable-template/v2',
    pages: [
      { id: 'group-1', kind: 'group', placement: 'topbar', slug: 'route', title: 'route', tooltip: '', tabs: [] },
      {
        id: 'page-1',
        parent_id: 'group-1',
        kind: 'page',
        placement: 'sidebar',
        slug: null,
        title: 'AI chat history',
        tooltip: 'View Agent Flow run logs',
        tabs: [{
          id: 'tab-1',
          title: 'Default',
          is_default: true,
          blocks: [{
            block_id: 'block-1',
            title: 'Agent Flow logs',
            runtime_descriptor: {
              source_code: "export default function B({ ctx }) { return ctx.i18n.t('Select file table'); }\n// ctx.i18n.t('Ignored comment key')"
            }
          }]
        }]
      }
    ],
    applications: [],
    data_models: [],
    plugins: [],
    mcp_bundle: { manifest: { exported_at: 'first' } },
    i18n_entries: [
      { key: 'AI chat history', locale: 'zh_Hans', translation: 'AI 聊天记录' },
      { key: 'AI chat history', locale: 'en_US', translation: 'AI chat history' }
    ]
  };
  const deps = {
    ...f.dependencies,
    fetchImpl: async (url) => {
      if (url.endsWith('/health')) return { ok: true, json: async () => ({ version: '0.6.3' }) };
      return { ok: true, json: async () => ({ data: structuredClone(exportedPkg) }) };
    }
  };
  const selection = { page_ids: ['group-1'], i18n_keys: ['AI chat history'] };
  await assert.rejects(
    exportApplicationTemplate({ ...f.initial, selection }, deps),
    /missing template i18n translations.*View Agent Flow run logs.*Default.*Agent Flow logs.*Select file table/s
  );

  for (const [key, zh] of [
    ['View Agent Flow run logs', '查看 Agent Flow 运行日志'],
    ['Default', '默认'],
    ['Agent Flow logs', 'Agent Flow 日志'],
    ['Select file table', '选择文件表']
  ]) {
    exportedPkg.i18n_entries.push(
      { key, locale: 'zh_Hans', translation: zh },
      { key, locale: 'en_US', translation: key }
    );
  }
  const ok = await exportApplicationTemplate({ ...f.initial, selection }, deps);
  assert.equal(ok.release_version, 1);
});


test('theme-only selection is saved and v3 preserves the preset definition', async (t) => {
  const f = fixture(t);
  const preset = { id: '019f0000-0000-7000-8000-000000000002', name: 'Ocean', description: '',
    primary_color: '#112233', accent_color: '#334455', surface_tint_mode: 'auto', bg_page: null, button_style: 'soft' };
  Object.assign(f.pkg, { schema_version: '1flowbase.portable-template/v3', pages: [], theme_presets: [preset] });
  await exportApplicationTemplate({ ...f.initial, selection: { theme_preset_ids: [preset.id] } }, f.dependencies);
  const exported = await f.archiveTools.readPackage(f.target);
  assert.equal(exported.schema_version, f.pkg.schema_version);
  assert.deepEqual(exported.theme_presets, [preset]);
  assert.deepEqual(f.requests[0].theme_preset_ids, [preset.id]);
  assert.equal((await exportApplicationTemplate({ target: f.target }, f.dependencies)).changed, false);
  assert.deepEqual(f.requests[1], f.requests[0]);
});

test('role-only selection persists unique codes and role changes advance the release', async t => {
  const f = fixture(t);
  for (const role_codes of [null, 'reader', [1], [' ']]) {
    assert.throws(() => selectionOf({ role_codes, page_ids: ['page'] }), /role_codes/);
  }
  const role = { code: 'reader', name: 'Reader', introduction: '', groups: [], own_application_kinds: [] };
  Object.assign(f.pkg, { schema_version: '1flowbase.portable-template/v4', pages: [], roles: [role] });
  await exportApplicationTemplate({ target: f.target, selection: { role_codes: ['reader', 'reader'] } }, f.dependencies);
  assert.deepEqual((await f.archiveTools.readPackage(f.target)).roles, [role]);
  assert.equal((await exportApplicationTemplate({ target: f.target }, f.dependencies)).changed, false);
  assert.deepEqual(f.requests[1].role_codes, ['reader']);
  role.name = 'Updated';
  assert.equal((await exportApplicationTemplate({ target: f.target }, f.dependencies)).release_version, 2);
});
