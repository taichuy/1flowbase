const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const repoRoot = path.resolve(__dirname, "..", "..", "..", "..");

function readVerifyWorkflow() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "workflows", "verify.yml"),
    "utf8",
  );
}

function readQualityGateWorkflow() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "workflows", "quality-gate.yml"),
    "utf8",
  );
}

function readContainerImagesWorkflow() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "workflows", "container-images.yml"),
    "utf8",
  );
}

function readAiGatewayConcurrencyWorkflow() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "workflows", "ai-gateway-concurrency.yml"),
    "utf8",
  );
}

function readFoundationContractsWorkflow() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "workflows", "foundation-contracts.yml"),
    "utf8",
  );
}

function readReleaseRollbackGateWorkflow() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "workflows", "release-rollback-gate.yml"),
    "utf8",
  );
}

function readApiServerDockerfile() {
  return fs.readFileSync(
    path.join(repoRoot, "docker", "api-server.Dockerfile"),
    "utf8",
  );
}

function readQualityGateAction() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "actions", "quality-gate", "action.yml"),
    "utf8",
  );
}

function readMiddlewareCompose() {
  return fs.readFileSync(
    path.join(repoRoot, "docker", "docker-compose.middleware.yaml"),
    "utf8",
  );
}

test('source-only Rust matrix scope does not provision Cargo or restore Cargo downloads', () => {
  const { buildBackendCommands } = require('../../verify/backend.js');
  for (const workflow of [readVerifyWorkflow(), readQualityGateWorkflow()]) {
    const matrixJob = workflow.match(/^  repo-backend-gate:\n(?:^    .*\n|^\n)*/mu)?.[0];
    assert.ok(matrixJob);
    assert.match(matrixJob, /uses: dtolnay\/rust-toolchain@stable\n +if: \$\{\{ matrix\.scope != 'repo-backend-static' \}\}/u);
    assert.match(matrixJob, /scope: \$\{\{ matrix\.scope \}\}/u);
    assert.match(matrixJob, /name: test-governance-\$\{\{ matrix\.scope \}\}/u);
  }
  assert.match(readQualityGateWorkflow(), /id: release_seed_api\n +if: \$\{\{ steps\.release_seed_arch\.outputs\.cache_arch != '' \}\}\n +uses: actions\/cache\/restore@v5/u);
  const [scanner, ...other] = buildBackendCommands({ repoRoot, target: 'static' });
  assert.deepEqual(other, []);
  assert.match(scanner.args[0], /tooling\.js$/u);
  assert.deepEqual(scanner.args.slice(1), ['check-rust-backend']);
});

test('full CI checks types through Clippy while the lighter PR lane retains cargo check', () => {
  const { BACKEND_SHARDS } = require('../../verify/backend-targets.js');
  const { buildBackendCommands } = require('../../verify/backend.js');
  const { DEFAULT_AGGREGATE_SCOPES, REPO_BACKEND_COMPONENT_SCOPES, buildGateCommand } = require('../commands.js');
  const workflow = readQualityGateWorkflow();
  const backendJob = workflow.slice(workflow.indexOf('  repo-backend-gate:'), workflow.indexOf('  coverage-frontend-gate:'));
  const matrix = backendJob.slice(0, backendJob.indexOf('    steps:'));
  const scopes = [...matrix.matchAll(/- (repo-backend-\S+)/gu)].map((match) => match[1]);
  assert.deepEqual(scopes, REPO_BACKEND_COMPONENT_SCOPES);
  assert.ok(DEFAULT_AGGREGATE_SCOPES.every((scope) => !scope.startsWith('repo-backend-check-')));
  const { buildPrVerifyPlan } = require('../../gate-router/core.js');
  for (const shard of BACKEND_SHARDS) {
    const options = { repoRoot, cargoJobs: 2, cargoTestThreads: 1, shard: shard.key };
    const [check] = buildBackendCommands({ ...options, target: 'check' });
    const [clippy] = buildBackendCommands({ ...options, target: 'clippy' });
    assert.deepEqual(check.args.slice(1), clippy.args.slice(1, -3).filter((arg) => arg !== '--all-targets'));
    assert.deepEqual(check.env, clippy.env);
    assert.ok(DEFAULT_AGGREGATE_SCOPES.includes(`repo-backend-clippy-${shard.key}`));
    assert.ok(buildPrVerifyPlan().backendScopes.includes(`repo-backend-check-${shard.key}`));
    assert.deepEqual(buildGateCommand({ repoRoot, scope: `repo-backend-check-${shard.key}` }).args.slice(-2), ['check', shard.key]);
  }
});

test('full CI requires 24 owners while equivalent focused and ordinary manual scopes remain available', () => {
  const { DEFAULT_AGGREGATE_SCOPES, buildGateCommand } = require('../commands.js');
  const workflow = readQualityGateWorkflow();
  const backendJob = workflow.slice(workflow.indexOf('  repo-backend-gate:'), workflow.indexOf('  coverage-frontend-gate:'));
  const aggregateScopes = workflow.match(/INPUT_EXPECTED_SCOPES: '([^']+)'/u)[1].split(',');
  assert.deepEqual(aggregateScopes, DEFAULT_AGGREGATE_SCOPES);
  const removedShards = ['control-plane', ...Array.from({ length: 4 }, (_, index) => `api-server-${index + 1}-of-4`)];
  for (const shard of removedShards) {
    const scope = `repo-backend-test-${shard}`;
    assert.ok(!backendJob.includes(`- ${scope}\n`));
    assert.ok(!DEFAULT_AGGREGATE_SCOPES.includes(scope));
    assert.ok(workflow.slice(0, workflow.indexOf('\npermissions:')).includes(`- ${scope}\n`));
    assert.deepEqual(buildGateCommand({ repoRoot, scope }).args.slice(-2), ['test', shard]);
  }
  for (let index = 1; index <= 4; index += 1) {
    assert.ok(DEFAULT_AGGREGATE_SCOPES.includes(`repo-backend-test-storage-postgres-${index}-of-4`));
  }
  assert.equal(DEFAULT_AGGREGATE_SCOPES.length, 24);
  assert.ok(DEFAULT_AGGREGATE_SCOPES.includes('repo-backend-static'));
  assert.match(backendJob, /node scripts\/node\/test-backend\.js --skip-static-gate --package runtime-profile --lib\n +--filter _tests::fingerprint_tests::host_fingerprint_hashes_sorted_fallback_identifiers --exact/u);
  assert.ok(backendJob.includes("if: ${{ startsWith(matrix.scope, 'repo-backend-test-storage-postgres-') }}"));
  assert.ok(!backendJob.includes("startsWith(matrix.scope, 'repo-backend-test-api-server-')"));
  const singleScopeJob = workflow.slice(workflow.indexOf('  single-scope-gate:'), workflow.indexOf('  plugin-composition-2007:'));
  assert.match(singleScopeJob, /uses: taiki-e\/install-action@nextest\n +if: .*startsWith\(inputs\.scope, 'repo-backend-test-api-server-'\)/u);
  for (const scope of ['coverage-backend-control-plane', 'coverage-backend-api-server-merge',
    'coverage-backend-orchestration-runtime', 'coverage-backend-runtime-extension-host',
    'coverage-backend-storage-postgres-merge', 'repo-backend-history-maintenance']) {
    assert.ok(DEFAULT_AGGREGATE_SCOPES.includes(scope));
  }
  for (const [scope, target] of [
    ['repo-backend-image-llm-vision', 'image-llm-vision'],
    ['repo-backend-official-i18n-seed', 'official-i18n-seed'],
    ['backend-consistency-control-runtime', 'control-runtime'],
    ['backend-consistency-storage', 'storage'],
    ['backend-consistency-api', 'api'],
  ]) {
    assert.ok(!DEFAULT_AGGREGATE_SCOPES.includes(scope));
    assert.ok(!backendJob.includes(`- ${scope}\n`));
    assert.ok(workflow.slice(0, workflow.indexOf('\npermissions:')).includes(`- ${scope}\n`));
    assert.equal(buildGateCommand({ repoRoot, scope }).args.at(-1), target);
  }
});

test('manual scopes skip Rust prerequisites they cannot consume', () => {
  const workflow = readQualityGateWorkflow();
  const job = workflow.slice(workflow.indexOf('  single-scope-gate:'), workflow.indexOf('  plugin-composition-2007:'));
  const step = (anchor) => {
    const lines = job.split('\n');
    const start = lines.findIndex((line) => line.startsWith(`      - ${anchor}`));
    assert.notEqual(start, -1, anchor);
    const next = lines.findIndex((line, index) => index > start && line.startsWith('      - '));
    return lines.slice(start, next === -1 ? undefined : next).join('\n');
  };
  assert.match(step('uses: dtolnay/rust-toolchain@stable'),
    /if: \$\{\{ !startsWith\(inputs\.scope, 'repo-frontend'\) && inputs\.scope != 'coverage-frontend' \}\}/u);
  assert.match(step('uses: taiki-e/install-action@cargo-llvm-cov'),
    /if: \$\{\{ inputs\.scope == 'coverage' \|\| startsWith\(inputs\.scope, 'coverage-backend'\) \}\}/u);
  assert.match(step('name: Restore release-seeded Cargo downloads'),
    /if: \$\{\{ steps\.release_seed_arch\.outputs\.cache_arch != '' \}\}/u);
});

test('complete tooling lane prepares and requires the real Docker recovery fixture', () => {
  for (const workflow of [readQualityGateWorkflow(), readVerifyWorkflow()]) {
    const tooling = workflow.slice(workflow.indexOf('  repo-tooling-gate:'), workflow.indexOf('  repo-frontend-gate:'));
    assert.match(tooling, /run: docker pull alpine:3\.20/u);
    assert.match(tooling, /REQUIRE_DOCKER_RECOVERY_EVIDENCE: "1"/u);
    assert.ok(tooling.indexOf('docker pull alpine:3.20') < tooling.indexOf('- uses: ./.github/actions/quality-gate'));
  }
});

