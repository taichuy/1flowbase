const fs = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { spawnSync } = require('node:child_process');
const { backendThresholds } = require('../testing/coverage-thresholds.js');

const { STORAGE, HOST, storageSelection, validateStorageInventory } = require('./storage.js');
const API_SERVER_PACKAGE = 'api-server';
const { API_SOURCE_OWNERS, apiSourceOwners, apiPackageArgs } = require('../testing/contracts/api-source-owners.js');
const API_SOURCE_MARKERS = API_SOURCE_OWNERS.map((owner) => owner.sourcePathMarker);
const API_SERVER_LINE_THRESHOLD = backendThresholds.find(
  (entry) => entry.packageName === API_SERVER_PACKAGE
)?.line;
const ANSI_CONTROL_SEQUENCE_PATTERN = /\u001b(?:\[[0-?]*[ -/]*[@-~]|\][^\u0007]*(?:\u0007|\u001b\\)|[@-Z\\-_])/gu;

function shadowSpec(repoRoot, key) {
  if (key === 'storage-postgres') return { packages: [STORAGE, HOST], reportArgs: ['--package', STORAGE],
    markers: ['/api/crates/storage/durable/postgres/'], threshold: backendThresholds.find((e) => e.key === key).line };
  if (key !== API_SERVER_PACKAGE) throw Error(`unsupported coverage package: ${key}`);
  const owners = apiSourceOwners(repoRoot);
  return { packages: owners.map((owner) => owner.packageName), reportArgs: apiPackageArgs(repoRoot),
    markers: owners.map((owner) => owner.sourcePathMarker), threshold: API_SERVER_LINE_THRESHOLD };
}

function assertShard(shardIndex, shardCount) {
  if (!Number.isInteger(shardIndex) || !Number.isInteger(shardCount)
    || shardCount < 2 || shardIndex < 1 || shardIndex > shardCount) {
    throw new Error(`invalid coverage shard ${shardIndex}/${shardCount}`);
  }
}

function buildApiServerShardCommands({ repoRoot, shardIndex, shardCount, cargoTestThreads, key = API_SERVER_PACKAGE }) {
  assertShard(shardIndex, shardCount);
  const shardDir = path.join(repoRoot, 'tmp', 'test-governance', 'coverage-shadow', key, `shard-${shardIndex}`);
  const partition = `hash:${shardIndex}/${shardCount}`;
  const common = [...apiPackageArgs(repoRoot), '--partition', partition];

  return [
    { command: 'cargo', args: ['llvm-cov', 'show-env', '--sh'], cwd: path.join(repoRoot, 'api') },
    // report scans cached executables too; rebuild only the measured API packages.
    { command: 'cargo', args: ['clean', ...apiPackageArgs(repoRoot)], cwd: path.join(repoRoot, 'api') },
    { command: 'cargo', args: ['nextest', 'list', ...common, '--message-format', 'json'], cwd: path.join(repoRoot, 'api') },
    {
      command: 'cargo',
      args: ['nextest', 'run', ...common, '--test-threads', String(cargoTestThreads), '--no-fail-fast', '--no-tests=fail'],
      cwd: path.join(repoRoot, 'api'),
      // LLVM merges concurrent processes into a worker-sized pool per binary.
      // Including %p would instead retain a full profile for every test process.
      profilePattern: path.join(shardDir, `shard-${shardIndex}-%${cargoTestThreads}m.profraw`),
    },
  ];
}

