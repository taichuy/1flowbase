const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const os = require('node:os');
const { installLauncherFixture } = require('../upgrade-smoke.js');

test('installing the launcher replaces the directory entry without rewriting the old executable', async t => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'launcher fixture '));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const installation = path.join(root, 'old installation');
  await fs.mkdir(installation);
  const target = path.join(installation, '1flowbase.exe');
  const original = path.join(root, 'previous.exe');
  await fs.writeFile(target, 'old executable');
  await fs.link(target, original);
  await installLauncherFixture(root, target);
  assert.equal(await fs.readFile(original, 'utf8'), 'old executable');
  assert.ok((await fs.stat(target)).size > (await fs.stat(original)).size);
});
