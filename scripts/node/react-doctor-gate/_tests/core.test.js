const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { sourceDigest } = require('../diagnostic-review.js');

const {
  buildReactDoctorCommand,
  resolveReactDoctorDiffBase,
  resolveSuppressedDiagnostics,
  runReactDoctorGate,
} = require('../core.js');

test('buildReactDoctorCommand records an explicit base while scanning JSON evidence', () => {
  assert.deepEqual(buildReactDoctorCommand({ repoRoot: '/repo', diffBase: 'abc123', scanMode: 'diff' }), {
    command: 'npm',
    args: [
      'exec',
      '--yes',
      '--package',
      'react-doctor@0.2.16',
      '--',
      'react-doctor',
      'web/app',
      '--diff',
      'abc123',
      '--json',
      '--no-score',
      '--fail-on',
      'none',
      '--verbose',
      '--no-color',
    ],
    cwd: '/repo',
  });
});

test('buildReactDoctorCommand accepts an explicit debt audit baseline', () => {
  const command = buildReactDoctorCommand({
    repoRoot: '/repo',
    diffBase: 'origin/main',
    scanMode: 'diff',
  });

  assert.deepEqual(command.args.slice(7, 11), ['--diff', 'origin/main', '--json', '--no-score']);
});

test('resolveReactDoctorDiffBase requires an explicit base or pull request base SHA', () => {
  assert.throws(
    () => resolveReactDoctorDiffBase({ env: {} }),
    /set REACT_DOCTOR_DIFF_BASE or GITHUB_BASE_SHA/u,
  );
  assert.equal(
    resolveReactDoctorDiffBase({ env: { GITHUB_BASE_SHA: 'base-sha' } }),
    'base-sha',
  );
});

