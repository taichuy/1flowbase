const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const { BACKEND_SHARDS } = require('../../verify/backend-targets.js');
const { buildBackendCommands } = require('../../verify/backend.js');
const { buildCoverageBackendCommands } = require('../../verify/coverage.js');
const { DEFAULT_AGGREGATE_SCOPES } = require('../../github-quality-gate/commands.js');

const repoRoot = path.resolve(__dirname, '../../../..');
// Current workspace uses explicit member paths and literal package names. Fail closed
// if that shape changes; Cargo compilation alone cannot prove own-target coverage.
function workspacePackages() {
  const manifest = fs.readFileSync(path.join(repoRoot, 'api/Cargo.toml'), 'utf8');
  const members = manifest.match(/members\s*=\s*\[([\s\S]*?)\]/u);
  assert.ok(members, 'workspace must declare explicit members');
  return [...members[1].matchAll(/"([^"]+)"/gu)].map(([, member]) => {
    const cargo = fs.readFileSync(path.join(repoRoot, 'api', member, 'Cargo.toml'), 'utf8');
    const name = cargo.match(/\[package\]\s*\nname\s*=\s*"([^"]+)"/u);
    assert.ok(name, `missing package identity: ${member}`);
    return name[1];
  });
}

function assertCovered(members, shards) {
  const covered = new Set(shards.flatMap((shard) => shard.packages));
  assert.deepEqual([...covered].sort(), [...members].sort(), 'workspace targets must all be covered');
}

test('check/clippy and CI tests cover every current Rust workspace member', () => {
  const members = workspacePackages();
  assertCovered(members, BACKEND_SHARDS);
  const options = { repoRoot, cargoJobs: 2, cargoParallelism: 2, cargoTestThreads: 2, env: { QUALITY_GATE_SCOPE: 'ci' } };
  const commands = DEFAULT_AGGREGATE_SCOPES.filter((scope) => scope.startsWith('repo-backend-test-'))
    .flatMap((scope) => buildBackendCommands({ ...options, target: 'test', shard: scope.replace('repo-backend-test-', '') }));
  commands.push(...buildCoverageBackendCommands(options));
  assertCovered(members, commands.map(({ args }) => ({
    packages: args.filter((value, index) => args[index - 1] === '--package'),
  })));
});

test('workspace inventory rejects a new unassigned member and stale package target', () => {
  const members = workspacePackages();
  assert.throws(() => assertCovered([...members, 'new-unassigned-crate'], BACKEND_SHARDS));
  assert.throws(() => assertCovered(members.filter((name) => name !== 'interface-runtime'), BACKEND_SHARDS));
});

test('API app checks and every hash shard select all actual API owners', () => {
  const packages = require('../../testing/contracts/api-source-owners.js').apiSourceOwners(repoRoot).map((owner) => owner.packageName);
  assert.deepEqual(packages, [
    'api-server', 'api-host-kernel', 'api-public-gateway', 'api-applications', 'api-console-settings', 'api-mcp',
    'api-plugins-models', 'api-console-interaction',
  ], 'all eight current API owners must be selected in registry order');
  for (const shard of ['apps', ...Array.from({ length: 4 }, (_, index) => `api-server-${index + 1}-of-4`)]) {
    const [command] = buildBackendCommands({ repoRoot, cargoJobs: 2, cargoTestThreads: 2, target: shard === 'apps' ? 'clippy' : 'test', shard });
    const selected = command.args.filter((_arg, index) => command.args[index - 1] === '--package');
    for (const name of packages) assert.ok(selected.includes(name), `${shard} must select ${name}`);
    if (shard !== 'apps') assert.deepEqual(selected, packages);
  }
  // A fixture containing only Root cannot accidentally issue absent API packages.
  const [command] = buildBackendCommands({ repoRoot: '/repo-root', cargoJobs: 2, cargoTestThreads: 2, target: 'test', shard: 'api-server-1-of-4' });
  assert.deepEqual(command.args.filter((_arg, index) => command.args[index - 1] === '--package'), ['api-server']);
});


