const fs = require('node:fs');
const path = require('node:path');
const { buildCargoCommandEnv, getRepoRoot, resolveOutputDir, runCommandSequence,
  runManagedCommandSequence } = require('../testing/warning-capture.js');
const { loadVerifyRuntimeConfig } = require('../testing/verify-runtime.js');
const { BACKEND_CONSISTENCY_GROUPS, BACKEND_CONSISTENCY_TARGETS } = require('./backend-targets.js');
const { parseCargoSuites, parseCargoTestCounts } = require('./cargo-test-results.js');
const BACKEND_CONSISTENCY_TARGET_REPORT_FILE = 'backend-consistency-targets.json';

function buildBackendConsistencyTargetResult({ label, packageName, filter, testTarget = '' }) {
  return {
    label, packageName, filter, testTarget,
    status: 'skipped',
    exitCode: null,
    durationMs: null,
    passedCount: null,
    failedCount: null,
  };
}

function writeBackendConsistencyTargetReport({ repoRoot, env, targets }) {
  const outputDir = resolveOutputDir(repoRoot, env);
  fs.mkdirSync(outputDir, { recursive: true });
  fs.writeFileSync(
    path.join(outputDir, BACKEND_CONSISTENCY_TARGET_REPORT_FILE),
    `${JSON.stringify({ targets }, null, 2)}\n`,
    'utf8'
  );
}

function buildBackendConsistencyCommands({
  cargoJobs,
  cargoTestThreads,
  incremental = false,
  group = null,
}) {
  const batches = [];
  for (const target of BACKEND_CONSISTENCY_TARGETS) {
    if (group !== null && target.group !== group) continue;
    const batch = batches.at(-1);
    const previous = batch?.at(-1);
    // Preserve inventory/fail-fast order. A package alone is not a libtest binary.
    if (target.testTarget && previous?.testTarget && previous.group === target.group
        && previous.packageName === target.packageName && (
          (target.filter && previous.filter && previous.testTarget === target.testTarget) ||
          (!target.filter && !previous.filter && !batch.some(t => t.testTarget === target.testTarget))
        )) {
      batch.push(target);
    } else {
      batches.push([target]);
    }
  }
  return batches.map(targets => {
    const [first] = targets;
    const batched = targets.length > 1;
    const wholeBinaries = batched && !first.filter;
    const binaries = wholeBinaries ? targets : [first];
    return {
      label: batched ? `consistency-${first.group}-${first.testTarget}-batch` : first.label,
      targets,
      command: 'cargo',
      args: ['test', '-p', first.packageName, '--jobs', String(cargoJobs),
        ...(!batched ? [first.filter] : []), ...binaries.flatMap(t => t.testTarget ? ['--test', t.testTarget] : []),
        '--', `--test-threads=${cargoTestThreads}`,
        ...(batched ? ['--format=pretty', ...(wholeBinaries ? [] : targets.map(t => t.filter))] : []),
      ],
      cwd: 'api',
      env: buildCargoCommandEnv({ cargoParallelism: cargoJobs, incremental, testProfile: true }),
    };
  });
}

function readBatchCounts(result, targets) {
  const suites = parseCargoSuites(result);
  if (!targets[0].filter) {
    const byBinary = new Map(suites.map(suite => [suite.binary, suite]));
    // Cargo may reorder binaries and stops launching them after a failed suite.
    const stopped = result.status !== 0 && suites.at(-1)?.verdict === 'FAILED';
    if (byBinary.size !== suites.length || (!stopped && suites.length !== targets.length) ||
        suites.some(s => !targets.some(t => t.testTarget === s.binary) ||
          (s.verdict === 'ok') !== (s.failedCount === 0) ||
          s.passed.length !== s.passedCount || s.failed.length !== s.failedCount)) {
      throw new Error('missing binary or inconsistent whole-target Cargo test results');
    }
    return targets.map(t => {
      const suite = byBinary.get(t.testTarget);
      return suite ? { passedCount: suite.passedCount, failedCount: suite.failedCount } : null;
    });
  }
  const [suite] = suites;
  if (suites.length !== 1 || suite.binary !== targets[0].testTarget ||
      (suite.verdict === 'ok') !== (suite.failedCount === 0) ||
      suite.passed.length !== suite.passedCount || suite.failed.length !== suite.failedCount) {
    throw new Error('missing binary or inconsistent named Cargo test results');
  }
  const names = [...suite.passed, ...suite.failed];
  if (new Set(names).size !== names.length || names.some(name => !targets.some(t => name.includes(t.filter)))) {
    throw new Error('unexpected or duplicate Cargo test name');
  }
  return targets.map(({ filter }) => ({
    passedCount: suite.passed.filter(name => name.includes(filter)).length,
    failedCount: suite.failed.filter(name => name.includes(filter)).length,
  }));
}