test('runReactDoctorGate binds candidate, changed files, and diagnostics to the artifact', () => {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'oneflowbase-react-doctor-'));
  fs.mkdirSync(path.join(repoRoot, 'web', 'app'), { recursive: true });
  fs.writeFileSync(
    path.join(repoRoot, 'web', 'app', 'doctor.config.json'),
    JSON.stringify({ ignore: { overrides: [] } }),
  );
  assert.equal(resolveReactDoctorDiffBase({
    env: { REACT_DOCTOR_DIFF_BASE: 'base-sha' },
  }), 'base-sha');
  const doctorOutput = {
    mode: 'diff',
    summary: { totalDiagnosticCount: 2 },
    diagnostics: ['a', 'b'].map((name) => ({
      filePath: `src/features/${name}.tsx`, plugin: 'react-doctor', rule: 'no-event-handler', line: 1,
    })),
  };
  const reviewDir = path.join(repoRoot, 'scripts/node/react-doctor-gate');
  fs.mkdirSync(reviewDir, { recursive: true });
  const source = 'export const value = 1;\n';
  fs.mkdirSync(path.join(repoRoot, 'web/app/src/features'), { recursive: true });
  for (const name of ['a', 'b']) fs.writeFileSync(path.join(repoRoot, `web/app/src/features/${name}.tsx`), source);
  fs.writeFileSync(path.join(reviewDir, 'reviews.json'), JSON.stringify({
    schemaVersion: 1, toolPackage: 'react-doctor@0.2.16',
    reviews: doctorOutput.diagnostics.map(({ filePath }) => ({
      file: `web/app/${filePath}`, rule: 'react-doctor/no-event-handler',
      sourceSha256: sourceDigest(source), reason: 'External subscription cleanup is not a DOM interaction handler.',
      evidence: [{ file: `web/app/${filePath}`, sha256: sourceDigest(source) }],
    })),
  }));
  const calls = [];
  let stdout = '';

  const status = runReactDoctorGate({
    repoRoot,
    env: {
      PATH: process.env.PATH,
      REACT_DOCTOR_SCAN_MODE: 'diff',
      REACT_DOCTOR_DIFF_BASE: 'base-sha',
      REACT_DOCTOR_CANDIDATE_SHA: 'candidate-sha',
    },
    spawnSyncImpl(command, args, options) {
      calls.push({ command, args, options });
      if (command === 'git' && args[0] === 'rev-parse') {
        return {
          status: 0,
          stdout: args.at(-1) === 'base-sha^{commit}' ? 'base-sha\n' : 'candidate-sha\n',
          stderr: '',
        };
      }
      if (command === 'git' && args[0] === 'diff') {
        return {
          status: 0,
          stdout: 'web/app/src/features/a.tsx\0web/app/src/features/b.tsx\0',
          stderr: '',
        };
      }
      return {
        status: 0,
        stdout: JSON.stringify(doctorOutput),
        stderr: '',
      };
    },
    writeStdout(text) {
      stdout += text;
    },
    writeStderr() {},
  });

  assert.equal(status, 0);
  assert.equal(stdout, JSON.stringify(doctorOutput));
  assert.equal(calls.length, 5);
  assert.equal(calls.at(-1).command, 'npm');
  assert.deepEqual(calls.at(-1).args, [
    'exec',
    '--yes',
    '--package',
    'react-doctor@0.2.16',
    '--',
    'react-doctor',
    'web/app',
    '--diff',
    'base-sha',
    '--json',
    '--no-score',
    '--fail-on',
    'none',
    '--verbose',
    '--no-color',
  ]);
  assert.equal(calls.at(-1).options.cwd, repoRoot);

  const outputDir = path.join(repoRoot, 'tmp', 'test-governance');
  assert.equal(
    fs.readFileSync(path.join(outputDir, 'react-doctor.log'), 'utf8'),
    JSON.stringify(doctorOutput),
  );
  assert.match(
    fs.readFileSync(path.join(outputDir, 'react-doctor.md'), 'utf8'),
    /Status: passed/u,
  );

  const report = JSON.parse(fs.readFileSync(path.join(outputDir, 'react-doctor.json'), 'utf8'));
  assert.equal(report.status, 'passed');
  assert.equal(report.exitCode, 0);
  assert.equal(report.toolExitCode, 0);
  assert.equal(report.diagnosticReview.status, 'reviewed');
  assert.equal(report.diagnosticReview.reviewed, 2);
  assert.deepEqual(report.diagnosticReview.findings, []);
  assert.equal(report.baseSha, 'base-sha');
  assert.equal(report.candidateSha, 'candidate-sha');
  assert.deepEqual(report.changedFiles, [
    'web/app/src/features/a.tsx',
    'web/app/src/features/b.tsx',
  ]);
  assert.equal(report.changedFileCount, 2);
  assert.equal(report.unsuppressedDiagnostics, 2);
  assert.equal(report.suppressedDiagnostics, null);
  assert.equal(report.configuredSuppressionEntries, 0);
  assert.equal(report.baseSource, 'explicit-base-input');
  assert.equal(report.candidateSource, 'checked-out-candidate');
  assert.equal(report.command, 'npm exec --yes --package react-doctor@0.2.16 -- react-doctor web/app --diff base-sha --json --no-score --fail-on none --verbose --no-color');
  assert.equal(report.logPath, 'tmp/test-governance/react-doctor.log');
});

test('suppressed diagnostics remain unknown when React Doctor does not report them', () => {
  assert.equal(resolveSuppressedDiagnostics({ summary: { totalDiagnosticCount: 2 } }), null);
  assert.equal(
    resolveSuppressedDiagnostics({
      summary: { totalDiagnosticCount: 2, suppressedDiagnosticCount: 1 },
    }),
    1,
  );
});

test('diff defers only unchanged sibling targets, retaining real changes and an ambiguous target', (t) => {
  const { scopeDiff } = require('../anchors/diff.js');
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'doctor-diff-'));
  t.after(() => fs.rmSync(repoRoot, {recursive:true, force:true}));
  const file = 'web/app/src/a.ts';
  fs.mkdirSync(path.dirname(path.join(repoRoot,file)),{recursive:true});
  const old = 'function stale(){return 1;}\nfunction changed(){return 1;}';
  fs.writeFileSync(path.join(repoRoot,file), `// comment\n${old.replace('changed(){return 1','changed(){return 2')}`);
  const issue = (line) => ({file,line,rule:'react-doctor/no-event-handler',reason:'diagnostic has no explicit source and contract review'});
  const review = {status:'requires-review', findings:[issue(2),issue(3),issue(42)]};
  scopeDiff({review,repoRoot,range:{baseSha:'base',changedFiles:[file]},spawnSyncImpl:()=>({status:0,stdout:old})});
  assert.deepEqual(review.findings,[issue(3),issue(42)]);
  assert.deepEqual(review.unchangedFindings,[issue(2)]);
});
