const fs = require('node:fs');
const path = require('node:path');
const { buildCargoCommandEnv, getRepoRoot, resolveOutputDir, runCommandSequence,
  runManagedCommandSequence } = require('../testing/warning-capture.js');
const { loadVerifyRuntimeConfig } = require('../testing/verify-runtime.js');
const { BACKEND_CONSISTENCY_GROUPS, BACKEND_CONSISTENCY_TARGETS } = require('./backend-targets.js');
const { parseCargoSuites } = require('./cargo-test-results.js');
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
  const selected = BACKEND_CONSISTENCY_TARGETS.filter(t => group === null || t.group === group);
  return Array.from(Map.groupBy(selected, t => t.packageName), ([pkg, targets]) => {
    const binaries = new Set(targets.map(t => t.testTarget));
    const filters = new Set(targets.map(t => t.filter));
    // All selected libtest binaries receive the same OR filters. A whole-binary
    // selection therefore needs an unfiltered run, never a narrower sibling filter.
    return {
      label: `consistency-${pkg}`,
      targets,
      command: 'cargo',
      args: ['test', '-p', pkg, '--jobs', String(cargoJobs),
        ...[...binaries].flatMap(bin => bin ? ['--test', bin] : ['--lib']),
        '--', `--test-threads=${cargoTestThreads}`, '--format=pretty',
        ...(filters.has('') ? [] : filters),
      ],
      cwd: 'api',
      env: buildCargoCommandEnv({ cargoParallelism: cargoJobs, incremental, testProfile: true }),
    };
  });
}

function readBatchCounts(result, targets) {
  const suites = parseCargoSuites(result);
  const binary = t => t.testTarget || t.packageName.replaceAll('-', '_');
  const expected = new Set(targets.map(binary));
  const byBinary = new Map();
  for (const suite of suites) {
    const names = [...suite.passed, ...suite.failed];
    if (!expected.delete(suite.binary) || (suite.verdict === 'ok') !== (suite.failedCount === 0) ||
        suite.passed.length !== suite.passedCount || suite.failed.length !== suite.failedCount ||
        new Set(names).size !== names.length || names.some(name => !targets.some(t => name.includes(t.filter)))) {
      throw new Error('unexpected binary, test name or inconsistent Cargo test results');
    }
    byBinary.set(suite.binary, suite);
  }
  if (expected.size && !(result.status !== 0 && suites.at(-1).verdict === 'FAILED')) {
    throw new Error('missing Cargo test binary');
  }
  return targets.map(target => {
    const suite = byBinary.get(binary(target));
    if (!suite) return null;
    const matches = name => name.includes(target.filter);
    return { passedCount: suite.passed.filter(matches).length, failedCount: suite.failed.filter(matches).length };
  });
}

function runBackendConsistencyCommandSequence(sequenceOptions) {
  const targets = sequenceOptions.commands.flatMap(command => command.targets.map(buildBackendConsistencyTargetResult));
  const targetByLabel = new Map(targets.map((target) => [target.label, target]));
  const writeError = sequenceOptions.writeStderr || process.stderr.write.bind(process.stderr);
  const status = runCommandSequence({
    ...sequenceOptions,
    onCommandComplete({ command, result }) {
      let counts;
      try {
        counts = readBatchCounts(result, command.targets);
      } catch (error) {
        writeError(`${command.label}: ${error.message}\n`);
      }
      let exitCode = result.status ?? 1;
      for (const [index, { label }] of command.targets.entries()) {
        const target = targetByLabel.get(label);
        if (counts?.[index] === null) continue; // not launched after Cargo failed fast
        if (counts) Object.assign(target, counts[index]);
        const executed = target.passedCount > 0 && target.failedCount === 0;
        const otherBinaryFailed = executed &&
          counts.some(row => row?.failedCount > 0);
        target.exitCode = otherBinaryFailed ? 0 : (result.status ?? 1);
        if (!target.exitCode && !executed) target.exitCode = 1;
        target.status = target.exitCode === 0 ? 'passed' : 'failed';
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
