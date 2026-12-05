const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

// Exercise Cargo's native target runner, not a mock of its artifact layout or PATH.
test('one Cargo-selected harness replays exact filters from the package with its runtime library path', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'cargo runner '));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const pkg = path.join(root, 'api/apps/fixture');
  fs.mkdirSync(pkg, { recursive: true });
  fs.writeFileSync(path.join(pkg, 'Cargo.toml'), '[package]\nname="fixture"\nversion="0.0.0"\n[[bin]]\nname="fixture"\npath="main.rs"\n');
  fs.writeFileSync(path.join(pkg, 'build.rs'), 'fn main(){println!("cargo:rustc-link-search=native={}", std::env::var("OUT_DIR").unwrap());}');
  fs.writeFileSync(path.join(pkg, 'main.rs'), `fn main(){} #[test] fn ordinary(){assert!(std::path::Path::new("Cargo.toml").is_file());}
    #[test] #[ignore] fn packaged(){assert!(std::env::split_paths(&std::env::var_os("${process.platform === 'win32' ? 'PATH' : process.platform === 'darwin' ? 'DYLD_FALLBACK_LIBRARY_PATH' : 'LD_LIBRARY_PATH'}").unwrap()).any(|p|p==std::path::Path::new(env!("OUT_DIR")))); assert_eq!(std::env::var("PHASE").unwrap(), "packaged");}`);
  const runner = path.resolve(__dirname, '../cargo-runner.js');
  fs.copyFileSync(runner, path.join(root, 'runner.js'));
  const env = { ...process.env, RUNNER_TEMP: root, CARGO_TARGET_DIR: path.join(root, 'target') };
  const run = (cmd, args) => spawnSync(cmd, args, { cwd: root, env, encoding: 'utf8' });
  const host = run('rustc', ['-vV']).stdout.match(/^host: (.+)$/m)[1].trim();
  env[`CARGO_TARGET_${host.replaceAll('-', '_').toUpperCase()}_RUNNER`] = 'node ../../../runner.js capture';
  const result = run('cargo', [ 'test', '--offline', '--manifest-path', 'api/apps/fixture/Cargo.toml', '--bin', 'fixture', 'ordinary']);
  assert.equal(result.status, 0, result.stderr);
  env.PHASE = 'packaged';
  for (const [args, code] of [[['ordinary'], 0], [['packaged', '--exact', '--ignored'], 0], [['missing'], 1], [['ordinary', '--exact', '--ignored'], 1]]) {
    const probe = run(process.execPath, [runner, ...args]);
    assert.equal(probe.status, code, probe.stdout + probe.stderr);
  }
  delete env.PHASE;
  assert.equal(run(process.execPath, [runner, 'packaged', '--exact', '--ignored']).status, 1);
});
