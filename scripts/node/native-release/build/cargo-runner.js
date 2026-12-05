// Capture Cargo's actual launch context; the no-run artifact JSON identifies the
// executable but not the DLL search path contributed by native build scripts.
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { createInterface } = require('node:readline');

const receipt = path.join(process.env.RUNNER_TEMP, 'native-test-launch.json');
let [filter, ...args] = process.argv.slice(2);
let exe, cwd;
if (filter === 'capture') {
  [exe, filter, ...args] = args;
  cwd = process.cwd();
  const loader = { win32: 'PATH', darwin: 'DYLD_FALLBACK_LIBRARY_PATH' }[process.platform] || 'LD_LIBRARY_PATH';
  const env = { [loader]: process.env[loader] };
  for (const key of Object.keys(process.env)) {
    if (/^(?:CARGO_MANIFEST_|CARGO_PKG_|OUT_DIR$|CARGO$)/.test(key)) env[key] = process.env[key];
  }
  fs.writeFileSync(receipt, JSON.stringify({ exe, cwd, env }));
} else {
  let env;
  ({ exe, cwd, env } = JSON.parse(fs.readFileSync(receipt)));
  Object.assign(process.env, env); // process.env handles Windows Path/PATH case insensitively.
}
const child = spawn(exe, [filter, ...args], { cwd, stdio: ['ignore', 'pipe', 'inherit'] });
let passed = false;
createInterface({ input: child.stdout, crlfDelay: Infinity }).on('line', line => {
  console.log(line);
  if (/^test result: ok\. [1-9]\d* passed; 0 failed;/.test(line)) passed = true;
});
child.on('close', code => {
  if (code !== 0 || !passed) {
    console.error(`No successful nonempty run for ${filter} (exit ${code})`);
    process.exitCode = 1;
  }
});
