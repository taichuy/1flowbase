const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const skillRoot = path.resolve(__dirname, '../../../../.agents/skills/qa-evaluation');
const auditDir = path.join(skillRoot, 'references/audit');

test('the QA skill routes readers to every audit card through existing files', () => {
  const skill = fs.readFileSync(path.join(skillRoot, 'SKILL.md'), 'utf8');
  const pending = [...skill.matchAll(/\]\((references\/audit\/[^)#]+\.md)\)/gu)]
    .map(([, link]) => path.resolve(skillRoot, link));
  const visited = new Set();
  while (pending.length) {
    const file = pending.pop();
    if (visited.has(file)) continue;
    visited.add(file);
    for (const [, link] of fs.readFileSync(file, 'utf8').matchAll(/\]\(([^)#]+\.md)\)/gu)) {
      const target = path.resolve(path.dirname(file), link);
      assert.ok(fs.statSync(target).isFile(), `${file}: ${link}`);
      if (path.dirname(target) === auditDir) pending.push(target);
    }
  }
  assert.deepEqual([...visited].sort(), fs.readdirSync(auditDir)
    .filter(name => name.endsWith('.md')).map(name => path.join(auditDir, name)).sort());
});
