const { parseText, parseUnit } = require('../source-unit.js');
const { targetAt, historicalTarget, jsFile } = require('./fingerprints.js');

// Keep the complete upstream inventory in the receipt. Only nonblocking debt is
// split out; malformed reports, suppressions and unresolved selectors still fail.
function scopeDiff({ review, range, repoRoot, env, spawnSyncImpl }) {
  if (review.status !== 'requires-review') return;
  const changed = new Set(range.changedFiles);
  const units = new Map();
  const untouched = (finding) => {
    if (!finding.file?.startsWith('web/app/') || finding.reason.includes('boundary')) return false;
    if (!changed.has(finding.file)) return true;
    if (!jsFile(finding.file)) return false;
    if (!units.has(finding.file)) {
      const base = spawnSyncImpl('git', ['show', `${range.baseSha}:${finding.file}`], { cwd: repoRoot, env, encoding: 'utf8' });
      let pair;
      try { if (base.status === 0) pair = [parseText(finding.file, base.stdout), parseUnit(repoRoot, finding.file)]; } catch { /* fail closed */ }
      units.set(finding.file, pair);
    }
    const pair = units.get(finding.file);
    if (!pair?.every(Boolean)) return false;
    const target = targetAt(pair[1], finding.rule, finding.line, finding.column);
    return !!target && target.fingerprint === historicalTarget(pair[0], finding.rule, target.selector)?.fingerprint;
  };
  const deferred = [], blocking = [];
  for (const finding of review.findings) (untouched(finding) ? deferred : blocking).push(finding);
  review.findings = blocking;
  review.unchangedFindings = deferred;
  review.status = blocking.length ? 'requires-review' : 'reviewed';
}
module.exports = { scopeDiff };