function parseLlvmCovEnvironment(stdout) {
  const env = {};
  for (const line of stdout.replace(ANSI_CONTROL_SEQUENCE_PATTERN, '').split(/\r?\n/u)) {
    const match = line.match(/^export (?<key>[A-Z0-9_]+)=(?:'(?<quoted>.*)'|(?<bare>[^'].*))$/u);
    if (match) {
      env[match.groups.key] = (match.groups.quoted ?? match.groups.bare).replace(/'\\''/gu, "'");
    }
  }
  if (!env.RUSTC_WRAPPER || !env.CARGO_LLVM_COV) {
    throw new Error('cargo llvm-cov show-env did not return the required instrumentation environment');
  }
  return env;
}

function collectNextestTestIds(inventory, { ignored = false } = {}) {
  const suites = inventory?.['rust-suites'];
  if (!suites || typeof suites !== 'object') throw new Error('invalid nextest JSON inventory');
  return Object.entries(suites)
    .flatMap(([suiteId, suite]) => Object.entries(suite?.testcases || {})
      .filter(([, testcase]) => (testcase?.ignored === true) === ignored)
      // nextest checks ignored before partitioning. Ignored entries appear in
      // every shard, with filter-match mismatch/ignored, and never count as run.
      .filter(([, testcase]) => ignored || testcase?.['filter-match']?.status !== 'mismatch')
      .map(([testId]) => `${suiteId}::${testId}`))
    .sort();
}

function validateShardInventories({ fullInventory, shardInventories }) {
  const fullIds = collectNextestTestIds(fullInventory);
  if (fullIds.length === 0) throw new Error('coverage full inventory has no runnable tests');
  const expected = new Set(fullIds);
  const fullIgnoredIds = collectNextestTestIds(fullInventory, { ignored: true });
  const seen = new Set();
  const duplicates = [];
  for (const shardInventory of shardInventories) {
    for (const testId of collectNextestTestIds(shardInventory)) {
      if (seen.has(testId)) duplicates.push(testId);
      seen.add(testId);
    }
    if (JSON.stringify(collectNextestTestIds(shardInventory, { ignored: true })) !== JSON.stringify(fullIgnoredIds)) {
      throw new Error('coverage shard ignored inventory does not match full inventory');
    }
  }
  const missing = fullIds.filter((testId) => !seen.has(testId));
  const extra = [...seen].filter((testId) => !expected.has(testId));
  if (duplicates.length || missing.length || extra.length) {
    throw new Error(`coverage shard inventory mismatch: duplicate=${duplicates.length}, missing=${missing.length}, extra=${extra.length}`);
  }
  return {
    fullCount: fullIds.length,
    ignoredCount: fullIgnoredIds.length,
    shardCount: shardInventories.length,
  };
}

function parseNextestSummary(output) {
  const summaries = [...output.replace(ANSI_CONTROL_SEQUENCE_PATTERN, '').matchAll(
    /^\s*Summary\s+\[[^\]\r\n]+\]\s+(\d+) tests? run:\s*([^\r\n]*)$/gmu
  )];
  if (summaries.length !== 1) throw new Error('coverage shard requires one nextest execution summary');
  const [, total, details] = summaries[0];
  const passedCount = Number(details.match(/\b(\d+) passed\b/u)?.[1] ?? 0);
  const failedCount = Number(details.match(/\b(\d+) failed\b/u)?.[1] ?? 0);
  const testCount = Number(total);
  if (!(testCount > 0 && passedCount === testCount && failedCount === 0)) {
    throw new Error('coverage shard has no complete nonzero passing nextest execution');
  }
  // nextest skipped includes partition/filter exclusions; it is not ignored.
  return { testCount, passedCount, failedCount };
}

function shardProfiles(directory, shardIndex) {
  const profiles = fs.readdirSync(directory)
    .filter((name) => name.startsWith(`shard-${shardIndex}-`) && name.endsWith('.profraw'));
  for (const profile of profiles) {
    const info = fs.statSync(path.join(directory, profile));
    if (!info.isFile() || info.size === 0) throw new Error(`coverage shard has an empty or invalid profile: ${profile}`);
  }
  if (profiles.length === 0) throw new Error(`coverage shard ${shardIndex} produced no profraw files`);
  return profiles;
}

function validateShardMetadata({ metadata, inventory, shardIndex, shardCount, expectedSha, directory, key = API_SERVER_PACKAGE, expectedPackages = [API_SERVER_PACKAGE] }) {
  if (!expectedSha || metadata?.sha !== expectedSha) {
    throw new Error('coverage shards do not belong to the same frozen SHA');
  }
  if (metadata.package !== key
    || JSON.stringify(metadata.packages) !== JSON.stringify(expectedPackages)
    || metadata.partition !== `hash:${shardIndex}/${shardCount}`) {
    throw new Error(`coverage shard ${shardIndex} metadata package or partition mismatch`);
  }
  const testCount = collectNextestTestIds(inventory).length;
  const ignoredCount = collectNextestTestIds(inventory, { ignored: true }).length;
  if (testCount === 0 || metadata.testCount !== testCount || metadata.ignoredCount !== ignoredCount
    || metadata.exitCode !== 0 || metadata.passedCount !== testCount || metadata.failedCount !== 0) {
    throw new Error(`coverage shard ${shardIndex} metadata does not prove complete nonzero passing execution`);
  }
  const profiles = shardProfiles(directory, shardIndex);
  if (metadata.profileCount !== profiles.length) {
    throw new Error(`coverage shard ${shardIndex} metadata profile count mismatch`);
  }
  return profiles;
}

function canonicalCoverageSummary(summary) {
  const data = summary?.data?.[0];
  if (!data?.totals || !Array.isArray(data.files)) throw new Error('invalid cargo llvm-cov JSON summary');
  return {
    totals: data.totals,
    files: data.files
      .map((file) => ({ filename: file.filename, summary: file.summary }))
      .sort((left, right) => left.filename.localeCompare(right.filename)),
  };
}

function validateCoverageSummary(summary, sourceMarkers = API_SOURCE_MARKERS, threshold = API_SERVER_LINE_THRESHOLD, useReportTotals = false) {
  const coverage = canonicalCoverageSummary(summary);
  const structuralMetrics = Object.keys(coverage.totals).sort();
  const ownedLines = coverage.files
    .filter((file) => sourceMarkers.some((marker) => file.filename.replaceAll('\\', '/').includes(marker)))
    .map((file) => file.summary.lines);
  if (ownedLines.length === 0) {
    throw new Error('merged API coverage contains no API-owned source files');
  }
  if (ownedLines.some((lines) => !Number.isInteger(lines?.count) || !Number.isInteger(lines?.covered)
    || lines.count < 0 || lines.covered < 0 || lines.covered > lines.count)) {
    throw new Error('merged API coverage contains invalid API-owned line counts');
  }
  const lines = ownedLines.reduce((total, current) => ({
    count: total.count + (current?.count ?? 0),
    covered: total.covered + (current?.covered ?? 0),
  }), { count: 0, covered: 0 });
  if (lines.count === 0) throw new Error('merged API coverage contains no API-owned executable lines');
  const lineCoveragePercent = useReportTotals ? coverage.totals.lines?.percent : (lines.covered / lines.count) * 100;
  if (!Number.isFinite(lineCoveragePercent) || lineCoveragePercent < 0 || lineCoveragePercent > 100) throw Error('invalid coverage percentage');
  if (!Number.isFinite(threshold)
    || lineCoveragePercent < threshold) {
    throw new Error(
      `merged API coverage lines ${lineCoveragePercent.toFixed(2)}% is below ${Number(threshold).toFixed(2)}%`
    );
  }
  return {
    fileCount: coverage.files.length,
    structuralMetrics,
    lineCoveragePercent,
    minimumLineCoveragePercent: threshold,
  };
}

function compareCoverageSummaries(monolithic, merged, ...validationArgs) {
  const expected = canonicalCoverageSummary(monolithic);
  const actual = canonicalCoverageSummary(merged);
  const validation = validateCoverageSummary(merged, ...validationArgs);
  const { structuralMetrics } = validation;
  for (const metric of structuralMetrics) {
    if (expected.totals[metric]?.count !== actual.totals[metric]?.count) {
      throw new Error(`coverage shadow mismatch in ${metric} denominator`);
    }
  }
  const expectedFiles = new Map(expected.files.map((file) => [file.filename, file.summary]));
  const actualFiles = new Map(actual.files.map((file) => [file.filename, file.summary]));
  if (JSON.stringify([...expectedFiles.keys()]) !== JSON.stringify([...actualFiles.keys()])) {
    throw new Error('coverage shadow mismatch in file inventory');
  }
  let nondeterministicFiles = 0;
  for (const [filename, expectedSummary] of expectedFiles) {
    const actualSummary = actualFiles.get(filename);
    for (const metric of Object.keys(expectedSummary)) {
      if (expectedSummary[metric]?.count !== actualSummary?.[metric]?.count) {
        throw new Error(`coverage shadow mismatch in per-file ${metric} denominator: ${filename}`);
      }
    }
    if (JSON.stringify(expectedSummary) !== JSON.stringify(actualSummary)) nondeterministicFiles += 1;
  }
  const coveredDeltas = Object.fromEntries(structuralMetrics.map((metric) => [
    metric,
    (actual.totals[metric]?.covered ?? 0) - (expected.totals[metric]?.covered ?? 0),
  ]));
  return {
    ...validation,
    nondeterministicFiles,
    coveredDeltas,
  };
}

function run(command, {
  env, spawnSyncImpl = spawnSync, capture = false, logPrefix, capturePrefix,
  writeStdout = (text) => process.stdout.write(text),
  writeStderr = (text) => process.stderr.write(text),
} = {}) {
  // File-backed capture retains raw failure output without spawnSync truncation.
  const outputFiles = logPrefix ? [`${logPrefix}.stdout.log`, `${logPrefix}.stderr.log`] : [];
  const outputFds = [];
  let result;
  try {
    for (const file of outputFiles) outputFds.push(fs.openSync(file, 'w'));
    result = spawnSyncImpl(command.command, command.args, {
      cwd: command.cwd,
      env,
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
      stdio: logPrefix ? ['ignore', ...outputFds] : capture ? 'pipe' : 'inherit',
    });
  } finally {
    for (const fd of outputFds) fs.closeSync(fd);
  }
  let stdout = result.stdout || '';
  let stderr = result.stderr || '';
  if (capturePrefix) {
    // The bounded console tail may omit the first compiler error. Preserve the
    // complete buffered listing streams in the current shard artifact as well.
    fs.writeFileSync(`${capturePrefix}.stdout.log`, stdout);
    fs.writeFileSync(`${capturePrefix}.stderr.log`, stderr);
  }
  if (logPrefix) {
    // Keep raw output even on failure; no successful metadata is written then.
    stdout = fs.readFileSync(outputFiles[0], 'utf8');
    stderr = fs.readFileSync(outputFiles[1], 'utf8');
    writeStdout(stdout);
    writeStderr(stderr);
  } else if (capture && (result.error || result.status !== 0)) {
    // Listing and environment commands use buffered capture. Keep their failure evidence
    // visible before throwing, while bounding each stream independently in the CI log.
    const byteLimit = 64 * 1024;
    for (const [output, writeOutput] of [[stdout, writeStdout], [stderr, writeStderr]]) {
      const bytes = Buffer.from(output);
      writeOutput(bytes.length > byteLimit
        ? `[${bytes.length - byteLimit} earlier bytes omitted]\n${bytes.subarray(-byteLimit).toString('utf8')}`
        : output);
    }
  }
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command.command} ${command.args.join(' ')} failed with exit code ${result.status ?? 1}`);
  return logPrefix ? `${stdout}\n${stderr}` : stdout;
}

const archiveName = (key) => `${key}-nextest.tar.zst`;
const FROZEN_SHA = /^(?!0+$)[0-9a-f]{40}$/u;

function sha256File(file) {
  const hash = createHash('sha256');
  const fd = fs.openSync(file, 'r');
  const buffer = Buffer.allocUnsafe(1024 * 1024);
  try {
    let length;
    while ((length = fs.readSync(fd, buffer)) > 0) hash.update(buffer.subarray(0, length));
    return hash.digest('hex');
  } finally {
    fs.closeSync(fd);
  }
}

function verifyFrozenCheckout({ repoRoot, env, spawnSyncImpl }) {
  const sha = env.QUALITY_GATE_TARGET_SHA;
  const options = { env, spawnSyncImpl, capture: true };
  if (!FROZEN_SHA.test(sha ?? '') || run({ command: 'git', args: ['rev-parse', 'HEAD'], cwd: repoRoot }, options).trim() !== sha) {
    throw new Error('coverage archive requires the exact frozen SHA checkout');
  }
  run({ command: 'git', args: ['diff', '--quiet', 'HEAD', '--', 'api'], cwd: repoRoot }, options);
  return sha;
}

function archiveNextestArgs(archivePath, apiCwd) {
  return ['--archive-file', archivePath, '--workspace-remap', apiCwd];
}

function buildCoverageArchive({ repoRoot, archiveDir, key = API_SERVER_PACKAGE, env = process.env, spawnSyncImpl }) {
  const sha = verifyFrozenCheckout({ repoRoot, env, spawnSyncImpl });
  const cwd = path.join(repoRoot, 'api');
  const archivePath = path.join(archiveDir, archiveName(key));
  const inventoryPath = path.join(archiveDir, 'full-inventory.json');
  const metadataPath = path.join(archiveDir, 'archive.json');
  fs.mkdirSync(archiveDir, { recursive: true });
  for (const file of [archivePath, inventoryPath, metadataPath]) fs.rmSync(file, { force: true });
  const llvmEnv = parseLlvmCovEnvironment(run({ command: 'cargo', args: ['llvm-cov', 'show-env', '--sh'], cwd }, {
    env, spawnSyncImpl, capture: true,
  }));
  const instrumentedEnv = { ...env, ...llvmEnv, CARGO_PROFILE_TEST_DEBUG: '0' };
  const spec = shadowSpec(repoRoot, key);
  const packageArgs = spec.packages.flatMap((name) => ['--package', name]);
  const selection = key === 'storage-postgres' ? storageSelection(JSON.parse(run({command: 'cargo',
    args: ['metadata', '--locked', '--no-deps', '--format-version', '1'], cwd}, {env, spawnSyncImpl, capture:true}))) : null;
  if (key === API_SERVER_PACKAGE) {
    run({ command: 'cargo', args: ['clean', ...packageArgs], cwd }, { env: instrumentedEnv, spawnSyncImpl });
  }
  // Storage consumers report from the extracted archive, never the producer target tree.
  // Unselected/stale executables in its build cache cannot affect the denominator.
  run({ command: 'cargo', args: ['nextest', 'archive', '--locked', ...packageArgs, ...(selection?.args || []), '--archive-file', archivePath], cwd }, {
    env: instrumentedEnv, spawnSyncImpl,
  });
  // List the archived binaries, never a new build, so the full inventory is bound to the executable set.
  const inventory = JSON.parse(run({ command: 'cargo', args: ['nextest', 'list',
    ...archiveNextestArgs(archivePath, cwd), '--message-format', 'json'], cwd }, { env, spawnSyncImpl, capture: true }));
  if (!collectNextestTestIds(inventory).length) throw new Error('coverage archive has no runnable tests');
  if (selection) validateStorageInventory(inventory, selection.suites);
  fs.writeFileSync(inventoryPath, `${JSON.stringify(inventory)}\n`);
  fs.writeFileSync(metadataPath, `${JSON.stringify({
    sha, packages: spec.packages,
    archiveSha256: sha256File(archivePath), inventorySha256: sha256File(inventoryPath),
  }, null, 2)}\n`);
}

function readVerifiedArchive({ repoRoot, archiveDir, key, env, spawnSyncImpl }) {
  const sha = verifyFrozenCheckout({ repoRoot, env, spawnSyncImpl });
  const metadata = readJson(path.join(archiveDir, 'archive.json'));
  const archivePath = path.join(archiveDir, archiveName(key));
  const inventoryPath = path.join(archiveDir, 'full-inventory.json');
  if (metadata.sha !== sha) throw new Error('coverage archive does not belong to the same frozen SHA');
  if (JSON.stringify(metadata.packages) !== JSON.stringify(shadowSpec(repoRoot, key).packages)
    || metadata.archiveSha256 !== sha256File(archivePath) || metadata.inventorySha256 !== sha256File(inventoryPath)) {
    throw new Error('coverage archive package or artifact integrity mismatch');
  }
  return { archivePath, archiveSha256: metadata.archiveSha256, fullInventory: readJson(inventoryPath) };
}

function runCoverageShard({
  key = API_SERVER_PACKAGE,
  repoRoot, shardIndex, shardCount, cargoTestThreads, archiveDir, env = process.env, spawnSyncImpl, writeStdout, writeStderr,
}) {
  if (key !== API_SERVER_PACKAGE && !archiveDir) throw Error('storage shards require an archive');
  let [showEnv, cleanObjects, listTests, runTests] = buildApiServerShardCommands({ repoRoot, shardIndex, shardCount, cargoTestThreads, key });
  const shardDir = path.dirname(runTests.profilePattern);
  fs.rmSync(shardDir, { recursive: true, force: true });
  fs.mkdirSync(shardDir, { recursive: true });
  if (!env.QUALITY_GATE_TARGET_SHA?.trim()) throw new Error('coverage shard requires a frozen SHA');
  const archive = archiveDir ? readVerifiedArchive({ repoRoot, archiveDir, key, env, spawnSyncImpl }) : null;
  const llvmEnv = archive ? {} : parseLlvmCovEnvironment(run(showEnv, {
    env, spawnSyncImpl, capture: true, writeStdout, writeStderr,
  }));
  const instrumentedEnv = {
    ...env,
    ...llvmEnv,
    LLVM_PROFILE_FILE: runTests.profilePattern,
    CARGO_PROFILE_TEST_DEBUG: '0',
    RUST_MIN_STACK: String(8 * 1024 * 1024),
  };
  if (archive) {
    const common = [...archiveNextestArgs(archive.archivePath, runTests.cwd), '--partition', `hash:${shardIndex}/${shardCount}`];
    listTests = { ...listTests, args: ['nextest', 'list', ...common, '--message-format', 'json'] };
    runTests = { ...runTests, args: ['nextest', 'run', ...common, '--test-threads', String(cargoTestThreads), '--no-fail-fast', '--no-tests=fail'] };
  } else {
    run(cleanObjects, { env: instrumentedEnv, spawnSyncImpl });
  }
  const inventoryText = run(listTests, {
    env: instrumentedEnv, spawnSyncImpl, capture: true, writeStdout, writeStderr,
    capturePrefix: path.join(shardDir, `nextest-list-${shardIndex}`),
  });
  const inventory = JSON.parse(inventoryText);
  fs.writeFileSync(path.join(shardDir, `inventory-${shardIndex}.json`), `${JSON.stringify(inventory)}\n`, 'utf8');
  const testCount = collectNextestTestIds(inventory).length;
  if (testCount === 0) throw new Error('coverage shard inventory has no runnable tests');
  const execution = parseNextestSummary(run(runTests, {
    env: instrumentedEnv, spawnSyncImpl, writeStdout, writeStderr,
    logPrefix: path.join(shardDir, `nextest-${shardIndex}`),
  }));
  if (execution.testCount !== testCount) throw new Error('coverage shard executed count does not match its inventory');
  const profiles = shardProfiles(shardDir, shardIndex);
  fs.writeFileSync(path.join(shardDir, `metadata-${shardIndex}.json`), `${JSON.stringify({
    package: key,
    packages: shadowSpec(repoRoot, key).packages,
    partition: `hash:${shardIndex}/${shardCount}`,
    sha: env.QUALITY_GATE_TARGET_SHA || '',
    testCount,
    ignoredCount: collectNextestTestIds(inventory, { ignored: true }).length,
    exitCode: 0,
    passedCount: execution.passedCount,
    failedCount: execution.failedCount,
    profileCount: profiles.length,
    ...(archive && { archiveSha256: archive.archiveSha256 }),
  }, null, 2)}\n`, 'utf8');
}

function readJson(filePath) {
  return JSON.parse(fs.readFileSync(filePath, 'utf8'));
}

function mergeCoverageShadow({
  key = API_SERVER_PACKAGE,
  repoRoot,
  shardCount,
  monolithicPath,
  monolithicShaPath,
  archiveDir,
  env = process.env,
  spawnSyncImpl,
}) {
  assertShard(1, shardCount);
  if (key !== API_SERVER_PACKAGE && !archiveDir) throw Error('storage merge requires an archive');
  const spec = shadowSpec(repoRoot, key);
  const root = path.join(repoRoot, 'tmp', 'test-governance', 'coverage-shadow', key);
  const shardRoot = path.join(root, 'downloaded');
  const mergedPath = path.join(root, `${key}-merged.json`);
  const evidencePath = path.join(root, 'equivalence.json');
  const coveragePath = path.join(repoRoot, 'tmp', 'test-governance', 'coverage', 'backend', `${key}.json`);
  for (const outputPath of [mergedPath, evidencePath, coveragePath]) fs.rmSync(outputPath, { force: true });
  const inventories = [];
  const metadata = [];
  for (let index = 1; index <= shardCount; index += 1) {
    inventories.push(readJson(path.join(shardRoot, `inventory-${index}.json`)));
    metadata.push(readJson(path.join(shardRoot, `metadata-${index}.json`)));
  }
  const shas = new Set(metadata.map((item) => item?.sha));
  const expectedSha = env.QUALITY_GATE_TARGET_SHA || '';
  const monolithicSha = monolithicShaPath
    ? fs.readFileSync(monolithicShaPath, 'utf8').trim()
    : expectedSha;
  if (!expectedSha.trim() || shas.size !== 1 || !shas.has(expectedSha) || monolithicSha !== expectedSha) {
    throw new Error('coverage shards do not belong to the same frozen SHA');
  }
  const profiles = metadata.flatMap((item, offset) => validateShardMetadata({
    metadata: item, inventory: inventories[offset], shardIndex: offset + 1,
    shardCount, expectedSha, directory: shardRoot,
    key, expectedPackages: spec.packages,
  }));
  if (fs.readdirSync(shardRoot).filter((name) => name.endsWith('.profraw')).length !== profiles.length) {
    throw new Error('coverage shadow contains unexpected shard profiles');
  }

  const apiCwd = path.join(repoRoot, 'api');
  const archive = archiveDir ? readVerifiedArchive({ repoRoot, archiveDir, key, env, spawnSyncImpl }) : null;
  let targetDir;
  let instrumentedEnv;
  let fullInventory;
  if (archive) {
    if (metadata.some((item) => item.archiveSha256 !== archive.archiveSha256)) {
      throw new Error('coverage shards did not run the same instrumented archive');
    }
    fullInventory = archive.fullInventory;
    const extraction = path.join(root, 'merge-archive');
    fs.rmSync(extraction, { recursive: true, force: true });
    fs.mkdirSync(extraction, { recursive: true });
    targetDir = path.join(extraction, 'target');
    // Nextest restores the explicit archived executable set under extract-to/target.
    // Binaries-only lists/extracts it without running tests or invoking a build.
    run({ command: 'cargo', args: ['nextest', 'list', ...archiveNextestArgs(archive.archivePath, apiCwd),
      '--extract-to', extraction, '--list-type', 'binaries-only', '--message-format', 'json'], cwd: apiCwd },
    { env, spawnSyncImpl, capture: true });
    instrumentedEnv = { ...env, CARGO_TARGET_DIR: targetDir, CARGO_LLVM_COV_TARGET_DIR: targetDir,
      CARGO_LLVM_COV_BUILD_DIR: targetDir };
  } else {
    targetDir = path.resolve(apiCwd, env.CARGO_TARGET_DIR || 'target');
    fs.mkdirSync(targetDir, { recursive: true });
    for (const name of fs.readdirSync(targetDir).filter((entry) => entry.endsWith('.profraw'))) {
      fs.rmSync(path.join(targetDir, name), { force: true });
    }
    const showEnv = { command: 'cargo', args: ['llvm-cov', 'show-env', '--sh'], cwd: apiCwd };
    const llvmEnv = parseLlvmCovEnvironment(run(showEnv, { env, spawnSyncImpl, capture: true }));
    instrumentedEnv = { ...env, ...llvmEnv, CARGO_PROFILE_TEST_DEBUG: '0' };
    run({ command: 'cargo', args: ['clean', ...apiPackageArgs(repoRoot)], cwd: apiCwd },
      { env: instrumentedEnv, spawnSyncImpl });
    fullInventory = JSON.parse(run({
      command: 'cargo', args: ['nextest', 'list', ...apiPackageArgs(repoRoot), '--message-format', 'json'], cwd: apiCwd,
    }, { env: instrumentedEnv, spawnSyncImpl, capture: true }));
  }
  const inventoryResult = validateShardInventories({ fullInventory, shardInventories: inventories });
  for (const profile of profiles) {
    fs.copyFileSync(path.join(shardRoot, profile), path.join(targetDir, profile));
  }
  run({
    command: 'cargo',
    args: ['llvm-cov', 'report', ...spec.reportArgs, '--json', '--summary-only', '--verbose', '--output-path', mergedPath],
    cwd: apiCwd,
  }, { env: instrumentedEnv, spawnSyncImpl });
  const mergedSummary = readJson(mergedPath);
  const sourceMarkers = spec.markers;
  const validationArgs = [sourceMarkers, spec.threshold, key === 'storage-postgres'];
  const coverage = validateCoverageSummary(mergedSummary, ...validationArgs);
  const staleSources = mergedSummary.data[0].files
    .map((file) => file.filename.replaceAll('\\', '/'))
    .filter((filename) => sourceMarkers.some((marker) => filename.includes(marker)))
    .filter((filename) => !fs.existsSync(path.join(repoRoot,
      filename.slice(filename.indexOf(sourceMarkers.find((marker) => filename.includes(marker))) + 1))));
  if (staleSources.length) {
    throw new Error(`API coverage contains sources absent from the candidate: ${staleSources.join(', ')}`);
  }
  const evidence = {
    sha: [...shas][0],
    inventory: inventoryResult,
    ...(archive && { archiveSha256: archive.archiveSha256 }),
    shards: metadata,
    coverage,
  };
  if (monolithicPath) {
    evidence.comparison = compareCoverageSummaries(readJson(monolithicPath), mergedSummary, ...validationArgs);
  }
  fs.writeFileSync(evidencePath, `${JSON.stringify(evidence, null, 2)}\n`, 'utf8');
  fs.mkdirSync(path.dirname(coveragePath), { recursive: true });
  fs.copyFileSync(mergedPath, coveragePath);
}

module.exports = {
  buildCoverageArchive, buildApiServerCoverageArchive: buildCoverageArchive,
  buildApiServerShardCommands,
  collectNextestTestIds,
  compareCoverageSummaries,
  mergeCoverageShadow, mergeApiServerShadow: mergeCoverageShadow,
  parseLlvmCovEnvironment,
  parseNextestSummary,
  runCoverageShard, runApiServerShard: runCoverageShard,
  validateCoverageSummary,
  validateShardInventories,
  validateShardMetadata,
};
