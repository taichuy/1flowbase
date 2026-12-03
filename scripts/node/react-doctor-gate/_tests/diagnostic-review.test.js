const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { REVIEW_FILE, sourceDigest, evaluateDiagnosticReviews } = require('../diagnostic-review.js');

function fixture(t) {
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'doctor-source-review-'));
  t.after(() => fs.rmSync(repoRoot, { recursive: true, force: true }));
  const file = 'web/app/src/owner.tsx';
  const source = 'export const renderBody = () => null;\n';
  fs.mkdirSync(path.dirname(path.join(repoRoot, file)), { recursive: true });
  fs.writeFileSync(path.join(repoRoot, file), source);
  const review = {
    file, rule: 'react-doctor/no-render-in-render', sourceSha256: sourceDigest(source),
    reason: 'This is a plain function returning elements; element type and key identity remain stable.',
    evidence: [{ file, sha256: sourceDigest(source) }],
  };
  const manifest = { schemaVersion: 1, toolPackage: 'react-doctor@0.2.16', reviews: [review] };
  const writeManifest = () => {
    fs.mkdirSync(path.dirname(path.join(repoRoot, REVIEW_FILE)), { recursive: true });
    fs.writeFileSync(path.join(repoRoot, REVIEW_FILE), JSON.stringify(manifest));
  };
  writeManifest();
  const diagnostic = { filePath: 'src/owner.tsx', plugin: 'react-doctor', rule: 'no-render-in-render', line: 1 };
  const doctorReport = { diagnostics: [diagnostic], summary: { totalDiagnosticCount: 1 }, error: null };
  const evaluate = () => evaluateDiagnosticReviews({ repoRoot, doctorReport, toolPackage: 'react-doctor@0.2.16' });
  return { repoRoot, file, manifest, writeManifest, doctorReport, diagnostic, evaluate };
}

test('source review preserves diagnostics while accepting a current explicit counterexample', (t) => {
  const f = fixture(t);
  assert.deepEqual(f.evaluate(), { status: 'reviewed', reviewed: 1, findings: [] });
  assert.equal(f.doctorReport.diagnostics.length, 1);
});

test('a source change invalidates the review even when rule and location remain unchanged', (t) => {
  const f = fixture(t);
  fs.appendFileSync(path.join(f.repoRoot, f.file), 'export const NestedComponent = () => null;\n');
  assert.equal(f.evaluate().status, 'requires-review');
  assert.match(f.evaluate().findings[0].reason, /source changed/u);
});

test('source drift reports every stale contract witness in the same failed review', (t) => {
  const f = fixture(t);
  const review = f.manifest.reviews[0];
  const changed = 'web/app/src/changed.test.tsx';
  const missing = 'web/app/src/deleted.test.tsx';
  const oldProof = sourceDigest('old witness');
  const source = 'export const newOwner = () => null;\n';
  fs.writeFileSync(path.join(f.repoRoot, f.file), source);
  fs.writeFileSync(path.join(f.repoRoot, changed), 'new witness');
  review.evidence = [
    { file: changed, sha256: oldProof },
    { file: missing, sha256: oldProof },
    { file: '../outside.txt', sha256: oldProof },
  ];
  f.writeManifest();
  const result = f.evaluate();
  assert.equal(result.status, 'requires-review');
  assert.equal(result.reviewed, 0);
  assert.match(result.findings[0].reason, /source changed/u);
  assert.deepEqual(result.findings[0].mismatches, [
    { kind: 'source', file: f.file, expected: review.sourceSha256, actual: sourceDigest(source) },
    { kind: 'evidence', file: changed, expected: oldProof, actual: sourceDigest('new witness') },
    { kind: 'evidence', file: missing, expected: oldProof, actual: null },
    { kind: 'invalid-evidence', index: 2 },
  ]);
  assert.deepEqual(f.doctorReport.diagnostics, [f.diagnostic]);
});

test('a new rule in an unchanged file is not authorized by another reviewed rule', (t) => {
  const f = fixture(t);
  f.diagnostic.rule = 'no-adjust-state-on-prop-change';
  assert.equal(f.evaluate().reviewed, 0);
  assert.match(f.evaluate().findings[0].reason, /no explicit/u);
});