test("root_1998_pg_shards_prepare_locked_metadata_before_offline_dependency_tests", () => {
  const action = readQualityGateAction();
  const preparation = action.indexOf("- id: quality-gate-metadata-dependencies");
  const gate = action.indexOf("- id: quality-gate\n");
  assert.ok(preparation >= 0 && preparation < gate);
  assert.match(
    action.slice(preparation, action.indexOf("- id: quality-gate-postgres")),
    /if: \$\{\{ startsWith\(inputs\.scope, 'repo-backend-test-storage-postgres-'\) \|\| startsWith\(inputs\.scope, 'coverage-backend-storage-postgres-sharded-'\) \|\| inputs\.scope == 'coverage-backend-storage-postgres' \}\}[\s\S]*run: cargo fetch --locked --manifest-path api\/Cargo\.toml/u,
  );
  const dependencyTest = fs.readFileSync(
    path.join(repoRoot, "api/crates/control-plane-postgres-tests/tests/dependency_boundaries.rs"),
    "utf8",
  );
  assert.match(dependencyTest, /command\.arg\("metadata"\)/u);
  assert.match(dependencyTest, /\.args\(\[\s*"--locked",\s*"--offline",\s*"--format-version",\s*"1",\s*"--manifest-path"/u);
});

function readGitHubAutomationDocs() {
  return fs.readFileSync(
    path.join(repoRoot, ".github", "GITHUB_AUTOMATION.md"),
    "utf8",
  );
}

function readReactDoctorConfig() {
  return JSON.parse(
    fs.readFileSync(
      path.join(repoRoot, "web", "app", "doctor.config.json"),
      "utf8",
    ),
  );
}

function extractPushBranches(workflow) {
  const match = workflow.match(
    /push:\n\s+branches:\n(?<branches>(?:\s+- .+\n)+)/u,
  );
  assert.ok(match, "verify workflow must declare push branches");

  return match.groups.branches
    .split(/\r?\n/u)
    .map((line) => line.trim().replace(/^- /u, ""))
    .filter(Boolean);
}

test("verify workflow runs on beta, main and latest but only publishes quality reports on latest pushes", () => {
  const workflow = readVerifyWorkflow();

  assert.deepEqual(extractPushBranches(workflow), ["beta", "main", "latest"]);
  assert.match(
    workflow,
    /concurrency:\n\s+group: verify-\$\{\{ github\.ref_name \}\}\n\s+cancel-in-progress: true/u,
  );
  assert.match(
    workflow,
    /INPUT_PUBLISH_ISSUE: \$\{\{ github\.event_name == 'push' && github\.ref == 'refs\/heads\/latest' \}\}/u,
  );
  assert.match(
    workflow,
    /INPUT_PUBLISH_PR_COMMENT: \$\{\{ github\.event_name == 'pull_request' && github\.event\.pull_request\.head\.repo\.full_name == github\.repository \}\}/u,
  );
  assert.match(workflow, /INPUT_PR_NUMBER: \$\{\{ github\.event\.pull_request\.number \}\}/u);
  assert.doesNotMatch(workflow, /INPUT_PUBLISH_ISSUE: .+refs\/heads\/main/u);
});

test("Delivery 1898 provider conformance pins every reusable action", () => {
  const workflow = readVerifyWorkflow();
  const providerConformance = workflow.slice(
    workflow.indexOf("  provider-conformance:"),
    workflow.indexOf("  repo-tooling-gate:"),
  );

  assert.match(providerConformance, /uses: actions\/checkout@v6/u);
  assert.match(providerConformance, /uses: dtolnay\/rust-toolchain@stable/u);
  assert.doesNotMatch(providerConformance, /^\s*uses:\s+(?!\.\/)[^\s@]+\s*$/mu);
  assert.match(
    providerConformance,
    /cargo build --manifest-path "\$\{plugin_dir\}\/Cargo\.toml"/u,
  );
  assert.doesNotMatch(
    providerConformance,
    /cargo test --manifest-path "\$\{plugin_dir\}\/Cargo\.toml"/u,
  );
  assert.match(
    providerConformance,
    /scope: provider-conformance/u,
  );
});
test("verify workflow runs lightweight merge gates before one aggregate report", () => {
  const workflow = readVerifyWorkflow();

  assert.match(workflow, /plan-verify-scopes:\n\s+runs-on: ubuntu-latest/u);
  assert.match(workflow, /gate-router --pr-plan-json --base-ref/u);
  for (const [job, condition] of [
    ['repo-tooling-gate', "tooling == 'true'"],
    ['repo-frontend-gate', "frontend == 'true'"],
    ['repo-backend-gate', "backend != '[]'"],
  ]) {
    assert.ok(workflow.includes(`  ${job}:\n    needs: plan-verify-scopes\n    if: needs.plan-verify-scopes.outputs.${condition}`));
  }
  assert.match(workflow, /fail-fast: false/u);
  assert.match(workflow, /scope: \$\{\{ fromJSON\(needs.plan-verify-scopes.outputs.backend\) \}\}/u);
  assert.doesNotMatch(workflow, /- repo-backend-clippy-core-libs/u);
  assert.doesNotMatch(workflow, /- repo-backend-test-control-plane/u);
  assert.doesNotMatch(workflow, /- repo-backend-test-api-server/u);
  assert.doesNotMatch(workflow, /- repo-backend-test-plugin-runner/u);
  assert.doesNotMatch(workflow, /backend-consistency-gate:/u);
  assert.doesNotMatch(workflow, /coverage-frontend-gate:/u);
  assert.doesNotMatch(workflow, /coverage-backend-gate:/u);
  assert.match(
    workflow,
    /verify:\n\s+needs:\n\s+- repo-tooling-gate\n\s+- repo-frontend-gate\n\s+- repo-backend-gate\n\s+- foundation-contract-gate/u,
  );
  assert.match(
    workflow,
    /foundation-contract-gate:\n\s+needs: plan-verify-scopes\n\s+uses: \.\/\.github\/workflows\/foundation-contracts\.yml/u,
  );
  assert.match(workflow, /scope: repo-tooling/u);
  assert.match(workflow, /scope: repo-frontend-pr/u);
  assert.match(workflow, /scope: \$\{\{ matrix\.scope \}\}/u);
  assert.match(
    workflow,
    /start_postgres: "false"/u,
  );
  assert.match(workflow, /name: test-governance-repo-tooling/u);
  assert.match(workflow, /name: test-governance-repo-frontend-pr/u);
  assert.match(workflow, /name: test-governance-\$\{\{ matrix\.scope \}\}/u);
  assert.match(workflow, /INPUT_EXPECTED_SCOPES: \$\{\{ needs.plan-verify-scopes.outputs.expected_scopes \}\}/u);
  assert.match(workflow, /github-quality-gate-aggregate\.js\n +if: needs\.plan-verify-scopes\.result == 'success'.*',foundation-contracts,'/u);
  assert.match(
    workflow,
    /INPUT_PUBLISH_PR_COMMENT: \$\{\{ github\.event_name == 'pull_request' && github\.event\.pull_request\.head\.repo\.full_name == github\.repository \}\}/u,
  );
  assert.match(workflow, /merge-multiple: false/u);
  assert.match(
    workflow,
    /node scripts\/node\/cli\/quality\/github-quality-gate-aggregate\.js/u,
  );
});

test("AC-005/012 foundation contracts keep PR fast and full AI evidence nightly/manual", () => {
  const fastWorkflow = readFoundationContractsWorkflow();
  const fullAiWorkflow = readAiGatewayConcurrencyWorkflow();
  const verifyWorkflow = readVerifyWorkflow();
  const qualityGateWorkflow = readQualityGateWorkflow();

  assert.match(fastWorkflow, /^name: foundation contract evidence/mu);
  const trigger = fastWorkflow.slice(fastWorkflow.indexOf('\non:'), fastWorkflow.indexOf('\npermissions:'));
  assert.match(trigger, /workflow_call:/u);
  assert.match(fastWorkflow, /workflow_dispatch:/u);
  assert.doesNotMatch(trigger, /pull_request:/u);
  assert.doesNotMatch(trigger, /push:/u);
  assert.match(trigger, /target_ref:[\s\S]*base_ref:[\s\S]*foundation:[\s\S]*lane:/u);
  assert.match(
    fastWorkflow,
    /concurrency:\n\s+group: foundation-contract-evidence-\$\{\{ github\.workflow \}\}-\$\{\{ github\.event_name \}\}-\$\{\{ github\.ref \}\}-\$\{\{ inputs\.target_ref \|\| github\.sha \}\}-\$\{\{ inputs\.lane \|\| 'pr-evidence' \}\}\n\s+cancel-in-progress: true/u,
    "independent caller lanes must not cancel each other's foundation receipts",
  );
  assert.match(fastWorkflow, /foundation-contracts/u);
  assert.match(fastWorkflow, /name: test-governance-foundation-contracts-/u);
  assert.match(fastWorkflow, /timeout-minutes: 40/u);
  assert.doesNotMatch(fastWorkflow, /timeout-minutes: (?:6\d|[7-9]\d|[1-9]\d{2,})/u);

  const candidateCheckoutJobs = [
    ['ai-gateway-fast', 'mcp-gateway-fast'],
    ['mcp-gateway-fast', 'application-backend-fast'],
    ['application-backend-fast', 'native-react-fast'],
    ['native-react-fast', 'aggregate'],
    ['aggregate', null],
  ];
  for (const [job, nextJob] of candidateCheckoutJobs) {
    const jobStart = fastWorkflow.indexOf(`  ${job}:`);
    const jobEnd = nextJob ? fastWorkflow.indexOf(`\n  ${nextJob}:`, jobStart + 3) : fastWorkflow.length;
    const jobSource = fastWorkflow.slice(jobStart, jobEnd);
    assert.match(
      jobSource,
      /uses: actions\/checkout@v5\n\s+with:\n\s+ref: \$\{\{ needs\.route\.outputs\.candidate_sha \}\}/u,
      `${job} must execute the route candidate SHA`,
    );
  }

  assert.doesNotMatch(fullAiWorkflow, /^\s*pull_request:/mu);
  assert.doesNotMatch(fullAiWorkflow, /branches: \[dev\]/u);
  assert.match(fullAiWorkflow, /timeout-minutes: 55/u);
  assert.match(fullAiWorkflow, /workflow_call:/u);
  assert.match(fullAiWorkflow, /workflow_dispatch:/u);
  assert.match(
    fullAiWorkflow,
    /name: Resolve PostgreSQL 18 backup toolchain[\s\S]*node scripts\/node\/postgres-toolchain\/cli[.]js[\s\S]*API_POSTGRES_PG_[^\n]*DUMP[^\n]*RESTORE[^\n]*PATH[\s\S]*GITHUB_ENV/u,
    "AI Gateway must start api-server with a PostgreSQL 18 backup toolchain matching its service database",
  );

  assert.match(verifyWorkflow, /foundation-contract-gate:[\s\S]*uses: \.\/\.github\/workflows\/foundation-contracts\.yml/u);
  assert.match(qualityGateWorkflow, /foundation-contract-gate:[\s\S]*uses: \.\/\.github\/workflows\/foundation-contracts\.yml/u);
  assert.match(qualityGateWorkflow, /aggregate:[\s\S]*needs:[\s\S]*- foundation-contract-gate/u);
  assert.match(qualityGateWorkflow, /INPUT_EXPECTED_SCOPES: .*foundation-contracts/u);

  const nextFoundationJob = {
    'mcp-gateway-fast': 'application-backend-fast',
    'application-backend-fast': 'native-react-fast',
  };
  for (const job of Object.keys(nextFoundationJob)) {
    const jobStart = fastWorkflow.indexOf(`  ${job}:`);
    const nextJob = fastWorkflow.indexOf(`\n  ${nextFoundationJob[job]}:`, jobStart + 3);
    const jobSource = fastWorkflow.slice(jobStart, nextJob === -1 ? undefined : nextJob);
    assert.match(jobSource, /services:\n\s+postgres:\n\s+image: postgres:18\.4/u);
    assert.match(jobSource, /API_DATABASE_URL: postgres:\/\/postgres:1flowbase@127\.0\.0\.1:5432\/1flowbase/u);
    assert.match(jobSource, /DATABASE_URL: postgres:\/\/postgres:1flowbase@127\.0\.0\.1:5432\/1flowbase/u);
  }

  const docs = readGitHubAutomationDocs();
  assert.match(docs, /below one hour/u);
  assert.match(docs, /three or fewer gates repeatedly fail online/u);
  assert.match(docs, /not\s+configured as required checks/u);
});

test("Rust workflow caches include branch-owned AI Gateway results", () => {
  const workflow = readQualityGateWorkflow();
  const containerWorkflow = readContainerImagesWorkflow();
  const aiGatewayWorkflow = readAiGatewayConcurrencyWorkflow();

  assert.match(containerWorkflow, /key: rust-downloads-api-server-v3-/u);
  assert.doesNotMatch(containerWorkflow, /plugin-runner|PLUGIN_RUNNER/u);

  assert.match(workflow, /name: Restore release-seeded Cargo downloads/u);
  assert.match(workflow, /name: Import release-seeded Cargo downloads/u);
  assert.match(workflow, /name: Resolve release-seeded Rust cache architecture/u);
  assert.match(workflow, /case "\$\{RUNNER_ARCH:-X64\}" in/u);
  assert.match(workflow, /echo "cache_arch=\$cache_arch" >> "\$GITHUB_OUTPUT"/u);
  assert.match(workflow, /uses: actions\/cache\/restore@v5/u);
  const downloadKeys = [...workflow.matchAll(/^          key: (rust-downloads-api-server-v3-[^\n]+)/gmu)];
  assert.notEqual(downloadKeys.length, 0, 'quality gates retain consumers of the split download cache');
  const releaseDownloadKey = containerWorkflow.match(/^          key: (rust-downloads-api-server-v3-[^\n]+)/mu)[1];
  for (const [, key] of downloadKeys) {
    assert.equal(key.replace('steps.release_seed_arch.outputs.cache_arch', 'matrix.arch'), releaseDownloadKey);
  }
  assert.match(workflow, /rsync -a "tmp\/container-cache\/api-server\/\$RUST_RELEASE_SEEDED_CACHE_ARCH\/cargo-registry\/" "\$cargo_home\/registry\/"/u);
  assert.doesNotMatch(workflow, /rsync -a "tmp\/container-cache\/api-server\/[^\n]*\/target\//u);
  assert.doesNotMatch(workflow, /rust-release-seeded-api-server-v2/u);
  assert.doesNotMatch(workflow, /env:\n\s+RUST_RELEASE_SEEDED_CACHE_ARCH: \$\{\{ runner\.arch/u);
  assert.doesNotMatch(workflow, /actions\/cache@v5[\s\S]{0,240}rust-downloads-api-server/u);
  assert.match(
    aiGatewayWorkflow,
    /save-if: true/u,
  );

  assert.match(containerWorkflow, /cargo build --release -p api-server --bin api-server/u);
  assert.match(containerWorkflow, /--bin system_recovery/u);
  assert.match(
    containerWorkflow,
    /system_recovery --help[\s\S]*?pg_dump --version[\s\S]*?pg_restore --version/u,
  );
  const apiServerDockerfile = readApiServerDockerfile();
  assert.match(apiServerDockerfile, /postgresql-client-18/u);
  assert.match(
    apiServerDockerfile,
    /API_POSTGRES_PG_DUMP_PATH=\/usr\/lib\/postgresql\/18\/bin\/pg_dump/u,
  );
  assert.match(
    apiServerDockerfile,
    /API_POSTGRES_PG_RESTORE_PATH=\/usr\/lib\/postgresql\/18\/bin\/pg_restore/u,
  );
  assert.match(containerWorkflow, /postgres:18[.]4-alpine/u);
  assert.match(containerWorkflow, /pg_restore --list \/tmp\/fixture[.]dump/u);
  assert.match(containerWorkflow, /select count[(][*][)] from backup_fixture/u);
  assert.match(containerWorkflow, /- arch: amd64[\s\S]*?- arch: arm64/u);
  assert.match(containerWorkflow, /Enforce CRITICAL Trivy release gate/u);
});

test("release rollback gate is nightly/manual only and stays out of daily ci aggregate", () => {
  const workflow = readReleaseRollbackGateWorkflow();
  const qualityGateWorkflow = readQualityGateWorkflow();

  assert.match(workflow, /^name: release rollback gate/mu);
  assert.match(workflow, /schedule:\n\s+# Daily 03:00 Asia\/Shanghai\.\n\s+- cron: "0 19 \* \* \*"/u);
  assert.match(workflow, /workflow_dispatch:/u);
  assert.match(workflow, /previous_image_tag:/u);
  assert.match(workflow, /candidate_image_tag:/u);
  assert.match(workflow, /scope: release-rollback/u);
  assert.match(workflow, /report_type: cd/u);
  assert.match(workflow, /start_postgres: "false"/u);
  assert.match(workflow, /name: test-governance-release-rollback/u);

  assert.doesNotMatch(qualityGateWorkflow, /release-rollback-gate:/u);
  assert.doesNotMatch(qualityGateWorkflow, /release-rollback/u);
  assert.doesNotMatch(qualityGateWorkflow, /INPUT_EXPECTED_SCOPES: [^\n]*release-rollback/u);
});

test("verify workflow passes the diff baseline to the routed frontend job", () => {
  const workflow = readVerifyWorkflow();

  assert.match(workflow, /repo-frontend-gate:[\s\S]*?fetch-depth: 0[\s\S]*?REACT_DOCTOR_DIFF_BASE:/u);
  assert.doesNotMatch(workflow, /react-doctor@0\.2\.16/u);
  assert.doesNotMatch(workflow, /--fail-on warning/u);
});

test("quality gate workflow includes React Doctor in scheduled and manual ci runs", () => {
  const workflow = readQualityGateWorkflow();
  const singleScopeBlock = workflow.match(
    /single-scope-gate:[\s\S]*?\n\n  repo-tooling-gate:/u,
  )?.[0] || "";
  const jobBlock = workflow.match(
    /repo-frontend-react-doctor-gate:[\s\S]*?\n\n  repo-backend-gate:/u,
  )?.[0] || "";

  assert.match(workflow, /- repo-frontend-react-doctor/u);
  assert.match(
    jobBlock,
    /repo-frontend-react-doctor-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.match(
    jobBlock,
    /repo-frontend-react-doctor-gate:[\s\S]*?fetch-depth: 0/u,
  );
  assert.match(
    workflow,
    /react_doctor_base:\n\s+description: Protected baseline SHA for a manual React Doctor candidate run/u,
  );
  assert.match(jobBlock, /node scripts\/node\/github-quality-gate\/baseline\/cli\.js/u);
  assert.doesNotMatch(jobBlock, /\.head_sha|previous_successful_run/u);
  assert.doesNotMatch(jobBlock, /REACT_DOCTOR_DIFF_BASE:-\$\(git rev-parse/u);
  assert.match(jobBlock, /REACT_DOCTOR_MANUAL_BASE: \$\{\{ inputs\.react_doctor_base \}\}/u);
  assert.match(jobBlock, /REACT_DOCTOR_CANDIDATE_SOURCE=quality-gate-target-sha/u);
  assert.match(
    jobBlock,
    /repo-frontend-react-doctor-gate:[\s\S]*?scope: repo-frontend-react-doctor/u,
  );
  assert.match(
    jobBlock,
    /repo-frontend-react-doctor-gate:[\s\S]*?name: test-governance-repo-frontend-react-doctor/u,
  );
  assert.match(singleScopeBlock, /REACT_DOCTOR_DIFF_BASE: \$\{\{ inputs\.react_doctor_base \}\}/u);
  assert.match(singleScopeBlock, /REACT_DOCTOR_BASE_SOURCE: workflow_dispatch\.react_doctor_base/u);
  assert.match(singleScopeBlock, /REACT_DOCTOR_CANDIDATE_SOURCE: quality-gate-target-sha/u);
  assert.match(
    workflow,
    /aggregate:\n(?:.*\n)*?\s+needs:\n\s+- resolve-quality-gate-target\n\s+- repo-tooling-gate\n\s+- repo-frontend-gate\n\s+- repo-frontend-react-doctor-gate\n\s+- repo-backend-gate/u,
  );
  assert.match(
    workflow,
    /INPUT_EXPECTED_SCOPES: 'repo-tooling,repo-frontend,repo-frontend-react-doctor,[^']*container-images,ai-gateway-protocol-conformance,foundation-contracts'/u,
  );
  assert.match(
    jobBlock,
    /inputs\.scope == 'ci'/u,
  );
});

test("API coverage sharding is enforced after structural equivalence is proven", () => {
  const workflow = readQualityGateWorkflow();

  assert.doesNotMatch(workflow, /coverage-backend-api-server-sharded:\n[\s\S]*?continue-on-error: true/u);
  const producer = workflow.split('  coverage-backend-api-server-build:')[1].split('  coverage-backend-api-server-sharded:')[0];
  const shards = workflow.split('  coverage-backend-api-server-sharded:')[1].split('  coverage-backend-api-server-sharded-merge:')[0];
  const merge = workflow.split('  coverage-backend-api-server-sharded-merge:')[1].split('  container-images-gate:')[0];
  assert.match(producer, /coverage-shadow\/cli\.js build-archive api-server/u);
  assert.match(producer, /build-sdk-worker-fixtures/u);
  for (const consumer of [shards, merge]) {
    assert.match(consumer, /name: coverage-shadow-api-server-build-\$\{\{ env.QUALITY_GATE_TARGET_SHA \}\}/u);
    assert.match(consumer, /ONEFLOWBASE_COVERAGE_ARCHIVE_DIR:/u);
    assert.doesNotMatch(consumer, /build-sdk-worker-fixtures|actions\/cache|cargo (?:build|test)/u);
  }
  assert.match(workflow, /shard: \[1, 2, 3, 4\]/u);
  assert.doesNotMatch(workflow, /coverage-backend-api-server-sharded-merge:\n[\s\S]*?continue-on-error: true/u);
  const coverageMatrix = workflow.match(/coverage-backend-gate:[\s\S]*?steps:/u)?.[0] || '';
  assert.doesNotMatch(coverageMatrix, /- coverage-backend-api-server\n/u);
  assert.match(workflow, /options:[\s\S]*?- coverage-backend-api-server\n/u);
  assert.match(workflow, /timeout-minutes: 30/u);
  assert.match(workflow, /coverage-shadow-api-server-profraw-\$\{\{ matrix\.shard \}\}/u);
  assert.match(workflow, /INPUT_SCOPE: coverage-backend-api-server-merge/u);
  assert.match(workflow, /name: test-governance-coverage-backend-api-server-merge/u);
  assert.match(workflow, /resolve-quality-gate-target:\n[\s\S]*?target_sha: \$\{\{ steps\.target\.outputs\.sha \}\}/u);
  assert.match(workflow, /coverage-backend-gate:\n[\s\S]*?needs: resolve-quality-gate-target/u);
  assert.match(workflow, /ref: \$\{\{ needs\.resolve-quality-gate-target\.outputs\.target_sha \}\}/u);
  assert.doesNotMatch(workflow, /tmp\/test-governance\/monolithic/u);
  assert.match(workflow, /coverage-shadow\/api-server\/api-server-merged\.json/u);
  assert.match(workflow, /coverage-shadow\/api-server\/equivalence\.json/u);
  assert.match(workflow, /aggregate:\n[\s\S]*?- coverage-backend-api-server-sharded-merge/u);
  assert.match(workflow, /INPUT_EXPECTED_SCOPES: '[^']*coverage-backend-api-server-merge(?:,|')/u);
});

test("React Doctor config forbids rule, file, and override suppressions", () => {
  const config = readReactDoctorConfig();

  assert.deepEqual(config, { ignore: { overrides: [] } });
});

test("GitHub automation docs describe latest-only issue publishing", () => {
  const readme = readGitHubAutomationDocs();

  assert.match(readme, /push` to `latest`/u);
  assert.match(
    readme,
    /INPUT_PUBLISH_ISSUE: \$\{\{ github\.event_name == 'push' && github\.ref == 'refs\/heads\/latest' \}\}/u,
  );
  assert.match(
    readme,
    /creates a GitHub Issue only for `latest` branch pushes/u,
  );
  assert.doesNotMatch(readme, /main branch push failures/u);
  assert.doesNotMatch(readme, /refs\/heads\/main/u);
});

test("GitHub automation docs distinguish diff and full Doctor scopes", () => {
  const readme = readGitHubAutomationDocs();

  assert.match(readme, /manual `scope: ci`/u);
  assert.match(readme, /parallel component/u);
  assert.match(readme, /only changed diagnostic targets/u);
  assert.match(
    readme,
    /REACT_DOCTOR_DIFF_BASE=<protected-baseline-sha> REACT_DOCTOR_CANDIDATE_SHA=<candidate-sha> node scripts\/node\/react-doctor-gate\.js/u,
  );
  assert.match(readme, /REACT_DOCTOR_DIFF_BASE/u);
  assert.match(readme, /scope: repo-frontend-react-doctor/u);
  assert.match(readme, /tmp\/test-governance\/react-doctor\.\*/u);
  assert.match(readme, /web\/app\/doctor\.config\.json/u);
  assert.match(readme, /react_doctor_base/u);
  assert.match(readme, /most recent successful `quality-gate\.yml` run/u);
  assert.match(readme, /measured suppressed diagnostics/u);
  assert.doesNotMatch(readme, /nightly-only/u);
});

test("GitHub automation docs split AI Gateway PR fast evidence from full ci conformance", () => {
  const docs = readGitHubAutomationDocs();
  assert.match(docs, /ai-gateway-concurrency\.yml/u);
  assert.match(docs, /ai-gateway-protocol-conformance/u);
  assert.match(docs, /Pull requests use the affected fast pack/u);
  assert.match(docs, /does not run for every\s+pull request/u);
  assert.doesNotMatch(docs, /conformance remains independently dispatchable and runs for pull requests/u);
  assert.match(docs, /never\nuses real Provider credentials or local client binaries/u);
});

test("GitHub automation docs describe container image CD as artifact-only reporting", () => {
  const readme = readGitHubAutomationDocs();

  assert.match(readme, /Container Image CD/u);
  assert.match(readme, /publish_issue: "false"/u);
  assert.match(readme, /artifact-only/u);
  assert.doesNotMatch(readme, /publishes one\s+`\[Quality Gate\]\[CD\]` Issue/u);
});

test("quality gate workflow supports dispatch targets and nightly latest CI defaults", () => {
  const workflow = readQualityGateWorkflow();

  assert.match(workflow, /name: quality gate/u);
  assert.match(
    workflow,
    /target_branch:\n\s+description: Target branch\n\s+type: string\n\s+default: latest/u,
  );
  assert.match(
    workflow,
    /react_doctor_base:\n\s+description: Protected baseline SHA for a manual React Doctor candidate run\n\s+type: string\n\s+required: false/u,
  );
  assert.match(
    workflow,
    /concurrency:\n\s+group: quality-gate-\$\{\{ github\.event_name \}\}-\$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.target_branch \|\| 'latest' \}\}-\$\{\{ inputs\.scope \|\| 'ci' \}\}-\$\{\{ inputs\.batch_mode \|\| 'full' \}\}\n\s+cancel-in-progress: true/u,
  );
  assert.match(
    workflow,
    /schedule:\n(?:\s+# .+\n)?\s+- cron: ["']0 18 \* \* \*["']/u,
  );
  assert.match(
    workflow,
    /QUALITY_GATE_TARGET_BRANCH: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.target_branch \|\| 'latest' \}\}/u,
  );
  assert.match(workflow, /FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true/u);
  assert.match(
    workflow,
    /QUALITY_GATE_SCOPE: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.scope \|\| 'ci' \}\}/u,
  );
  assert.match(
    workflow,
    /QUALITY_GATE_REPORT_TYPE: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.report_type \|\| 'ci' \}\}/u,
  );
  assert.match(workflow, /QUALITY_GATE_SCHEDULED_ENVIRONMENT: nightly-latest/u);
  assert.match(workflow, /- container-images/u);
  assert.match(workflow, /- repo-frontend-react-doctor/u);
  assert.match(
    workflow,
    /GITHUB_REF_NAME: \$\{\{ env\.QUALITY_GATE_TARGET_BRANCH \}\}/u,
  );
  assert.match(
    workflow,
    /GITHUB_SHA: \$\{\{ env\.QUALITY_GATE_TARGET_SHA \}\}/u,
  );
  assert.match(
    workflow,
    /environment: \$\{\{ github\.event_name == 'schedule' && env\.QUALITY_GATE_SCHEDULED_ENVIRONMENT \|\| inputs\.environment \}\}/u,
  );
  assert.match(workflow, /- repo-backend-image-llm-vision/u);
  assert.match(workflow, /- repo-backend-official-i18n-seed/u);
});

test("quality gate workflow runs ci scope as parallel component gates before one published aggregate report", () => {
  const workflow = readQualityGateWorkflow();

  assert.match(
    workflow,
    /repo-tooling-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.match(
    workflow,
    /repo-frontend-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.match(workflow, /repo-frontend-gate:[\s\S]*?timeout-minutes: 70/u);
  assert.match(
    workflow,
    /repo-frontend-react-doctor-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.match(
    workflow,
    /repo-backend-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.match(workflow, /- repo-backend-static/u);
  assert.match(workflow, /- repo-backend-image-llm-vision/u);
  assert.match(workflow, /- repo-backend-clippy-runtime-storage/u);
  assert.match(workflow, /- repo-backend-test-runtime-storage-fast/u);
  assert.match(workflow, /- repo-backend-test-storage-postgres-1-of-4/u);
  assert.match(workflow, /- repo-backend-test-storage-postgres-4-of-4/u);
  assert.doesNotMatch(workflow, /- repo-backend-test-runtime-storage$/mu);
  assert.match(workflow, /- repo-backend-test-control-plane/u);
  assert.match(workflow, /- repo-backend-test-api-server-1-of-4/u);
  assert.match(workflow, /- repo-backend-test-api-server-4-of-4/u);
  assert.doesNotMatch(workflow, /- repo-backend-test-plugin-runner/u);
  assert.doesNotMatch(workflow, /- repo-backend-test-apps/u);
  assert.match(workflow, /- repo-backend-check-apps/u);
  assert.match(
    workflow,
    /coverage-frontend-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.match(workflow, /coverage-frontend-gate:[\s\S]*?timeout-minutes: 70/u);
  assert.match(
    workflow,
    /coverage-backend-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}/u,
  );
  assert.doesNotMatch(
    workflow,
    /state-protocols-gate:/u,
  );
  assert.match(
    workflow,
    /container-images-gate:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && \(inputs\.scope == 'ci' \|\| inputs\.scope == 'container-images'\)\) \}\}/u,
  );
  const imageJob = workflow.slice(workflow.indexOf('  container-images-gate:'), workflow.indexOf('  ai-gateway-protocol-conformance:'));
  assert.doesNotMatch(imageJob, /image-ref: .*:latest/u, 'published images do not establish candidate evidence');
  for (const component of ['web', 'api-server']) {
    const build = `docker build --pull --target runtime -f docker/${component}.Dockerfile`;
    assert.ok(imageJob.includes(build), `${component}: build current checkout before scanning`);
    const imageRef = `image-ref: 1flowbase-${component}:\${{ env.QUALITY_GATE_TARGET_SHA }}`;
    assert.equal(imageJob.split(imageRef).length - 1, 2, `${component}: both severities scan this candidate`);
    assert.ok(imageJob.indexOf(build) < imageJob.indexOf(imageRef));
  }
  assert.match(imageJob, /org\.opencontainers\.image\.revision=\$QUALITY_GATE_TARGET_SHA/u);
  assert.doesNotMatch(imageJob, /docker (?:push|buildx imagetools create)/u);
  assert.match(
    workflow,
    /ai-gateway-protocol-conformance:\n\s+if: \$\{\{ github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\) \}\}[\s\S]*?uses: \.\/\.github\/workflows\/ai-gateway-concurrency\.yml[\s\S]*?target_ref:/u,
  );
  assert.match(workflow, /- coverage-backend-control-plane/u);
  assert.match(workflow, /- coverage-backend-orchestration-runtime/u);
  assert.doesNotMatch(workflow, /- coverage-backend-plugin-runner/u);
  assert.match(workflow, /- coverage-backend-storage-postgres/u);
  assert.match(workflow, /- coverage-backend-api-server/u);
  assert.match(
    workflow,
    /aggregate:\n\s+if: \$\{\{ always\(\) && \(github\.event_name == 'schedule' \|\| \(github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci'\)\) \}\}/u,
  );
  assert.match(
    workflow,
    /aggregate:\n(?:.*\n)*?\s+needs:\n\s+- resolve-quality-gate-target\n\s+- repo-tooling-gate\n\s+- repo-frontend-gate\n\s+- repo-frontend-react-doctor-gate\n\s+- repo-backend-gate\n\s+- coverage-frontend-gate\n\s+- coverage-backend-gate/u,
  );
  assert.doesNotMatch(workflow, /- state-protocols-gate/u);
  assert.match(workflow, /- container-images-gate/u);
  assert.match(workflow, /- ai-gateway-protocol-conformance/u);
  assert.match(workflow, /scope: repo-tooling/u);
  assert.match(workflow, /scope: repo-frontend/u);
  assert.match(workflow, /scope: \$\{\{ matrix\.scope \}\}/u);
  assert.match(
    workflow,
    /start_postgres: \$\{\{ startsWith\(matrix\.scope, 'repo-backend-test-'\) \|\| matrix\.scope == 'repo-backend-history-maintenance' \}\}/u,
  );
  assert.match(workflow, /scope: coverage-frontend/u);
  assert.match(workflow, /scope: container-images/u);
  assert.match(workflow, /publish_issue: "false"/u);
  assert.match(workflow, /INPUT_PUBLISH_ISSUE: "true"/u);
  assert.doesNotMatch(workflow, /INPUT_EXPECTED_SCOPES: .*repo-backend-image-llm-vision/u);
  assert.doesNotMatch(workflow, /INPUT_EXPECTED_SCOPES: .*repo-backend-official-i18n-seed/u);
  assert.match(workflow, /INPUT_EXPECTED_SCOPES: .*repo-frontend-react-doctor/u);
  assert.doesNotMatch(workflow, /INPUT_EXPECTED_SCOPES: .*state-protocols/u);
  assert.match(workflow, /INPUT_EXPECTED_SCOPES: .*container-images/u);
  assert.match(workflow, /INPUT_EXPECTED_SCOPES: .*ai-gateway-protocol-conformance/u);
  assert.match(
    workflow,
    /node scripts\/node\/cli\/quality\/github-quality-gate-aggregate\.js/u,
  );
  assert.match(workflow, /name: test-governance-repo-tooling/u);
  assert.match(workflow, /name: test-governance-repo-frontend/u);
  assert.match(workflow, /name: test-governance-repo-frontend-react-doctor/u);
  assert.match(workflow, /name: test-governance-\$\{\{ matrix\.scope \}\}/u);
  assert.match(workflow, /name: test-governance-coverage-frontend/u);
  assert.doesNotMatch(workflow, /name: test-governance-state-protocols/u);
  assert.match(workflow, /name: test-governance-container-images/u);
  assert.match(workflow, /name: test-governance-artifacts/u);
  assert.match(workflow, /name: test-governance-summary/u);
  assert.match(workflow, /tmp\/test-governance\/quality-gate-report\.json/u);
  assert.match(workflow, /tmp\/test-governance\/quality-gate-report\.md/u);
  assert.match(workflow, /tmp\/test-governance\/quality-gate\.latest\.log/u);
});

test("quality gate workflow caches Rust profiles without adding warm build jobs", () => {
  const workflow = readQualityGateWorkflow();

  assert.match(
    workflow,
    /single-scope-gate:[\s\S]*?timeout-minutes: 60/u,
  );
  assert.match(
    workflow,
    /repo-backend-gate:[\s\S]*?timeout-minutes: 45[\s\S]*?matrix:/u,
  );
  assert.match(
    workflow,
    /coverage-backend-gate:[\s\S]*?timeout-minutes: 55[\s\S]*?matrix:/u,
  );
  assert.match(
    workflow,
    /repo-backend-gate:[\s\S]*?name: Restore Rust backend quality gate cache[\s\S]*?uses: actions\/cache@v5[\s\S]*?tmp\/quality-gate-cache\/rust-backend\/\$\{\{ matrix\.scope \}\}\/target[\s\S]*?key: rust-quality-gate-backend-v2-\$\{\{ runner\.os \}\}-\$\{\{ matrix\.scope \}\}-\$\{\{ hashFiles\('api\/Cargo\.lock', 'api\/\*\*\/Cargo\.toml'\) \}\}/u,
  );
  assert.match(
    workflow,
    /repo-backend-gate:[\s\S]*?CARGO_TARGET_DIR: \.\.\/tmp\/quality-gate-cache\/rust-backend\/\$\{\{ matrix\.scope \}\}\/target[\s\S]*?scope: \$\{\{ matrix\.scope \}\}/u,
  );
  assert.match(
    workflow,
    /coverage-backend-gate:[\s\S]*?name: Restore Rust coverage quality gate cache[\s\S]*?uses: actions\/cache@v5[\s\S]*?tmp\/quality-gate-cache\/rust-coverage\/\$\{\{ matrix\.scope \}\}\/target[\s\S]*?key: rust-quality-gate-coverage-v2-\$\{\{ runner\.os \}\}-\$\{\{ matrix\.scope \}\}-\$\{\{ hashFiles\('api\/Cargo\.lock', 'api\/\*\*\/Cargo\.toml'\) \}\}/u,
  );
  assert.match(
    workflow,
    /coverage-backend-gate:[\s\S]*?CARGO_TARGET_DIR: \$\{\{ github\.workspace \}\}\/tmp\/quality-gate-cache\/rust-coverage\/\$\{\{ matrix\.scope \}\}\/target[\s\S]*?scope: \$\{\{ matrix\.scope \}\}/u,
  );
  assert.match(
    workflow,
    /single-scope-gate:[\s\S]*?name: Restore Rust single-scope quality gate cache[\s\S]*?if: \$\{\{ inputs\.scope == 'repo' \|\| inputs\.scope == 'backend' \|\| startsWith\(inputs\.scope, 'backend-consistency'\) \|\| inputs\.scope == 'state-protocols' \|\| inputs\.scope == 'repo-backend' \|\| startsWith\(inputs\.scope, 'repo-backend-'\) \|\| inputs\.scope == 'coverage' \|\| inputs\.scope == 'coverage-backend' \|\| startsWith\(inputs\.scope, 'coverage-backend-'\) \}\}[\s\S]*?key: rust-quality-gate-v2-\$\{\{ \(inputs\.scope == 'coverage' \|\| inputs\.scope == 'coverage-backend' \|\| startsWith\(inputs\.scope, 'coverage-backend-'\)\) && 'coverage' \|\| 'backend' \}\}-\$\{\{ runner\.os \}\}-\$\{\{ inputs\.scope \}\}-\$\{\{ hashFiles\('api\/Cargo\.lock', 'api\/\*\*\/Cargo\.toml'\) \}\}/u,
  );
  assert.doesNotMatch(workflow, /cargo test --no-run/u);
  assert.doesNotMatch(workflow, /test-binar(?:y|ies)/u);
});

test("backend fixture callers keep their scope and target while sharing one SDK build", () => {
  const workflow = readQualityGateWorkflow();
  const matches = [...workflow.matchAll(/^      - name: Build [^\n]*worker fixtures\n(?:(?!^      - ).*\n)*/gmu)];
  const callers = matches.map((match) => match[0]);
  assert.equal(callers.length, 5);
  for (const [index, scope, target, condition] of [
    [0, "inputs.scope", "rust-single-backend/${{ inputs.scope }}/target", "startsWith(inputs.scope, 'repo-backend-test-api-server-') || inputs.scope == 'repo-backend-test-runtime-storage-fast'"],
    [1, "inputs.scope", "rust-coverage/${{ inputs.scope }}/target", "inputs.scope == 'coverage' || inputs.scope == 'coverage-backend' || inputs.scope == 'coverage-backend-api-server' || inputs.scope == 'coverage-backend-runtime-extension-host'"],
    [2, "matrix.scope", "rust-backend/${{ matrix.scope }}/target", "matrix.scope == 'repo-backend-test-runtime-storage-fast'"],
    [3, "matrix.scope", "rust-coverage/${{ matrix.scope }}/target", "matrix.scope == 'coverage-backend-runtime-extension-host'"],
    [4, null, "rust-coverage/api-server-shadow/target", null],
  ]) {
    const step = callers[index];
    const jobTail = workflow.slice(matches[index].index).split(/\n  [\w-]+:\n/u)[0];
    assert.ok(jobTail.includes(index === 4 ? "coverage-shadow/cli.js build-archive api-server" : "      - uses: ./.github/actions/quality-gate\n"), "fixture action precedes its archive or job gate");
    assert.match(step, /uses: \.\/\.github\/actions\/build-sdk-worker-fixtures/u);
    assert.ok(step.includes("CARGO_TARGET_DIR: ${{ github.workspace }}/tmp/quality-gate-cache/" + target));
    if (scope) assert.ok(step.includes("if: ${{ " + condition + " }}"));
    else assert.doesNotMatch(step, /if:/u);
    assert.doesNotMatch(step, /run:|shell:|cargo build/u);
  }
});

test("shared SDK fixture action builds every worker once and exports only after all strips succeed", () => {
  const { spawnSync } = require("node:child_process");
  const os = require("node:os");
  const action = fs.readFileSync(path.join(repoRoot, ".github/actions/build-sdk-worker-fixtures/action.yml"), "utf8");
  assert.match(action, /using: composite/u);
  assert.match(action, /shell: bash/u);
  const script = action.split("      run: |\n")[1];
  assert.ok(script);
  const examples = ["managed_hook_worker", "managed_event_worker", "notification_worker", "notification_authorization_worker"];
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "sdk-worker-fixtures-"));
  try {
    for (const [cargoStatus, stripStatus] of [[0, 0], [9, 0], [0, 7]]) {
      const envFile = path.join(dir, "env");
      const logFile = path.join(dir, "commands");
      fs.writeFileSync(envFile, "");
      fs.writeFileSync(logFile, "");
      const result = spawnSync("bash", ["-c", `
        cargo() { printf 'cargo %s\\n' "$*" >> "$COMMAND_LOG"; return "$CARGO_STATUS"; }
        strip() { printf 'strip %s\\n' "$*" >> "$COMMAND_LOG"; return "$STRIP_STATUS"; }
        ${script}
      `], { encoding: "utf8", env: { ...process.env, CARGO_TARGET_DIR: dir, GITHUB_ENV: envFile, COMMAND_LOG: logFile, CARGO_STATUS: String(cargoStatus), STRIP_STATUS: String(stripStatus) } });
      assert.equal(result.status, cargoStatus || stripStatus, result.stderr);
      const commands = fs.readFileSync(logFile, "utf8").trim().split("\n");
      assert.equal(commands[0], "cargo build --locked --manifest-path api/Cargo.toml -p runtime-extension-sdk " + examples.map((name) => "--example=" + name).join(" "));
      assert.equal(commands.filter((line) => line.startsWith("cargo ")).length, 1);
      assert.equal(commands.length, cargoStatus ? 1 : stripStatus ? 2 : 5);
      assert.equal(fs.readFileSync(envFile, "utf8"), cargoStatus || stripStatus ? "" : examples.map((name) => `${name.toUpperCase()}_FIXTURE=${dir}/debug/examples/${name}\n`).join(""));
      if (!cargoStatus && !stripStatus) assert.deepEqual(commands.slice(1), examples.map((name) => `strip --strip-debug ${dir}/debug/examples/${name}`));
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("container image workflows keep vulnerability findings as warnings", () => {
  const publishWorkflow = readContainerImagesWorkflow();
  const qualityGateWorkflow = readQualityGateWorkflow();

  for (const component of ["web", "api-server"]) {
    assert.match(
      publishWorkflow,
      new RegExp(
        `Enforce CRITICAL Trivy release gate[\\s\\S]*?output: tmp/test-governance/trivy-${component}-critical\\.json\\n\\s+exit-code: "0"`,
        "u",
      ),
    );
  }
  assert.match(
    publishWorkflow,
    /scope: container-images\n\s+report_type: cd\n\s+environment: container-images\n\s+publish_issue: "false"/u,
  );
  assert.match(
    qualityGateWorkflow,
    /scope: container-images\n\s+report_type: \$\{\{ env\.QUALITY_GATE_REPORT_TYPE \}\}\n\s+environment: \$\{\{ github\.event_name == 'schedule' && env\.QUALITY_GATE_SCHEDULED_ENVIRONMENT \|\| inputs\.environment \|\| 'container-images' \}\}\n\s+publish_issue: "false"/u,
  );
});

test("container image publishing avoids deprecated artifact runtime and qemu cache races", () => {
  const workflow = readContainerImagesWorkflow();
  const apiServerDockerfile = readApiServerDockerfile();

  assert.doesNotMatch(workflow, /actions\/upload-artifact@v4/u);
  assert.match(workflow, /actions\/upload-artifact@v7/u);
  assert.match(
    workflow,
    /docker\/setup-qemu-action@v4[\s\S]*?with:\n\s+cache-image: false/u,
  );
  assert.match(workflow, /promote_official_tags:/u);
  assert.match(
    workflow,
    /if: github\.event_name != 'workflow_dispatch' \|\| inputs\.promote_official_tags/u,
  );
  assert.match(
    workflow,
    /build-api-server-binary:[\s\S]*?runner: ubuntu-24\.04-arm/u,
  );
  assert.match(
    workflow,
    /docker run --rm[\s\S]*?--platform "linux\/\$\{\{ matrix\.arch \}\}"[\s\S]*?"\$API_RUST_BUILD_IMAGE"/u,
  );
  assert.match(
    workflow,
    /publish-api-server:[\s\S]*?target: runtime-prebuilt[\s\S]*?api_server_binaries=\.\/tmp\/api-server-binaries/u,
  );
  assert.match(apiServerDockerfile, /FROM runtime-base AS runtime-prebuilt/u);
  assert.match(
    apiServerDockerfile,
    /COPY --from=api_server_binaries \/\$\{TARGETARCH\}\/api-server \/usr\/local\/bin\/api-server/u,
  );
  assert.match(
    apiServerDockerfile,
    /COPY --from=api_server_binaries \/\$\{TARGETARCH\}\/system_recovery \/usr\/local\/bin\/system_recovery/u,
  );
});

test("quality gate workflow keeps regular dispatch scopes on a single targeted job", () => {
  const workflow = readQualityGateWorkflow();
  assert.match(workflow, /inputs\.batch_mode == 'legacy-crypto-fixtures'/u);
  assert.match(workflow, /uses: \.\/\.github\/workflows\/legacy-crypto-fixtures\.yml/u);

  assert.match(
    workflow,
    /single-scope-gate:\n\s+if: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.scope != 'ci' && inputs\.scope != 'container-images' && inputs\.scope != 'plugin-composition-2007' && inputs\.scope != 'plugin-composition-2014' && inputs\.batch_mode != 'legacy-crypto-fixtures' \}\}/u,
  );
  assert.match(
    workflow,
    /single-scope-gate:[\s\S]*?fetch-depth: 0/u,
  );
  assert.match(workflow, /scope: \$\{\{ env\.QUALITY_GATE_SCOPE \}\}/u);
  assert.match(
    workflow,
    /start_postgres: \$\{\{ inputs\.scope == 'repo' \|\| inputs\.scope == 'backend' \|\| startsWith\(inputs\.scope, 'backend-consistency'\) \|\| inputs\.scope == 'state-protocols' \|\| inputs\.scope == 'repo-backend' \|\| startsWith\(inputs\.scope, 'repo-backend-test-'\) \|\| inputs\.scope == 'repo-backend-history-maintenance' \|\| inputs\.scope == 'coverage' \|\| inputs\.scope == 'coverage-backend' \|\| startsWith\(inputs\.scope, 'coverage-backend-'\) \}\}/u,
  );
  assert.match(workflow, /publish_issue: "true"/u);
  assert.doesNotMatch(
    workflow,
    /Install Claude Code\n\s+if: \$\{\{ inputs\.scope == 'state-protocols' \}\}\n\s+shell: bash\n\s+run: \|\n\s+curl -fsSL https:\/\/claude\.ai\/install\.sh \| bash -s stable[\s\S]*?claude --version/u,
  );
  assert.doesNotMatch(
    workflow,
    /CLAUDE_CODE_OAUTH_TOKEN: \$\{\{ inputs\.scope == 'state-protocols' && secrets\.CLAUDE_CODE_OAUTH_TOKEN \|\| '' \}\}[\s\S]*?ANTHROPIC_AUTH_TOKEN: \$\{\{ inputs\.scope == 'state-protocols' && secrets\.ANTHROPIC_AUTH_TOKEN \|\| '' \}\}[\s\S]*?ANTHROPIC_API_KEY: \$\{\{ inputs\.scope == 'state-protocols' && secrets\.ANTHROPIC_API_KEY \|\| '' \}\}[\s\S]*?ANTHROPIC_CUSTOM_MODEL_OPTION: \$\{\{ inputs\.scope == 'state-protocols' && '1flowbase' \|\| '' \}\}/u,
  );
});

test("quality gate action isolates middleware postgres per gate scope", () => {
  const action = readQualityGateAction();
  const middlewareCompose = readMiddlewareCompose();

  assert.match(
    action,
    /cp docker\/middleware\.env\.example docker\/middleware\.env/u,
  );
  assert.match(
    action,
    /scope_hash="\$\(printf '%s' "\$scope_slug" \| cksum \| awk '\{ print \$1 \}'\)"/u,
  );
  assert.match(
    action,
    /postgres_port_start="\$\(\(20000 \+ \(scope_hash % 8000\)\)\)"/u,
  );
  assert.match(
    action,
    /if \[ -n "\$\{QUALITY_GATE_POSTGRES_PORT:-\}" \]; then/u,
  );
  assert.match(
    action,
    /POSTGRES_PORT_START="\$postgres_port_start" python3 - <<'PY'/u,
  );
  assert.match(
    action,
    /list\(range\(start, 28000\)\) \+ list\(range\(20000, start\)\)/u,
  );
  assert.match(
    action,
    /sock\.bind\(\("127\.0\.0\.1", port\)\)/u,
  );
  assert.match(
    action,
    /compose_project_name="\$\{QUALITY_GATE_COMPOSE_PROJECT_NAME:-qg-\$\{scope_slug\}-\$\{GITHUB_RUN_ID:-local\}-\$\{GITHUB_RUN_ATTEMPT:-0\}\}"/u,
  );
  assert.match(
    action,
    /POSTGRES_DATA_DIR="\$postgres_data_dir"/u,
  );
  assert.match(
    action,
    /docker compose -p "\$compose_project_name" -f docker\/docker-compose\.middleware\.yaml down --remove-orphans/u,
  );
  assert.match(
    action,
    /docker-compose -p "\$compose_project_name" -f docker\/docker-compose\.middleware\.yaml down --remove-orphans/u,
  );
  assert.match(
    action,
    /API_DATABASE_URL:-postgres:\/\/postgres:1flowbase@127\.0\.0\.1:\$\{QUALITY_GATE_POSTGRES_PORT:-35432\}\/1flowbase/u,
  );
  assert.match(
    action,
    /DATABASE_URL="\$\{DATABASE_URL:-\$API_DATABASE_URL\}"/u,
  );
  assert.match(
    action,
    /quality-gate-postgres-cleanup/u,
  );
  assert.match(
    action,
    /sudo rm -rf "\$POSTGRES_DATA_DIR"/u,
  );
  assert.match(
    middlewareCompose,
    /\$\{POSTGRES_DATA_DIR:-\.\/volumes\/postgres\}:\/var\/lib\/postgresql/u,
  );
});


test('release target keys reuse compatible commits without crossing build environments', () => {
  const workflow = readContainerImagesWorkflow();
  const block = workflow.split('      - name: Restore api-server release target\n')[1]
    .split('      - name: Build api-server binary')[0];
  const primary = block.match(/^          key: (.+)$/mu)[1];
  const prefixes = block.split('          restore-keys: |\n')[1].trim().split('\n').map(line => line.trim());
  const render = (template, overrides = {}) => {
    const values = {
      'runner.os': 'Linux', 'matrix.arch': 'amd64', 'env.RUSTUP_TOOLCHAIN': '1.99.0',
      'github.sha': 'commit-a',
      "hashFiles('.github/workflows/container-images.yml', 'scripts/node/container-image-security/restore-cargo-inputs.js', 'api/rust-toolchain.toml', 'api/.cargo/config*')": 'recipe-a',
      "hashFiles('api/Cargo.lock', 'api/**/Cargo.toml')": 'deps-a',
      ...overrides,
    };
    return template.replace(/\$\{\{ (.*?) \}\}/gu, (_, expression) => {
      assert.ok(Object.hasOwn(values, expression), `unknown key input: ${expression}`);
      return values[expression];
    });
  };
  const oldKey = render(primary);
  const newCommit = { 'github.sha': 'commit-b' };
  assert.notEqual(render(primary, newCommit), oldKey, 'source-only changes save fresh targets');
  assert.ok(oldKey.startsWith(render(prefixes[0], newCommit)), 'previous commit is reusable');
  const newDependencies = { "hashFiles('api/Cargo.lock', 'api/**/Cargo.toml')": 'deps-b' };
  assert.ok(!oldKey.startsWith(render(prefixes[0], newDependencies)));
  assert.ok(oldKey.startsWith(render(prefixes[1], newDependencies)), 'Cargo can reuse unchanged crates after dependency changes');
  for (const change of [
    { 'matrix.arch': 'arm64' }, { 'runner.os': 'Windows' },
    { 'env.RUSTUP_TOOLCHAIN': '1.100.0' },
    { "hashFiles('.github/workflows/container-images.yml', 'scripts/node/container-image-security/restore-cargo-inputs.js', 'api/rust-toolchain.toml', 'api/.cargo/config*')": 'recipe-b' },
  ]) {
    assert.ok(prefixes.every(prefix => !oldKey.startsWith(render(prefix, change))), 'incompatible targets must miss');
  }
});

test('release builds always validate source and save successful results with timing evidence', () => {
  const workflow = readContainerImagesWorkflow();
  const job = workflow.split('  build-api-server-binary:\n')[1].split('\n  publish-api-server:')[0];
  const build = job.split('      - name: Build api-server binary')[1].split('      - name: Save api-server Cargo downloads')[0];
  assert.doesNotMatch(build, /^        if:/mu, 'a cache hit must never skip Cargo');
  assert.match(build, /cargo build --release -p api-server --bin api-server --bin system_recovery --locked --timings/u);
  assert.match(job, /RUSTUP_TOOLCHAIN: 1\.99\.0/u);
  assert.match(job, /API_RUST_BUILD_IMAGE: rust:1\.99\.0-slim-bookworm@sha256:[a-f0-9]{64}/u);
  assert.match(build, /-e RUSTUP_TOOLCHAIN/u);
  assert.match(build, /"\$API_RUST_BUILD_IMAGE"/u);
  assert.match(job, /name: Save api-server release target\n        if: steps\.release_target\.outputs\.cache-hit != 'true'\n        uses: actions\/cache\/save@v5/u);
  assert.match(job, /key: \$\{\{ steps\.release_target\.outputs\.cache-primary-key \}\}/u);
  assert.match(build, /cargo_build_seconds=/u);
  assert.match(build, /cp -a \/workspace\/target-cache\/cargo-timings \/workspace\/reports\//u);
  assert.match(job, /name: Upload api-server build timings\n        if: always\(\)/u);
  assert.match(job, /name: rust-release-timings-\$\{\{ matrix\.arch \}\}/u);
});

test('manual provider conformance shares one source candidate and participates in final evidence', () => {
  const workflow = readVerifyWorkflow();
  const candidate = "${{ github.event_name == 'workflow_dispatch' && inputs.main_source_sha || github.sha }}";
  const provider = workflow.slice(workflow.indexOf('  provider-conformance:'), workflow.indexOf('  repo-tooling-gate:'));
  assert.match(provider, /if: github.event_name == 'workflow_dispatch'/u);
  assert.match(provider, /scope: provider-conformance/u);
  assert.match(provider, /name: test-governance-provider-conformance/u);
  const aggregate = workflow.slice(workflow.indexOf('  verify:'));
  assert.match(aggregate, /needs:[\s\S]*?- provider-conformance/u);
  assert.ok(aggregate.includes("needs.plan-verify-scopes.outputs.expected_scopes }}${{ github.event_name == 'workflow_dispatch' && ',provider-conformance' || '' }}"));
  for (const job of ['repo-tooling-gate', 'repo-frontend-gate', 'repo-backend-gate', 'verify']) {
    const block = workflow.slice(workflow.indexOf(`  ${job}:`)).split(/\n  [a-z][a-z-]+:/u)[0];
    assert.ok(block.includes(`ref: ${candidate}`), job);
    assert.ok(block.includes('GITHUB_SHA: ${{ env.QUALITY_GATE_TARGET_SHA }}'), job);
  }
});

test('foundation concurrency separates caller workflows, candidates and lanes', () => {
  const workflow = readFoundationContractsWorkflow();
  const group = workflow.match(/group: (foundation-contract-evidence-[^\n]+)/u)?.[1];
  assert.ok(group.includes('${{ github.workflow }}'));
  assert.ok(group.includes('${{ inputs.target_ref || github.sha }}'));
  assert.ok(group.includes("${{ inputs.lane || 'pr-evidence' }}"));
});

test('manual quality scopes and plugin batches retain independent concurrency identities', () => {
  const group = readQualityGateWorkflow().match(/group: (quality-gate-[^\n]+)/u)?.[1];
  assert.ok(group);
  // Render the small declared identity vocabulary to exercise real YAML grouping.
  const render = (scope, batch = 'full', target = 'candidate') => group
    .replace('${{ github.event_name }}', 'workflow_dispatch')
    .replace("${{ github.event_name == 'workflow_dispatch' && inputs.target_branch || 'latest' }}", target)
    .replace("${{ inputs.scope || 'ci' }}", scope)
    .replace("${{ inputs.batch_mode || 'full' }}", batch);
  assert.notEqual(render('repo-tooling'), render('repo-frontend'));
  assert.notEqual(render('ci'), render('repo-tooling'));
  assert.notEqual(render('plugin-composition-2014', 'r3-probe'), render('plugin-composition-2014', 'browser-candidate'));
  assert.notEqual(render('repo-tooling'), render('repo-tooling', 'full', 'other-candidate'));
  assert.equal(render('repo-tooling'), 'quality-gate-workflow_dispatch-candidate-repo-tooling-full');
  assert.doesNotMatch(render('ci'), /\$\{\{/u);
});

test('AI protocol concurrency separates caller workflows and candidate sources', () => {
  const group = readAiGatewayConcurrencyWorkflow().match(/group: (ai-gateway-protocol-conformance-[^\n]+)/u)?.[1];
  assert.ok(group);
  const render = (candidate, caller = 'quality gate', event = 'workflow_dispatch', resource = false, sourceOnly = false) => group
    .replace('${{ github.workflow }}', caller)
    .replace('${{ github.event_name }}', event)
    .replace('${{ github.ref }}', 'refs/heads/candidate')
    .replace('${{ inputs.target_ref || github.sha }}', candidate)
    .replace('${{ inputs.resource_comparison }}', String(resource))
    .replace('${{ inputs.source_only }}', String(sourceOnly));
  assert.equal(render('source-a'), 'ai-gateway-protocol-conformance-quality gate-workflow_dispatch-refs/heads/candidate-source-a-false-false');
  assert.notEqual(render('source-a'), render('source-b'));
  assert.notEqual(render('source-a'), render('source-a', 'standalone protocol'));
  assert.notEqual(render('source-a'), render('source-a', 'quality gate', 'schedule'));
  assert.notEqual(render('source-a'), render('source-a', 'quality gate', 'workflow_dispatch', true));
  assert.notEqual(render('source-a', 'quality gate', 'workflow_dispatch', true), render('source-a', 'quality gate', 'workflow_dispatch', true, true));
  assert.doesNotMatch(render('source-a'), /\$\{\{/u);
  const comparison = fs.readFileSync(path.join(repoRoot, '.github/workflows/gateway-resource-evidence.yml'), 'utf8');
  assert.match(comparison, /group: gateway-resource-evidence-\$\{\{ github\.ref \}\}-\$\{\{ inputs\.source_only \}\}/u);
});


test('ordered tree cache invalidation tests stay mounted by the HTTP consumer', () => {
  const cacheConsumer = fs.readFileSync(path.join(repoRoot, 'api/apps/api-server/tests/frontstage_data_capability_routes.rs'), 'utf8');
  assert.match(cacheConsumer, /mod runtime_ordered_tree_cache;/u);
  const cacheTests = fs.readFileSync(path.join(repoRoot, 'api/apps/api-server/tests/_tests/runtime_ordered_tree_cache.rs'), 'utf8');
  assert.match(cacheTests, /async fn runtime_ordered_tree_writes_invalidate_warmed_record_and_list_caches\(/u);
});

test('aggregate downloads current component artifacts without its own archived reports', () => {
  const { DEFAULT_AGGREGATE_SCOPES } = require('../core.js');
  const componentNames = [
    ...DEFAULT_AGGREGATE_SCOPES.map((scope) => `test-governance-${scope}`),
    `test-governance-foundation-contracts-${'a'.repeat(40)}`,
    `test-governance-ai-gateway-protocol-conformance-${'a'.repeat(40)}`,
    'test-governance-provider-conformance',
    'test-governance-collector-runtime-main-official',
  ];
  for (const workflow of [readQualityGateWorkflow(), readVerifyWorkflow()]) {
    const pattern = workflow.match(/pattern: ["']?(test-governance-[^\s"']+)["']?/u)?.[1];
    assert.ok(pattern, 'aggregate must declare its artifact filter');
    for (const name of componentNames) {
      assert.ok(path.matchesGlob(name, pattern), `required component excluded: ${name}`);
    }
    assert.equal(path.matchesGlob('test-governance-artifacts', pattern), false);
    assert.equal(path.matchesGlob('coverage-shadow-api-server-profraw-1', pattern), false);
  }
});


test('plugin composition batch supplies the real notification fixture', () => {
  const runner = fs.readFileSync(path.join(repoRoot, 'scripts/node/plugin-composition-test-batch/runner.js'), 'utf8');
  assert.match(runner, /example: 'notification_worker', env: 'NOTIFICATION_WORKER_FIXTURE'/u);
});

test('full quality and protocol fixtures supply an explicit external authentication callback origin', () => {
  assert.match(readQualityGateAction(), /export API_AUTH_PUBLIC_ORIGIN="\$\{API_AUTH_PUBLIC_ORIGIN:-https:\/\/auth-fixture\.example\}"/u);
  assert.match(readAiGatewayConcurrencyWorkflow(), /id: protocol_conformance\s+env:\s+API_AUTH_PUBLIC_ORIGIN: https:\/\/auth-fixture\.example/u);
});

test('opt-in in-repository PR quality gate dispatch pins the full candidate SHA', () => {
  const dispatcher = fs.readFileSync(
    path.join(repoRoot, '.github/workflows/pr-quality-gate-dispatch.yml'),
    'utf8',
  );
  const full = readQualityGateWorkflow();
  const assertContract = (source) => {
    assert.match(source, /pull_request:\s+types: \[labeled, synchronize\]/u);
    assert.match(source, /github\.event\.pull_request\.head\.repo\.full_name == github\.repository/u);
    assert.match(source, /github\.event\.label\.name == 'quality-gate'/u);
    assert.match(source, /contains\(github\.event\.pull_request\.labels\.\*\.name, 'quality-gate'\)/u);
    assert.match(source, /actual_sha.*gh api /u);
    assert.match(source, /if \[\[ "\$actual_sha" != "\$CANDIDATE_SHA" \]\]/u);
    assert.match(source, /gh workflow run quality-gate\.yml --repo "\$TARGET_REPO" --ref "\$CANDIDATE_REF"/u);
    assert.match(source, /-f candidate_sha="\$CANDIDATE_SHA"/u);
    assert.match(source, /-f react_doctor_base="\$BASE_SHA"/u);
  };
  assertContract(dispatcher);
  assert.match(full, /EXPECTED_CANDIDATE_SHA: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.scope == 'ci' && inputs\.candidate_sha \|\| '' \}\}/u);
  assert.match(full, /if \[\[ -n "\$EXPECTED_CANDIDATE_SHA" && "\$actual_sha" != "\$EXPECTED_CANDIDATE_SHA" \]\]/u);
  const mutations = [
    ['remove same-repo guard', 'head.repo.full_name == github.repository', 'head.repo.full_name != github.repository'],
    ['remove opt-in label', "github.event.label.name == 'quality-gate'", "github.event.label.name == 'random-label'"],
    ['remove SHA compare', '"$actual_sha" != "$CANDIDATE_SHA"', '"$actual_sha" == "$CANDIDATE_SHA"'],
    ['remove pinned SHA input', '-f candidate_sha="$CANDIDATE_SHA"', '-f candidate_sha="$BASE_SHA"'],
    ['remove protected comparison ref', '-f react_doctor_base="$BASE_SHA"', '-f react_doctor_base="$CANDIDATE_SHA"'],
  ];
  for (const [name, before, after] of mutations) {
    assert.ok(dispatcher.includes(before), name);
    assert.throws(() => assertContract(dispatcher.replace(before, after)), { code: 'ERR_ASSERTION' }, name);
  }
});

test('PR full quality dispatch fails closed on a moved head and sends exact candidate inputs', () => {
  const { spawnSync } = require('node:child_process');
  const source = fs.readFileSync(
    path.join(repoRoot, '.github/workflows/pr-quality-gate-dispatch.yml'),
    'utf8',
  );
  const script = source.split('        run: |\n')[1].trimEnd()
    .split('\n').map((line) => line.slice(10)).join('\n');
  const tmpRoot = path.join(repoRoot, 'tmp/test-governance');
  fs.mkdirSync(tmpRoot, { recursive: true });
  const fixture = fs.mkdtempSync(path.join(tmpRoot, 'pr-quality-dispatch-'));
  try {
    const log = path.join(fixture, 'invoked');
    fs.writeFileSync(path.join(fixture, 'gh'), [
      '#!/bin/sh',
      'if [ "$1" = api ]; then printf "%s" "$FAKE_GH_HEAD_SHA"; exit 0; fi',
      'if [ "$1" = workflow ] && [ "$2" = run ]; then printf "%s" "$*" >> "$FAKE_GH_LOG"; exit 0; fi',
      'exit 97',
    ].join('\n'), { mode: 0o755 });
    const head = 'a'.repeat(40);
    const base = 'b'.repeat(40);
    const env = {
      ...process.env, PATH: `${fixture}:${process.env.PATH}`,
      TARGET_REPO: 'taichuy/1flowbase', CANDIDATE_REF: 'codex/lean-probe',
      CANDIDATE_SHA: head, BASE_SHA: base, FAKE_GH_LOG: log, GH_TOKEN: 'fixture',
    };
    const stale = spawnSync('bash', ['-c', script], { env: { ...env, FAKE_GH_HEAD_SHA: 'c'.repeat(40) }, encoding: 'utf8' });
    assert.equal(stale.status, 1, stale.stderr);
    assert.equal(fs.existsSync(log), false, 'stale head must never dispatch');
    const exact = spawnSync('bash', ['-c', script], { env: { ...env, FAKE_GH_HEAD_SHA: head }, encoding: 'utf8' });
    assert.equal(exact.status, 0, exact.stderr);
    const args = fs.readFileSync(log, 'utf8');
    assert.match(args, /workflow run quality-gate\.yml/u);
    assert.ok(args.includes(`candidate_sha=${head}`));
    assert.ok(args.includes(`react_doctor_base=${base}`));
    assert.ok(args.includes('target_branch=codex/lean-probe'));
    assert.ok(args.includes('scope=ci'));
  } finally {
    fs.rmSync(fixture, { recursive: true, force: true });
  }
});

test('storage archive is the only CI coverage owner; standalone remains monolithic', () => {
  const { buildGateCommand, DEFAULT_AGGREGATE_SCOPES } = require('../commands.js');
  const workflow = readQualityGateWorkflow();
  const job = (name) => workflow.split(`  coverage-backend-storage-postgres-${name}:\n`)[1]?.split(/\n  [a-z][\w-]+:\n/u)[0] || '';
  assert.ok(job('build').includes('build-archive storage-postgres'));
  assert.ok(job('sharded').includes('shard: [1, 2, 3, 4]'));
  for (const setup of ['pnpm/action-setup', 'actions/setup-node', '--frozen-lockfile', './.github/actions/quality-gate']) assert.ok(job('sharded').includes(setup));
  assert.ok(job('sharded-merge').includes('INPUT_SCOPE: coverage-backend-storage-postgres-merge'));
  assert.deepEqual(buildGateCommand({ repoRoot, scope: 'coverage-backend-storage-postgres-sharded-3-of-4' }).args.slice(-4), ['shard','storage-postgres','3','4']);
  assert.deepEqual(buildGateCommand({ repoRoot, scope: 'coverage-backend-storage-postgres' }).args.slice(-2), ['backend','storage-postgres']);
  assert.ok(!DEFAULT_AGGREGATE_SCOPES.includes('coverage-backend-storage-postgres'));
});
