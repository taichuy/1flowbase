const fs = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { targetAt, witnesses, containsWitnesses } = require('./anchors/fingerprints.js');
const { parseUnit, withSourceUnitCache } = require('./source-unit.js');
const { createEffectSemanticCorrections } = require('./semantic-corrections/effect-semantics.js');
const { createAsyncSemanticCorrections } = require('./semantic-corrections/async-semantics.js');
const { createRenderSemanticCorrections } = require('./semantic-corrections/render-semantics.js');
const { createQueryInvalidationSemanticCorrections } = require('./semantic-corrections/query-invalidation-semantics.js');
const { createCompositionSemanticCorrections } = require('./semantic-corrections/composition-semantics.js');
const { createResourceSemanticCorrections } = require('./semantic-corrections/resource-semantics.js');
const { createHistoryObservationSemanticCorrections } = require('./semantic-corrections/history-observation-semantics.js');
const { createNativeContentSemanticCorrections } = require('./semantic-corrections/native-content-semantics.js');
const { createDraftRenderSemanticCorrections } = require('./semantic-corrections/draft-render-semantics.js');
const { createMarkerSemanticCorrections } = require('./semantic-corrections/marker-semantics.js');

const REVIEW_FILE = 'scripts/node/react-doctor-gate/reviews.json';

function sourceDigest(content) {
  return createHash('sha256').update(content).digest('hex');
}

function upstreamSemanticCorrection(diagnostic, toolPackage, inspectEffect, inspectAsync, inspectRender, inspectQuery, inspectComposition, inspectResource, inspectHistory, inspectNativeContent, inspectDraft, inspectMarker) {
  if (toolPackage !== 'react-doctor@0.2.16') return null;
  if (diagnostic.plugin !== 'react-doctor') return null;
  // React documents useContext as a current supported Hook, not a deprecated API.
  // https://react.dev/reference/react/useContext
  if (diagnostic.rule === 'no-react19-deprecated-apis'
      && diagnostic.message?.startsWith('useContext is replaced by `use()` in React 19')) {
    return 'React 19 still supports useContext; use() is an additional API, so this deprecation claim is false.';
  }
  // An address has implicit role=group, but the converse is not true: address
  // adds contact-information meaning which a generic group does not carry.
  // https://html.spec.whatwg.org/multipage/sections.html#the-address-element
  if (diagnostic.rule === 'prefer-tag-over-role'
      && diagnostic.message === 'Screen reader users get more reliable semantics from `<address>` than `role="group"`, so use `<address>` instead.') {
    return 'A generic ARIA group does not imply contact information; address is not a semantically equivalent replacement.';
  }
  return inspectEffect(diagnostic, toolPackage) ?? inspectAsync(diagnostic, toolPackage)
    ?? inspectRender(diagnostic, toolPackage) ?? inspectQuery(diagnostic, toolPackage)
    ?? inspectComposition(diagnostic, toolPackage) ?? inspectResource(diagnostic, toolPackage)
    ?? inspectHistory(diagnostic, toolPackage) ?? inspectNativeContent(diagnostic, toolPackage)
    ?? inspectDraft(diagnostic, toolPackage) ?? inspectMarker(diagnostic, toolPackage);
}

