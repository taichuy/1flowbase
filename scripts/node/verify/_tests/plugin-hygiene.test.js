'use strict';

const assert = require('node:assert/strict');
const test = require('node:test');
const { inspect } = require('../plugin-hygiene.js');

const host = 'api/crates/runtime-extension-host/src/';
const owner = `${host}worker_supervisor.rs`;
const other = `${host}runtime_host.rs`;
const web = 'web/app/src/settings.tsx';
const spawn = 'let mut cmd = Command::new(bin);';
const clean = `${spawn} cmd.env_clear();`;

for (const [rule, cases] of Object.entries({
  'plugin-identity-branch': [
    [other, 'if m.plugin_id.as_str() == "acme.echo" && m.publisher_namespace == "acme" {}'],
    [other, 'match (plugin_id, publisher) { ("echo", "acme") => run(), _ => () }'],
    [other, 'if matches!(m.plugin_id.as_str(), "@acme/echo") {}'],
    [other, 'if service.plugin_code == "example" {}'],
    [other, 'if "acme" == m.publisher_namespace {}'],
    [web, "if (info.pluginId === 'acme.echo') render();"],
  ],
  'plugin-private-data': [
    [other, 'let collection = "request_logs";'],
    [other, 'PluginDataTarget { collection_name: "ssh_hosts".into() }'],
    [other, 'root.join("installed").join("echo")'],
    [other, 'root.join("plugins/capability-plugins/1flowbase/private.json")'],
    [other, 'root.join("plugins/host-extensions/acme.echo/private.json")'],
    [web, "read('/plugins/acme.echo/data/items')"],
  ],
  'plugin-worker-spawn': [
    [other, 'tokio::process::Command :: new(binary);'],
    [`${host}nested/worker_supervisor.rs`, spawn],
    [other, '#[cfg(test)] mod tests {}\nstd::process::Command::new(bin);'],
  ],
  'plugin-worker-env': [
    [owner, `${spawn} other.env_clear(); cmd.spawn();`],
    [owner, `${spawn} cmd.spawn(); cmd.env_clear();`],
    [owner, `${clean} cmd.envs(std::env::vars());`],
    [owner, `${clean} cmd.env("SECRET", secret);`],
    [owner, `${clean} for key in ["LANG", "DATABASE_URL"] { if let Some(value) = env::var_os(key) { cmd.env(key, value); } }`],
    [other, 'cmd.env("X", std::env::var("DATABASE_URL")?);'],
  ],
})) {
  test(`plugin hygiene blocks ${rule}`, () => {
    for (const [file, source] of cases) {
      const hits = inspect(file, source);
      assert.ok(hits.some(hit => hit.rule === rule && hit.file === file && hit.line > 0), source);
    }
  });
}

test('plugin hygiene accepts generic contracts, isolated workers, builtin frontend and test fixtures', () => {
  for (const [file, source] of [
    [other, 'if a.plugin_id == b.plugin_id && m.publisher_namespace == expected {}'],
    [other, 'let collection = manifest.collection_name; root.join("plugins/capability-plugins/1flowbase");'],
    [other, '// Command::new(bin)\n#[cfg(test)] mod tests { fn fake() { Command::new(bin); } }'],
    [other, 'let diagnostic = "Command::new()";'],
    [other, 'include_str!("../../../plugins/capability-plugins/1flowbase/i18n/en_US.json")'],
    [other, 'put("plugins/dependencies.json");'],
    [owner, `${clean} for key in ["LANG", "TZ"] { if let Some(value) = env::var_os(key) { cmd.env(key, value); } }`],
    [owner, `${clean} cmd.env("TMPDIR", &temp.0); cmd.spawn();`],
    [`${host}_tests/example.rs`, spawn],
    ['api/apps/api-server/src/main.rs', spawn],
    [web, "// if (pluginId === 'x') {}\nif (pluginId === selected.pluginId) render();"],
  ]) assert.deepEqual(inspect(file, source), [], source);
});

test('only the existing branding binding is observation-only, not new branches in the same owner', () => {
  const file = 'api/apps/api-server/src/extension_bus/interface_contributions/system.rs';
  const source = require('node:fs').readFileSync(require('node:path').resolve(__dirname, '../../../..', file), 'utf8');
  const changed = source.replace('"commercial-license"', '"new-license"');
  assert.ok(inspect(file, source).every(hit => hit.observation));
  assert.ok(inspect(file, changed).some(hit => !hit.observation));
  assert.ok(inspect(file, source + source).some(hit => !hit.observation));
});

test('repo-hygiene blocks worker bypass in the production source scan', () => {
  const { scanSourceFile } = require('../../repo-hygiene/core.js');
  const findings = scanSourceFile({ relativePath: other, content: spawn });
  assert.ok(findings.some(item => item.rule === 'plugin-worker-spawn' && item.severity === 'error'));
});

test('worker policy accepts the audited environment but not additional keys or host PATH', () => {
  const source = require('node:fs').readFileSync(require('node:path').resolve(__dirname, '../../../..', owner), 'utf8');
  assert.deepEqual(inspect(owner, source), []);
  for (const change of [
    source.replace('"ALL_PROXY", "NO_PROXY"', '"ALL_PROXY", "API_DATABASE_URL"'),
    source.replace('lookup(&spelling)', 'lookup("API_MASTER_KEY")'),
    source.replace('command.env("HOME", &home)', 'command.env("HOME", env::var_os("HOME").unwrap())'),
    source.replace('lookup("API_WORKER_TOOL_DIRS")', 'lookup("PATH")'),
    source.replace('command.env_clear();', ''),
  ]) {
    assert.notEqual(change, source);
    assert.ok(inspect(owner, change).some(hit => hit.rule === 'plugin-worker-env'));
  }
});