test('incomplete output cannot turn a green child exit into accepted evidence', (t) => {
  const f = fixture(t);
  f.doctorReport.summary.totalDiagnosticCount = 2;
  assert.equal(f.evaluate().status, 'invalid-output');
  delete f.doctorReport.diagnostics;
  assert.equal(f.evaluate().status, 'invalid-output');
});

test('tool-reported suppression cannot be accepted as a complete inventory', (t) => {
  const f = fixture(t);
  f.doctorReport.summary.suppressedDiagnosticCount = 1;
  assert.equal(f.evaluate().status, 'suppressed-output');
});

test('review records require extant evidence, a pinned tool, and an unambiguous identity', (t) => {
  const f = fixture(t);
  f.manifest.reviews[0].evidence = [{ file: 'web/app/src/deleted.tsx', sha256: 'missing' }];
  f.writeManifest();
  assert.match(f.evaluate().findings[0].reason, /disappeared|invalid/u);
  f.manifest.reviews[0].evidence = [{ file: f.file, sha256: sourceDigest(fs.readFileSync(path.join(f.repoRoot, f.file))) }];
  f.manifest.toolPackage = 'react-doctor@future';
  f.writeManifest();
  assert.match(f.evaluate().findings[0].reason, /no explicit/u);
  f.manifest.toolPackage = 'react-doctor@0.2.16';
  f.manifest.reviews.push(f.manifest.reviews[0]);
  f.writeManifest();
  assert.match(f.evaluate().findings[0].reason, /no explicit/u);
});


test('changing a contract fixture invalidates evidence for unchanged component code', (t) => {
  const f = fixture(t);
  const proof = 'web/app/src/owner.test.tsx';
  const original = 'test("preserves element identity", verifyIdentity);\n';
  fs.writeFileSync(path.join(f.repoRoot, proof), original);
  f.manifest.reviews[0].evidence = [{ file: proof, sha256: sourceDigest(original) }];
  f.writeManifest();
  assert.equal(f.evaluate().status, 'reviewed');
  fs.writeFileSync(path.join(f.repoRoot, proof), 'test("only renders", verifyRender);\n');
  assert.equal(f.evaluate().status, 'requires-review');
  assert.match(f.evaluate().findings[0].reason, /evidence changed/u);
});


test('owner-grouped reviews reject missing, duplicated and escaping inventories', (t) => {
  const f = fixture(t);
  const file = 'scripts/node/react-doctor-gate/reviews/owner.json';
  fs.mkdirSync(path.dirname(path.join(f.repoRoot, file)), { recursive: true });
  fs.writeFileSync(path.join(f.repoRoot, file), JSON.stringify({ toolPackage: f.manifest.toolPackage, reviews: f.manifest.reviews }));
  f.manifest.schemaVersion = 2;
  delete f.manifest.reviews;
  f.manifest.reviewFiles = [file];
  f.writeManifest();
  assert.equal(f.evaluate().status, 'reviewed');
  f.manifest.reviewFiles.push(file);
  f.writeManifest();
  assert.equal(f.evaluate().status, 'requires-review');
  f.manifest.reviewFiles = [file, 'scripts/node/react-doctor-gate/reviews/missing.json'];
  f.writeManifest();
  assert.equal(f.evaluate().status, 'requires-review');
  f.manifest.reviewFiles = ['scripts/node/react-doctor-gate/reviews/../reviews/owner.json'];
  f.writeManifest();
  assert.equal(f.evaluate().status, 'requires-review');
});

test('full scans can review build contracts while rejecting paths outside the application', (t) => {
  const f = fixture(t);
  const buildFile = 'web/app/build/owner.ts';
  fs.mkdirSync(path.dirname(path.join(f.repoRoot, buildFile)), { recursive: true });
  fs.copyFileSync(path.join(f.repoRoot, f.file), path.join(f.repoRoot, buildFile));
  f.manifest.reviews[0].file = buildFile;
  f.diagnostic.filePath = 'build/owner.ts';
  f.writeManifest();
  assert.equal(f.evaluate().status, 'reviewed');
  f.diagnostic.filePath = '../../scripts/owner.ts';
  assert.equal(f.evaluate().status, 'requires-review');
  assert.match(f.evaluate().findings[0].reason, /outside/u);
});

