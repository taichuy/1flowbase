// Run from the repository root with the raw, full, pinned Doctor JSON on stdin.
// Current diagnostics supply selectors ONLY. Every digest comes from bytes that
// match the legacy approval exactly; absent historical inputs retain their lock.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { parseText } = require('../source-unit.js');
const { REVIEW_FILE, sourceDigest } = require('../diagnostic-review.js');
const { jsFile, witnesses, targetAt, historicalTarget } = require('./fingerprints.js');
function approvedBytes(root, file, digest) {
  if (path.isAbsolute(file) || path.normalize(file) !== file || file.startsWith('../')) throw Error('invalid path');
  const absolute = path.join(root, file);
  if (fs.existsSync(absolute) && fs.realpathSync(absolute).startsWith(`${fs.realpathSync(root)}${path.sep}`)) {
    const bytes = fs.readFileSync(absolute);
    if (sourceDigest(bytes) === digest) return bytes;
  }
  const git = (...args) => execFileSync('git', args, { cwd: root, maxBuffer: 32 * 1024 * 1024 });
  const history = git('log', '--follow', '--raw', '--no-abbrev', '--format=', 'HEAD', '--', file).toString();
  for (const oid of new Set([...history.matchAll(/^:\d+ \d+ ([a-f0-9]{40}) ([a-f0-9]{40}) /gmu)].flatMap((m) => m.slice(1)))) {
    if (/^0+$/u.test(oid)) continue;
    const bytes = git('cat-file', 'blob', oid);
    if (sourceDigest(bytes) === digest) return bytes;
  }
  return null;
}
function migrate(root, report) {
  const manifest = JSON.parse(fs.readFileSync(path.join(root, REVIEW_FILE)));
  if (report.mode !== 'full' || report.error || `react-doctor@${report.version}` !== manifest.toolPackage ||
      report.summary?.totalDiagnosticCount !== report.diagnostics?.length) throw Error('expected complete pinned Doctor report');
  const proofs = new Map();
  const safeParse = (file, bytes) => { try { return bytes && parseText(file, bytes.toString()); } catch { return null; } };
  for (const file of manifest.reviewFiles) {
    const absolute = path.join(root, file);
    const group = JSON.parse(fs.readFileSync(absolute));
    for (const review of group.reviews) {
      if (review.targets === undefined && jsFile(review.file) && fs.existsSync(path.join(root, review.file))) {
        const ds = report.diagnostics.filter((d) => `web/app/${d.filePath}` === review.file && `${d.plugin}/${d.rule}` === review.rule);
        if (ds.length) {
          const now = safeParse(review.file, fs.readFileSync(path.join(root, review.file)));
          const old = safeParse(review.file, approvedBytes(root, review.file, review.sourceSha256));
          const anchors = ds.map((d) => targetAt(now, review.rule, d.line, d.column)).map((e) => old && e && historicalTarget(old, review.rule, e.selector)?.fingerprint);
          review.targets = [...new Set(anchors.filter(Boolean))].sort();
        }
      }
      for (const entry of review.evidence ?? group.evidenceSets[review.evidenceSet]) {
        if (entry.witnesses !== undefined || !jsFile(entry.file)) continue;
        const key = `${entry.file}:${entry.sha256}`;
        if (!proofs.has(key)) proofs.set(key, witnesses(safeParse(entry.file, approvedBytes(root, entry.file, entry.sha256))));
        if (proofs.get(key).length) entry.witnesses = proofs.get(key);
      }
    }
    // One line per fingerprint vector, keeping grouped review inventories navigable.
    const encoded = JSON.stringify(group, null, 2).replace(/("(?:witnesses|targets)": )\[\s*(["0-9a-f,\s]+)\]/gu,
      (_, prefix, items) => `${prefix}[${items.replace(/\s/gu, '')}]`);
    fs.writeFileSync(absolute, `${encoded}\n`);
  }
}
module.exports = { approvedBytes, migrate };
if (require.main === module) migrate(process.cwd(), JSON.parse(fs.readFileSync(0, 'utf8')));