test('managed MCP regressions remain mounted by their library owner', () => {
  for (const [source, mount] of [
    ['_tests/mcp_routes/managed_service_mcp.rs', 'managed_service_mcp.rs'],
    ['routes/mcp_protocol/result_delivery/_tests/media.rs', 'routes/mcp_protocol/result_delivery/media.rs'],
    ['routes/mcp_protocol/_tests/target_error_diagnostics.rs', 'routes/mcp_protocol/virtual_ui.rs'],
  ]) {
    const sourceRoot = path.join(repoRoot, 'api/crates/api/mcp/src');
    assert.match(fs.readFileSync(path.join(sourceRoot, source), 'utf8'), /#\[(?:tokio::)?test\]/u);
    assert.ok(fs.readFileSync(path.join(sourceRoot, mount), 'utf8').includes(`#[path = "${source.startsWith('routes/') ? '_tests/' + path.basename(source) : source}"]`));
  }
});

test('gateway batches select each owning binary once and require every original witness', () => {
  const workflow = fs.readFileSync(path.join(repoRoot, '.github/workflows/gateway-target-handoff.yml'), 'utf8');
  const checkBatches = (start, end, expected) => {
    const section = workflow.slice(workflow.indexOf(`- name: ${start}`), workflow.indexOf(`- name: ${end}`));
    const batches = section.split(/^ +log=/mu).slice(1);
    const logs = batches.map(batch => batch.split('\n', 1)[0]);
    assert.equal(new Set(logs).size, expected.length, `${start}: separate evidence per binary`);
    assert.equal(batches.length, expected.length);
    assert.equal(section.match(/\bcargo test\b/gu)?.length, expected.length);
    for (const [target, selectors, extra] of expected) {
      const command = `cargo test --locked --manifest-path api/Cargo.toml -p ${target} -- "\${selectors[@]}" > "$log" 2>&1`;
      const batch = batches.find(text => text.includes(command));
      assert.ok(batch, `${start}: missing ${target}`);
      assert.deepEqual(batch.match(/selectors=\(([^)]+)\)/u)?.[1].trim().split(/\s+/u), selectors, target);
      const receipt = 'node scripts/node/verify/cargo-test-results.js "$log" -- "${selectors[@]}"';
      assert.ok(batch.split('\n').some(line => line.trim() === `${receipt} ${extra}`.trim()), `${target}: missing required witness`);
    }
  };
  checkBatches('Verify weak-network delivery', 'Build API artifact for local runtime', [
    ['api-host-kernel --lib', ['transport_session_lifecycle'], ''],
    ['api-server --test api_public_api', ['responses_websocket::tests::turn_finalization'], ''],
    ['api-public-gateway --lib', ['routes::application_public_api::openai::tests'],
      'external_protocol_context_cannot_claim_host_transport_connection_scope'],
  ]);
  checkBatches('Existing failover', 'PostgreSQL first writer', [
    ['orchestration-runtime --lib', ['answer_and_failover', 'transport_retry', 'llm_metrics'], ''],
    ['control-plane --lib', ['provider_session', 'native_transport'], ''],
    ['api-public-gateway --lib', ['provider_session::tests',
      'responses_session_identity_reaches_native_input_and_headerless_continuation',
      'claude_code_session_header_fills_missing_metadata_session_id'], ''],
  ]);
});


test('identity CI follows its route owner and retains the Root acceptance targets', () => {
  const authentication = fs.readFileSync(path.join(repoRoot, '.github/workflows/github-authentication.yml'), 'utf8');
  assert.equal(authentication.split('      - api/crates/api/console-interaction/src/routes/identity/**').length - 1, 2);
  assert.ok(authentication.includes('-p api-console-interaction --lib external_auth'));
  for (const [pkg, target, filters, log] of [
    ['api-server', '--lib --test api_private_contracts --test api_private_routes --features tikv-jemallocator/stats', 'external_auth me_authentication_methods', 'api-auth'],
    ['storage-durable-postgres', '--lib', 'binding_targets authentication_http_authority', 'postgres'],
  ]) {
    const commands = authentication.split('\n').filter((line) => line.trimStart().startsWith('cargo test ') && line.includes(` -p ${pkg} `));
    const evidence = `tmp/test-governance/github-authentication/ci/${log}.log`;
    assert.equal(commands.length, 1, `one Cargo invocation for ${pkg}`);
    assert.ok(commands[0].endsWith(`-p ${pkg} ${target} -- ${filters} 2>&1 | tee ${evidence}`));
    assert.ok(authentication.includes(`node scripts/node/verify/cargo-test-results.js ${evidence} -- ${filters}`));
  }
  const external = 'api/crates/api/console-interaction/src/routes/identity/external_auth';
  for (const [mount, leaf] of [['event_projection.rs', '_tests/security.rs'], ['transaction.rs', '_tests/transaction_tests.rs']]) {
    assert.ok(fs.readFileSync(path.join(repoRoot, external, mount), 'utf8').includes(`#[path = "${leaf}"]`));
    assert.match(fs.readFileSync(path.join(repoRoot, external, leaf), 'utf8'), /#\[(?:tokio::)?test\]/u);
  }
});