// Review data is grouped by source owner; missing/ambiguous groups fail closed.
function loadReviews(repoRoot, toolPackage) {
  try {
    const manifest = JSON.parse(fs.readFileSync(path.join(repoRoot, REVIEW_FILE), 'utf8'));
    if (manifest.toolPackage !== toolPackage) return [];
    if (manifest.schemaVersion === 1) return Array.isArray(manifest.reviews) ? manifest.reviews : [];
    if (manifest.schemaVersion !== 2 || !Array.isArray(manifest.reviewFiles)
        || new Set(manifest.reviewFiles).size !== manifest.reviewFiles.length) return [];
    return manifest.reviewFiles.flatMap((file) => {
      if (typeof file !== 'string' || path.posix.normalize(file) !== file
          || !file.startsWith('scripts/node/react-doctor-gate/reviews/') || !file.endsWith('.json')) {
        throw new Error('invalid review group path');
      }
      const group = JSON.parse(fs.readFileSync(path.join(repoRoot, file), 'utf8'));
      if (group.toolPackage !== toolPackage || !Array.isArray(group.reviews)) throw new Error('invalid review group');
      if (group.evidenceSets !== undefined && !Array.isArray(group.evidenceSets)) {
        throw new Error('invalid shared evidence inventory');
      }
      return group.reviews.map((review) => {
        if (review.evidenceSet === undefined) return review;
        if (review.evidence !== undefined || !Number.isInteger(review.evidenceSet)
            || review.evidenceSet < 0 || !Array.isArray(group.evidenceSets?.[review.evidenceSet])) {
          throw new Error('invalid or ambiguous shared evidence reference');
        }
        const { evidenceSet, ...resolved } = review;
        return { ...resolved, evidence: group.evidenceSets[evidenceSet] };
      });
    });
  } catch {
    return [];
  }
}

// Keep every upstream diagnostic. A source-bound counterexample is review evidence,
// never an instruction to hide the rule or ignore future changes in that file.
function evaluateDiagnosticReviews(input) {
  return withSourceUnitCache(input.repoRoot, () => reviewInventory(input));
}