function sharedFixture(t) {
  const f = fixture(t);
  const review = f.manifest.reviews[0];
  const proof = 'web/app/src/owner.test.tsx';
  fs.writeFileSync(path.join(f.repoRoot, proof), 'verifyStableElementIdentity();\n');
  const { evidence: _evidence, ...identity } = review;
  const group = {
    toolPackage: f.manifest.toolPackage,
    evidenceSets: [[{ file: proof, sha256: sourceDigest(fs.readFileSync(path.join(f.repoRoot, proof))) }]],
    reviews: [
      { ...identity, evidenceSet: 0 },
      { ...identity, rule: 'react-doctor/no-multi-comp', evidenceSet: 0 },
    ],
  };
  f.doctorReport.diagnostics.push({ ...f.diagnostic, rule: 'no-multi-comp' });
  f.doctorReport.summary.totalDiagnosticCount = 2;
  const groupFile = 'scripts/node/react-doctor-gate/reviews/owner.json';
  fs.mkdirSync(path.dirname(path.join(f.repoRoot, groupFile)), { recursive: true });
  const writeGroup = () => fs.writeFileSync(path.join(f.repoRoot, groupFile), JSON.stringify(group));
  f.manifest.schemaVersion = 2;
  delete f.manifest.reviews;
  f.manifest.reviewFiles = [groupFile];
  f.writeManifest();
  writeGroup();
  return { ...f, group, proof, writeGroup };
}

test('shared evidence preserves each review and invalidates all dependent reviews on proof changes', (t) => {
  const f = sharedFixture(t);
  assert.deepEqual(f.evaluate(), { status: 'reviewed', reviewed: 2, findings: [] });
  fs.appendFileSync(path.join(f.repoRoot, f.proof), 'changedContract();\n');
  const result = f.evaluate();
  assert.equal(result.reviewed, 0);
  assert.equal(result.findings.length, 2);
  assert.ok(result.findings.every((finding) => /evidence changed/u.test(finding.reason)));
});

test('missing, malformed, out-of-range or ambiguous shared proof references cannot authorize diagnostics', (t) => {
  const f = sharedFixture(t);
  const original = structuredClone(f.group);
  const mutations = [
    (group) => { delete group.evidenceSets; },
    (group) => { group.evidenceSets = {}; },
    (group) => { group.evidenceSets[0] = {}; },
    (group) => { group.evidenceSets[0] = []; },
    ...[-1, 1, 0.5, '0'].map((index) => (group) => { group.reviews[0].evidenceSet = index; }),
    (group) => { group.reviews[0].evidence = group.evidenceSets[0]; },
    (group) => { group.evidenceSets[0][0].sha256 = 'stale'; },
    (group) => { group.evidenceSets[0][0].file = '../outside.test.tsx'; },
  ];
  for (const mutate of mutations) {
    Object.assign(f.group, structuredClone(original));
    mutate(f.group);
    f.writeGroup();
    assert.equal(f.evaluate().status, 'requires-review');
    assert.ok(f.evaluate().reviewed < 2);
  }
});

test('direct and shared evidence coexist without changing legacy review semantics', (t) => {
  const f = sharedFixture(t);
  f.group.reviews[1].evidence = structuredClone(f.group.evidenceSets[0]);
  delete f.group.reviews[1].evidenceSet;
  f.writeGroup();
  assert.deepEqual(f.evaluate(), { status: 'reviewed', reviewed: 2, findings: [] });
});

test('upstream API and HTML semantics mistakes remain visible without requiring source exceptions', (t) => {
  const f = fixture(t);
  f.manifest.reviews = [];
  f.writeManifest();
  const cases = [
    ['no-react19-deprecated-apis', 'useContext is replaced by `use()` in React 19, which reads context inside ifs & loops too, so switch to `import { use } from \'react\'`.'],
    ['prefer-tag-over-role', 'Screen reader users get more reliable semantics from `<address>` than `role="group"`, so use `<address>` instead.'],
  ];
  for (const [rule, message] of cases) {
    Object.assign(f.diagnostic, { rule, message });
    const result = f.evaluate();
    assert.equal(result.status, 'reviewed');
    assert.equal(result.upstreamCorrections.length, 1);
    assert.deepEqual(result.upstreamCorrections[0].diagnostic, f.diagnostic);
    assert.equal(f.doctorReport.diagnostics.length, 1, 'raw diagnostic must remain intact');
    assert.deepEqual(f.manifest.reviews, [], 'no file or rule review exception is introduced');
  }
});