function runBackendConsistencyCommandSequence(sequenceOptions) {
  const targets = sequenceOptions.commands.flatMap(command => command.targets.map(buildBackendConsistencyTargetResult));
  const targetByLabel = new Map(targets.map((target) => [target.label, target]));
  const writeError = sequenceOptions.writeStderr || process.stderr.write.bind(process.stderr);
  const status = runCommandSequence({
    ...sequenceOptions,
    onCommandComplete({ command, result, startedAtMs, finishedAtMs }) {
      const batch = command.targets.length > 1;
      let counts;
      try {
        counts = batch ? readBatchCounts(result, command.targets)
          : [parseCargoTestCounts(`${result.stdout || ''}\n${result.stderr || ''}`)];
      } catch (error) {
        writeError(`${command.label}: ${error.message}\n`);
      }
      let exitCode = result.status ?? 1;
      for (const [index, { label }] of command.targets.entries()) {
        const target = targetByLabel.get(label);
        if (counts?.[index] === null) continue; // not launched after Cargo failed fast
        if (counts) Object.assign(target, counts[index]);
        const executed = target.passedCount > 0 && target.failedCount === 0;
        const otherBinaryFailed = batch && !command.targets[0].filter && executed &&
          counts.some(row => row?.failedCount > 0);
        target.exitCode = otherBinaryFailed ? 0 : (result.status ?? 1);
        if (!target.exitCode && !executed) target.exitCode = 1;
        target.status = target.exitCode === 0 ? 'passed' : 'failed';
        // A shared process has no individually measured per-selector duration.
        target.durationMs = batch ? null : Math.max(0, finishedAtMs - startedAtMs);
        if (result.status === 0 && !executed) {
          writeError(`${label}: no executed passing tests; refusing empty consistency gate\n`);
        }
        exitCode ||= target.exitCode;
      }
      return exitCode;
    },
  });

  writeBackendConsistencyTargetReport({
    repoRoot: sequenceOptions.repoRoot,
    env: sequenceOptions.env,
    targets,
  });

  return status;
}

async function runBackendConsistency(argv = [], deps = {}) {
  if (argv.includes('-h') || argv.includes('--help')) {
    (deps.writeStdout || ((text) => process.stdout.write(text)))(
      'Usage: node scripts/node/cli/quality/verify-backend-consistency.js [control-runtime|storage|api]\n'
        + 'Runs targeted backend Rust data/state consistency regression suites.\n'
    );
    return 0;
  }

  const [group = null, ...extraArgs] = argv;
  if (extraArgs.length > 0 || (group !== null && !BACKEND_CONSISTENCY_GROUPS.includes(group))) {
    throw new Error(`Unknown backend consistency group: ${argv.join(' ')}`);
  }

  const repoRoot = deps.repoRoot || getRepoRoot();
  const env = deps.env || process.env;
  const runtimeConfig = deps.runtimeConfig || loadVerifyRuntimeConfig({ repoRoot, env });
  const managedRunner = deps.managedRunnerImpl || runManagedCommandSequence;

  return managedRunner({
    repoRoot,
    env,
    scope: group ? `verify-backend-consistency-${group}` : 'verify-backend-consistency',
    lockMode: 'heavy',
    commandDisplay: `node scripts/node/cli/quality/verify-backend-consistency.js${group ? ` ${group}` : ''}`,
    runtimeConfig,
    commands: buildBackendConsistencyCommands({
      cargoJobs: runtimeConfig.backend.cargoJobs,
      cargoTestThreads: runtimeConfig.backend.cargoTestThreads,
      incremental: runtimeConfig.backend.incremental,
      group,
    }),
    spawnSyncImpl: deps.spawnSyncImpl,
    writeStdout: deps.writeStdout,
    writeStderr: deps.writeStderr,
    runCommandSequenceImpl: (sequenceOptions) => runBackendConsistencyCommandSequence({
      ...sequenceOptions,
      nowImpl: deps.nowImpl,
    }),
  });
}

module.exports = { buildBackendConsistencyCommands, runBackendConsistencyCommandSequence, runBackendConsistency };
