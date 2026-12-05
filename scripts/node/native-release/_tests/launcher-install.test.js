const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const os = require('node:os');
const { stageLauncherFixture } = require('../upgrade-smoke.js');

test('launcher rehearsal forks the stopped installation without replacing its executable', async t => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), 'launcher fixture '));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const installation = path.join(root, 'old installation');
  await fs.mkdir(installation);
  const target = path.join(installation, '1flowbase.exe');
  const next = path.join(root, 'launcher installation');
  await fs.writeFile(target, 'old executable');
  await fs.mkdir(path.join(installation, 'data'));
  await fs.writeFile(path.join(installation, 'data', 'probe'), 'persisted');
  stageLauncherFixture(installation, next, '1flowbase.exe');
  assert.equal(await fs.readFile(target, 'utf8'), 'old executable');
  assert.equal(await fs.readFile(path.join(next, 'data', 'probe'), 'utf8'), 'persisted');
  assert.ok((await fs.stat(path.join(next, '1flowbase.exe'))).size > (await fs.stat(target)).size);
});