test('semantic corrections cannot authorize genuine or unknown diagnostics, tools or invalid paths', (t) => {
  const f = fixture(t);
  f.manifest.reviews = [];
  f.writeManifest();
  for (const [rule, message] of [
    ['no-react19-deprecated-apis', 'forwardRef is dead weight in React 19, since ref is a normal prop now'],
    ['no-react19-deprecated-apis', 'ReactDOM.render is removed in React 19'],
    ['no-react19-deprecated-apis', 'useContext has an unknown problem'],
    ['prefer-tag-over-role', 'Screen reader users get more reliable semantics from `<button>` than `role="button"`, so use `<button>` instead.'],
    ['no-event-handler', 'useContext is replaced by `use()` in React 19'],
  ]) {
    Object.assign(f.diagnostic, { rule, message });
    assert.equal(f.evaluate().status, 'requires-review');
  }
  Object.assign(f.diagnostic, { rule: 'no-react19-deprecated-apis', message: 'useContext is replaced by `use()` in React 19' });
  assert.equal(evaluateDiagnosticReviews({ repoRoot: f.repoRoot, doctorReport: f.doctorReport, toolPackage: 'react-doctor@future' }).status, 'requires-review');
  f.diagnostic.filePath = '../../outside.tsx';
  assert.equal(f.evaluate().status, 'requires-review');
});

test('a semantic review shares parsed source only within one inventory', (t) => {
  const f = fixture(t);
  const { parseUnit, withSourceUnitCache } = require('../source-unit.js');
  const absolute = path.join(f.repoRoot, f.file);
  const first = withSourceUnitCache(f.repoRoot, () => {
    const unit = parseUnit(f.repoRoot, f.file);
    assert.ok(unit);
    assert.equal(parseUnit(f.repoRoot, f.file), unit);
    return unit;
  });
  fs.writeFileSync(absolute, 'export const changed = 42;\n');
  withSourceUnitCache(f.repoRoot, () => {
    const unit = parseUnit(f.repoRoot, f.file);
    assert.notEqual(unit, first);
    assert.match(unit.source, /changed/u);
    assert.equal(parseUnit(f.repoRoot, f.file), unit);
  });
  assert.throws(() => withSourceUnitCache(f.repoRoot, () => { throw new Error('interrupted'); }), /interrupted/u);
  assert.notEqual(parseUnit(f.repoRoot, f.file), parseUnit(f.repoRoot, f.file));
});

test('historical target and witness survive sibling edits, not body/assertion replacement', (t) => {
  const { targetAt, witnesses } = require('../anchors/fingerprints.js');
  const { parseText } = require('../source-unit.js');
  const f = fixture(t);
  const proof = 'web/app/src/contract.test.ts';
  const source = 'export function Owner() { return 1; }';
  const testCase = 'test("contract", () => expect(1).toBe(1));';
  const review = f.manifest.reviews[0];
  review.targets = [targetAt(parseText(f.file, source), review.rule, 1).fingerprint];
  review.evidence = [{ file: proof, sha256: sourceDigest(testCase), witnesses: witnesses(parseText(proof, testCase)) }];
  f.writeManifest();
  f.diagnostic.line = 3;
  fs.writeFileSync(path.join(f.repoRoot, f.file), `import 'other';\n// before\n${source}\nfunction sibling() {}`);
  fs.writeFileSync(path.join(f.repoRoot, proof), `${testCase}\ntest('other', another);`);
  assert.equal(f.evaluate().status, 'reviewed');
  fs.writeFileSync(path.join(f.repoRoot, proof), testCase.replace('toBe(1)', 'toBe(2)'));
  assert.match(f.evaluate().findings[0].reason, /evidence changed/);
  fs.writeFileSync(path.join(f.repoRoot, f.file), '\n\n' + source.replace('return 1', 'return 2'));
  const finding = f.evaluate().findings[0];
  assert.match(finding.reason, /source changed/);
  assert.deepEqual(finding.mismatches.map(({kind, file, expected}) => ({kind, file, expected})), [
    { kind: 'target', file: f.file, expected: review.targets },
    { kind: 'witnesses', file: proof, expected: review.evidence[0].witnesses },
  ]);
});

