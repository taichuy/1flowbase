const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { createHash } = require('node:crypto');

// A raw-profile reset is safe ONLY for the same instrumented object universe.
// The stamp is consumed under the heavy lock, so a crash cannot leave it valid.
function beginCacheRun(dir, identity) {
  if (!dir) return { profilesOnly: false, success() {} };
  const marker = path.join(dir, '.oneflowbase-coverage-identity');
  const previous = fs.existsSync(marker) && fs.readFileSync(marker, 'utf8');
  fs.rmSync(marker, { force: true });
  return { profilesOnly: !!identity && identity === previous, success() {
    if (identity) { fs.mkdirSync(dir, {recursive:true}); fs.writeFileSync(marker, identity); }
  } };
}
function coverageIdentity(repoRoot, env, commands) {
  const read = (cmd, args) => {
    const r = spawnSync(cmd, args, {cwd: repoRoot, env, encoding: 'utf8'});
    return r.status === 0 ? r.stdout.trim() : null;
  };
  if (read('git', ['status', '--porcelain']) !== '') return null;
  const versions = [read('git', ['rev-parse', 'HEAD^{tree}']), read('rustc', ['-vV']), read('cargo', ['llvm-cov', '--version'])];
  if (!versions.every(Boolean)) return null;
  const flags = Object.entries(env).filter(([k]) => /^(?:CARGO_|RUST|CC$|CFLAGS|CXX|LLVM_)/u.test(k)).sort();
  return createHash('sha256').update(JSON.stringify([versions, flags, commands])).digest('hex');
}
module.exports = { beginCacheRun, coverageIdentity };
