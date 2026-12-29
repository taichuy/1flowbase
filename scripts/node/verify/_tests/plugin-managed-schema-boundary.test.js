const assert = require('node:assert/strict');
const path = require('node:path');
const test = require('node:test');
const { productionRustSources } = require('../../testing/contracts/rust-sources.js');

const root = path.resolve(__dirname, '../../../..');
const read = (relative) => productionRustSources(path.join(root, relative));

test('PDM boundary keeps manifest as the single additive declaration', () => {
  const manifest = [
    'api/crates/extension-package-runtime/src/manifest_v1.rs',
    'api/crates/extension-package-runtime/src/manifest_v1/frontend_blocks.rs',
  ].map(read).join('\n');
  const compiler = read('api/crates/plugin-framework/src/managed_schema/mod.rs');
  const adapter = read('api/crates/storage/durable/postgres/src/managed_schema_repository.rs');

  assert.match(manifest, /pub data_models: Vec<crate::PluginDataModelContribution>/);
  assert.doesNotMatch(`${manifest}\n${compiler}`, /extension_field_slot/);
  assert.doesNotMatch(adapter, /drop\s+(table|column)|rename\s+column|alter\s+column/i);
});

test('PDM production path consumes compiler, preview, apply, and retain lifecycle', () => {
  const composition = read(
    'api/crates/api/plugins-models/src/routes/plugins_and_models/plugins/extension_center/managed_schema.rs',
  );
  const lifecycle = read(
    'api/crates/api/plugins-models/src/routes/plugins_and_models/plugins/extension_center/interface.rs',
  );
  const upload = read(
    'api/crates/api/plugins-models/src/routes/plugins_and_models/plugins/extension_center/upload.rs',
  );

  const host = read('api/crates/api/kernel/src/host/plugin_execution.rs');
  const install = read('api/crates/control-plane/src/plugin_management/install');
  const activation = read('api/crates/control-plane/src/plugin_management/managed_activation');
  // Follow the install command and its receipt, not the former HTTP-local planner.
  assert.match(upload, /api_host_kernel::plugin_execution::install_extension_node_plugin\(/);
  assert.match(host, /\.install_extension_node_plugin_with_schema_and_risk\(command, risk_override\)/);
  assert.match(install, /apply_manifest_schema\(\s*&self\.repository,\s*actor\.current_workspace_id,\s*&manifest\s*,?\s*\)/);
  assert.match(activation, /prepare_managed_schema_plan\(\s*repository,\s*workspace,\s*owner,\s*&manifest\.data_models\s*,?\s*\)/);
  assert.match(activation, /repository\.apply_managed_schema\(&plan\)/);
  assert.match(upload, /managed_schema::responses\(schema\)/);

  assert.match(composition, /control_plane::plugin_management::prepare_managed_schema_plan\(/);
  assert.doesNotMatch(composition, /compile_managed_schema_plan\(/);
  assert.match(activation, /compile_managed_schema_plan\(/);
  assert.match(activation, /repository\.preview_managed_schema\(&plan\)/);
  assert.match(composition, /apply_managed_schema/);
  for (const action of ['Disable', 'Delete']) {
    const arm = lifecycle.split(`ExtensionCenterInput::${action}(`)[1]?.split('ExtensionCenterInput::')[0];
    assert.match(arm ?? '', /\bretain_managed_schema\(/, `${action} must retain managed schema`);
  }
});

test('PDM ports do not expose SQL, connection, or runtime transport details', () => {
  const contract = read('api/crates/control-plane-contracts/src/ports/extension_ports/managed_schema.rs');
  assert.doesNotMatch(contract, /sqlx|PgPool|Connection|raw_sql|local_path|stdio|http|grpc/i);
});