test('explicit nested witness does not absorb siblings; original title, setup, imported helper and assertion remain bound', () => {
  const { witnesses, containsWitnesses } = require('../anchors/fingerprints.js');
  const { parseText } = require('../source-unit.js');
  const proof = `import {same} from './assert'; const check = () => same(1); describe('suite', () => {
    beforeEach(setup); it('original', () => check()); it('neighbor', () => other()); });`;
  const blocks = (s) => witnesses(parseText('x.test.ts', s));
  const [selected] = blocks(proof).filter((h) => !blocks(proof.replace('original', 'renamed')).includes(h));
  assert.ok(selected);
  for (const changed of [proof.replace('other()', 'different()'), proof.replace('it(\'neighbor\'', 'it("inserted", noop); it(\'neighbor\'')]) {
    assert.ok(containsWitnesses(blocks(changed), [selected]));
  }
  for (const changed of [proof.replace('original','renamed'), proof.replace('setup','weakerSetup'), proof.replace('same(1)','same(2)'),
    proof.replace('./assert','./noop'), proof.replace('() => check()', '() => false'), proof.replace("it('original', () => check());", '')]) {
    assert.equal(containsWitnesses(blocks(changed), [selected]), false);
  }
});

test('module shape ignores implementation detail; component and export set changes invalidate it', () => {
  const { targetAt } = require('../anchors/fingerprints.js');
  const { parseText } = require('../source-unit.js');
  const src = 'export function A(){return <p/>} function B(){return <A/>}';
  for (const rule of ['no-multi-comp', 'only-export-components']) {
    const digest = (s) => targetAt(parseText('sample.tsx', s), `react-doctor/${rule}`, 1).fingerprint;
    assert.equal(digest(src), digest(`/* note */\n${src.replace('<p/>', '<p>changed</p>')}\nfunction helper() {}`));
    assert.notEqual(digest(src), digest(src.replace('function B','function C')));
    assert.notEqual(digest(src), digest(src + ' function C(){return <A/>}'));
    if (rule === 'only-export-components') assert.notEqual(digest(src), digest(src + ' export const x = 3;'));
  }
});

test('migration uses exact Git blob bytes, not a changed target at the current location', (t) => {
  const { execFileSync } = require('node:child_process');
  const { approvedBytes, migrate } = require('../anchors/migrate.js');
  const f = fixture(t);
  const original = 'export function Owner(){return 1;}\n';
  const proof = 'web/app/src/owner.test.ts';
  const oldTest = 'test("original", () => check(1));';
  const write = (file, content) => fs.writeFileSync(path.join(f.repoRoot,file), content);
  write(f.file, original); write(proof,oldTest);
  const git = (...args) => execFileSync('git',args,{cwd:f.repoRoot,stdio:'ignore'});
  git('init','-q'); git('add','.'); git('-c','user.name=test','-c','user.email=t@test','commit','-qm','old');
  const reviewPath = 'scripts/node/react-doctor-gate/reviews/test.json';
  fs.mkdirSync(path.join(f.repoRoot,path.dirname(reviewPath)),{recursive:true});
  const group = {toolPackage:f.manifest.toolPackage,reviews:[{...f.manifest.reviews[0],sourceSha256:sourceDigest(original),evidence:[{file:proof,sha256:sourceDigest(oldTest)}]}]};
  write(REVIEW_FILE, JSON.stringify({schemaVersion:2,toolPackage:group.toolPackage,reviewFiles:[reviewPath]}));
  write(reviewPath,JSON.stringify(group));
  write(f.file, original.replace('return 1','return 2')); write(proof,oldTest.replace('check(1)','check(2)'));
  f.doctorReport.mode='full'; f.doctorReport.version='0.2.16';
  migrate(f.repoRoot,f.doctorReport);
  assert.match(f.evaluate().findings[0].reason,/source changed/);
  assert.equal(approvedBytes(f.repoRoot,proof,'0'.repeat(64)),null);
  write(f.file,original+'function other(){}');
  assert.match(f.evaluate().findings[0].reason,/evidence changed/);
  write(proof,oldTest+'\ntest("new", another);');
  assert.equal(f.evaluate().status,'reviewed');
});
