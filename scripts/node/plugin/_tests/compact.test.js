const test = require('node:test');
const assert = require('node:assert/strict');
const { expandCompactManifest } = require('../compact');

const raw = `manifest_version: 2
plugin_id: example
execution_mode: process_per_call
runtime:
  protocol: stdio_json_multiplex_v1
  entry: bin/example.exe
  capabilities: ["runtime_host_call/v1"]
permission_profiles: {"read":["service.execute"]}
schema_fragments: [[{"type":"object","properties":{"x":{"$s":0}}}],[{"type":"string"}]]
managed: {"module":{"module_id":"example","contributions":[]},"execution_bindings":[]}
managed_service:
  operations:
    - {"interface_id":"example.list","handler":"list","path":"/items","permission_profile":"read","input_schema":{"$s":0},"output_schema":{}}
`;
test('packaging lowers profiles after runtime retargeting, once', () => {
  const full = expandCompactManifest(raw);
  assert.equal(expandCompactManifest(full), full);
  assert.doesNotMatch(full, /permission_profile|schema_fragments|\$s/);
  const managed = JSON.parse(full.match(/^managed: (.*)$/m)[1]);
  assert.deepEqual(managed.module.contributions[0].required_permissions, ['service.execute']);
  assert.equal(managed.execution_bindings[0].runtime.entry, 'bin/example.exe');
  const op = JSON.parse(full.match(/^    - (.*)$/m)[1]);
  assert.equal(op.contribution_id, 'example.list');
  assert.equal(op.input_schema.properties.x.type, 'string');
  assert.equal(op.path, '/api/console/managed-services/example/items');
  for (const bad of [raw.replace('"read"','"other"'), raw.replace('"$s":0','"$s":1'),
    raw.replace('"handler"','"contribution_id"'), raw.replace('"service.execute"','"credential.manage"'),
    raw.replace('"contributions":[]','"contributions":[{"contribution_id":"example.list"}]')]) {
    assert.throws(() => expandCompactManifest(bad));
  }
});

test('compact input rejects ambiguous grants, references and duplicate bindings', () => {
  for (const bad of [
    raw.replace('"service.execute"', '"service.execute","service.execute"'),
    raw.replace('"$s":0', '"$s":0,"type":"number"'),
    raw.replace('"type":"string"', '"$s":0'),
    raw.replace('"execution_bindings":[]', '"execution_bindings":[{"contribution_id":"example.list"}]'),
    raw.replace('"/items"', '"//external"'),
    raw.replace('"handler":"list"', '"handler":" "'),
    raw.replace('manifest_version: 2', 'manifest_version: 1'),
  ]) assert.throws(() => expandCompactManifest(bad));
});

test('schema key tuples preserve names and reject mismatched arity and duplicate keys', () => {
  const keyed = raw.replace('schema_fragments:', 'schema_keys: [["type","description"]]\nschema_fragments:')
    .replace('{"type":"string"}', '{"$k":[0,"string","example"]}');
  const op = JSON.parse(expandCompactManifest(keyed).match(/^    - (.*)$/m)[1]);
  assert.deepEqual(op.input_schema.properties.x, {type: 'string', description: 'example'});
  assert.throws(() => expandCompactManifest(keyed.replace(',"example"]', ']')));
  assert.throws(() => expandCompactManifest(keyed.replace('"description"', '"type"')));
});

test('Windows staging compiles the retargeted runtime without modifying the compact source', t => {
  const fs = require('node:fs');
  const path = require('node:path');
  const { execFileSync } = require('node:child_process');
  const root = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'compact-package-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const plugin = path.join(root, 'example');
  fs.mkdirSync(plugin);
  const source = raw.replace('bin/example.exe', 'bin/example') + 'version: 0.1.0\nvendor: Example\ncontract_version: 1flowbase.extension-bus/v1\n';
  const file = path.join(plugin, 'manifest.yaml');
  fs.writeFileSync(file, source);
  const binary = path.join(root, 'worker.exe');
  fs.writeFileSync(binary, 'fixture');
  const artifact = require('../package').createPluginPackage(plugin, path.join(root, 'out'), {
    runtimeBinaryFile: binary, targetTriple: 'x86_64-pc-windows-msvc',
  });
  const packed = execFileSync('tar', ['-xOzf', artifact.packageFile, './manifest.yaml'], { encoding: 'utf8' });
  assert.equal(fs.readFileSync(file, 'utf8'), source);
  assert.equal(packed, expandCompactManifest(source.replace('bin/example', 'bin/example.exe')));
});

test('fragment fanout cannot make the packager materialize exponentially large output', () => {
  const layers = Array.from({ length: 15 }, () => [[{ $s: 0 }, { $s: 0 }]]);
  layers.push([{ type: 'string' }]);
  assert.throws(() => expandCompactManifest(raw.replace(/^schema_fragments: .*/m,
    `schema_fragments: ${JSON.stringify(layers)}`)), /schema expansion/);
});

test('expanded arrays wrap at record boundaries and preserve operation order', () => {
  const line = raw.match(/^    - .*/m)[0];
  const full = expandCompactManifest(raw.replace(line, `${line}\n${line.replace('example.list', 'example.get').replace('/items','/detail')}`));
  const managed = full.match(/^managed: ([\s\S]+?)\nmanaged_service:/m)[1];
  assert.ok(managed.includes('\n'));
  assert.deepEqual(JSON.parse(managed).execution_bindings.map(item => item.contribution_id), ['example.list', 'example.get']);
});
