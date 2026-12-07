const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const root = path.resolve(__dirname, '../../../..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');

test("container image workflows keep vulnerability findings as warnings", () => {
  const publishWorkflow = read('.github/workflows/container-images.yml');
  const qualityGateWorkflow = read('.github/workflows/quality-gate.yml');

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
  const workflow = read('.github/workflows/container-images.yml');
  const apiServerDockerfile = read('docker/api-server.Dockerfile');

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

test('release target keys reuse compatible commits without crossing build environments', () => {
  const workflow = read('.github/workflows/container-images.yml');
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
  const workflow = read('.github/workflows/container-images.yml');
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
