const { apiSourceOwners } = require('./contracts/api-source-owners.js');
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { walkFiles } = require('../check-rust-backend/core.js');

function apiFormatInputs(repoRoot) {
  if (typeof repoRoot !== 'string' || !path.isAbsolute(repoRoot)) {
    throw new Error('Rust format requires an explicit absolute repository root');
  }
  const manifest = fs.readFileSync(path.join(repoRoot, 'api/Cargo.toml'), 'utf8');
  // This repository uses one literal workspace edition. Reject a changed shape
  // rather than guessing standalone rustfmt's edition or parsing arbitrary TOML.
  const sections = [...manifest.matchAll(/^\[workspace\.package\]\s*\r?\n([\s\S]*?)(?=^\[|$(?![\s\S]))/gm)];
  const editions = sections.length === 1
    ? [...sections[0][1].matchAll(/^edition\s*=\s*"([^"]+)"\s*(?:#.*)?$/gm)]
    : [];
  if (editions.length !== 1 || editions[0][1] !== '2021') {
    throw new Error('Rust format requires the declared workspace.package edition = "2021"');
  }
  const roots = apiSourceOwners(repoRoot).flatMap((owner, index) =>
    ['src', 'tests'].filter((name) => index === 0 || name === 'src'
      || fs.existsSync(path.join(repoRoot, owner.directory, name)))
      .map((name) => path.join(repoRoot, owner.directory, name)));
  const files = roots.flatMap((root) => {
    if (!fs.existsSync(root) || !fs.statSync(root).isDirectory()) {
      throw new Error('Missing API Rust format source directory: ' + root);
    }
    const entries = walkFiles(root);
    if (!entries.length) throw new Error('Empty API Rust format source directory: ' + root);
    return entries;
  });
  return { edition: editions[0][1], files: [...new Set(files)].sort() };
}

function runRustFormat({ repoRoot, env = process.env, spawnSyncImpl = spawnSync }) {
  const { edition, files } = apiFormatInputs(repoRoot);
  const options = { cwd: path.join(repoRoot, 'api'), env, stdio: 'inherit' };
  const workspace = spawnSyncImpl('cargo', ['fmt', '--all', '--', '--check', '--verbose'], {
    ...options, stdio: ['inherit', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: Infinity,
  });
  if (workspace.error) throw workspace.error;
  if (workspace.status !== 0) {
    if (workspace.stdout) process.stdout.write(workspace.stdout);
    return workspace.status ?? 1;
  }

  // Subtract only exact hits. Unknown verbose output leaves the full explicit
  // pass intact, including include! roots and macro-mounted test hosts.
  const checked = new Set((workspace.stdout || '').split(/\r?\n/u));
  const remaining = files.filter(file => !checked.has(`Formatting ${file}`));
  if (!remaining.length) return 0;
  const result = spawnSyncImpl('rustfmt', [
    '--check', '--config', 'skip_children=true', '--edition', edition, ...remaining,
  ], options);
  if (result.error) throw result.error;
  return result.status ?? 1;
}

if (require.main === module) {
  try {
    if (process.argv.length !== 3) throw new Error('Rust format requires exactly one repository root');
    process.exitCode = runRustFormat({ repoRoot: process.argv[2] });
  } catch (error) {
    process.stderr.write('[rust-format] ' + error.message + '\n');
    process.exitCode = 1;
  }
}

module.exports = { apiFormatInputs, runRustFormat };