function reviewInventory({ repoRoot, doctorReport, toolPackage }) {
  const diagnostics = doctorReport?.diagnostics;
  if (!Array.isArray(diagnostics)
      || doctorReport?.summary?.totalDiagnosticCount !== diagnostics.length
      || doctorReport.error) {
    return { status: 'invalid-output', reviewed: 0, findings: [{ reason: 'Doctor must return a complete diagnostic inventory and matching total' }] };
  }
  if (doctorReport.summary.suppressedDiagnosticCount > 0) {
    return { status: 'suppressed-output', reviewed: 0, findings: [{ reason: 'Doctor reports suppressed diagnostics; raw inventory is incomplete for acceptance' }] };
  }
  const reviews = loadReviews(repoRoot, toolPackage);
  const byKey = new Map();
  for (const review of reviews) {
    const key = `${review.file}\0${review.rule}`;
    if (!byKey.has(key)) byKey.set(key, []);
    byKey.get(key).push(review);
  }
  const findings = [];
  const upstreamCorrections = [];
  const inspectEffect = createEffectSemanticCorrections(repoRoot);
  const inspectAsync = createAsyncSemanticCorrections(repoRoot);
  const inspectRender = createRenderSemanticCorrections(repoRoot);
  const inspectQuery = createQueryInvalidationSemanticCorrections(repoRoot);
  const inspectComposition = createCompositionSemanticCorrections(repoRoot);
  const inspectResource = createResourceSemanticCorrections(repoRoot);
  const inspectHistory = createHistoryObservationSemanticCorrections(repoRoot);
  const inspectNativeContent = createNativeContentSemanticCorrections(repoRoot);
  const inspectDraft = createDraftRenderSemanticCorrections(repoRoot);
  const inspectMarker = createMarkerSemanticCorrections(repoRoot);
  const digests = new Map();
  const digestFile = (file) => {
    if (!digests.has(file)) {
      try {
        const real = fs.realpathSync(path.join(repoRoot, file));
        digests.set(file, real.startsWith(`${fs.realpathSync(repoRoot)}${path.sep}`) ? sourceDigest(fs.readFileSync(real)) : null);
      }
      catch { digests.set(file, null); }
    }
    return digests.get(file);
  };
  const evidenceCache = new Map();
  const safeUnit = (file) => { try { return parseUnit(repoRoot, file); } catch { return null; } };
  const evidenceMismatch = (entry, index) => {
    if (!entry || typeof entry.file !== 'string' || typeof entry.sha256 !== 'string'
      || path.posix.normalize(entry.file) !== entry.file || entry.file.startsWith('../') || path.isAbsolute(entry.file)) {
      return { kind: 'invalid-evidence', index };
    }
    if (entry.witnesses === undefined) {
      const actual = digestFile(entry.file);
      return actual === entry.sha256 ? null : { kind: 'evidence', file: entry.file, expected: entry.sha256, actual };
    }
    if (!evidenceCache.has(entry.file)) evidenceCache.set(entry.file, witnesses(safeUnit(entry.file)));
    const actual = evidenceCache.get(entry.file);
    return containsWitnesses(actual, entry.witnesses) ? null
      : { kind: 'witnesses', file: entry.file, expected: entry.witnesses, actual };
  };
  for (const diagnostic of diagnostics) {
    if (!diagnostic || typeof diagnostic.filePath !== 'string'
        || typeof diagnostic.plugin !== 'string' || typeof diagnostic.rule !== 'string') {
      findings.push({ reason: 'diagnostic is missing its source or rule identity' });
      continue;
    }
    const file = path.posix.normalize(`web/app/${diagnostic.filePath}`);
    const rule = `${diagnostic.plugin}/${diagnostic.rule}`;
    const candidates = byKey.get(`${file}\0${rule}`) || [];
    const validSource = file.startsWith('web/app/') && !diagnostic.filePath.startsWith('/')
      && !diagnostic.filePath.includes('\\');
    const correction = validSource ? upstreamSemanticCorrection(diagnostic, toolPackage,
      inspectEffect, inspectAsync, inspectRender, inspectQuery, inspectComposition,
      inspectResource, inspectHistory, inspectNativeContent, inspectDraft, inspectMarker) : null;
    const anchor = validSource && !correction && candidates.some((r) => Array.isArray(r.targets))
      ? targetAt(safeUnit(file), rule, diagnostic.line, diagnostic.column)?.fingerprint : null;
    const matches = candidates.length <= 1 ? candidates : candidates.filter((r) =>
      Array.isArray(r.targets) && typeof anchor === 'string' && r.targets.includes(anchor));
    const review = matches.length === 1 && (candidates.length === 1 || candidates.every((r) => Array.isArray(r.targets))) ? matches[0] : null;
    let reason;
    let mismatches;
    if (!validSource) {
      reason = 'diagnostic path is outside the reviewed application source boundary';
    } else if (correction) {
      upstreamCorrections.push({ diagnostic, ...(typeof correction === 'string' ? { reason: correction } : correction) });
    } else if (!review || typeof review.reason !== 'string' || !review.reason.trim() || !Array.isArray(review.evidence) || review.evidence.length === 0) {
      reason = 'diagnostic has no explicit source and contract review';
    } else {
      const anchored = review.targets !== undefined;
      const expected = anchored ? review.targets : review.sourceSha256;
      const actual = anchored ? anchor : digestFile(file);
      const sourceMatches = anchored
        ? Array.isArray(expected) && typeof actual === 'string' && expected.includes(actual)
        : actual === expected;
      mismatches = review.evidence.map(evidenceMismatch).filter(Boolean);
      if (!sourceMatches) {
        mismatches.unshift({ kind: anchored ? 'target' : 'source', file, expected, actual });
        reason = 'source changed after review; reassess the counterexample or repair';
      } else if (mismatches.length) {
        reason = 'review evidence changed, disappeared, or references an invalid repository file';
      }
    }
    if (reason) findings.push({ file, rule, line: diagnostic.line, ...(diagnostic.column && { column: diagnostic.column }),
      reason, ...(mismatches && { mismatches }) });
  }
  return {
    status: findings.length ? 'requires-review' : 'reviewed',
    reviewed: diagnostics.length - findings.length,
    findings,
    ...(upstreamCorrections.length ? { upstreamCorrections } : {}),
  };
}

module.exports = { REVIEW_FILE, sourceDigest, evaluateDiagnosticReviews };
