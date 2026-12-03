const { createHash } = require('node:crypto');
const { witnessBlocks } = require('./witnesses.js');
const structural = new Set(['react-doctor/no-multi-comp', 'react-doctor/only-export-components']);
const jsFile = (file) => /\.[cm]?[jt]sx?$/iu.test(file);
const trivia = new Set(['range', 'loc', 'tokens', 'comments', 'parent']);
function canonical(value) {
  if (typeof value === 'bigint') return String(value);
  if (Array.isArray(value)) return value.map(canonical);
  if (!value || typeof value !== 'object') return value;
  return Object.fromEntries(Object.keys(value).sort().filter((k) => !trivia.has(k)
    && !(k === 'raw' && value.type === 'Literal')).map((k) => [k, canonical(value[k])]));
}
const hash = (value) => createHash('sha256').update(JSON.stringify(canonical(value))).digest('hex');
const declName = (n) => n.id?.name ?? n.declarations?.map((d) => d.id?.name).join(',');
function rendersElement(unit, root) {
  const stack = [root];
  while (stack.length) {
    const n = stack.pop();
    if (['JSXElement', 'JSXFragment'].includes(n.type) || n.callee?.name === 'createElement'
      || n.callee?.property?.name === 'createElement') return true;
    if (n !== root && ['FunctionDeclaration', 'FunctionExpression', 'ArrowFunctionExpression'].includes(n.type)) continue;
    for (const k of unit.visitorKeys[n.type] || []) for (const c of [].concat(n[k] || [])) if (c?.type) stack.push(c);
  }
  return false;
}
function moduleShape(unit, rule) {
  const members = [];
  for (const stmt of unit.ast.body) {
    const exported = stmt.type.startsWith('Export');
    const decl = stmt.declaration || stmt;
    for (const d of decl.declarations || [decl]) {
      const name = declName(d);
      const value = d.init || d;
      const callable = ['FunctionDeclaration','ClassDeclaration','FunctionExpression','ClassExpression',
        'ArrowFunctionExpression','CallExpression'].includes(value.type);
      const component = callable && ((name && /^[A-Z]/u.test(name)) || stmt.type === 'ExportDefaultDeclaration');
      if (component || (exported && rule.endsWith('only-export-components'))) {
        members.push([exported && stmt.type, d.type, d.id, name, d.init?.type, stmt.specifiers, stmt.source,
          d.init?.callee, d.init?.type === 'Identifier' ? d.init.name : undefined, rendersElement(unit, d.init || d)]);
      }
    }
  }
  // Nested named components change structure too; their implementation does not.
  for (const {selector, node} of targets(unit)) {
    if (selector.split('/').length > 3 && /^[A-Z]/u.test(selector.split('/').at(-1)) && rendersElement(unit,node)) {
      members.push(['nested', selector]);
    }
  }
  return { selector: 'module', fingerprint: hash(members.sort((a,b) => JSON.stringify(a).localeCompare(JSON.stringify(b)))) };
}
const indexes = new WeakMap();
function targets(unit) {
  if (indexes.has(unit)) return indexes.get(unit);
  const entries = [];
  const visit = (n, owner) => {
    const p = unit.parents.get(n);
    let name;
    if (['ArrowFunctionExpression','FunctionExpression','FunctionDeclaration'].includes(n.type)) {
      name = n.id?.name || (p?.type === 'VariableDeclarator' && p.id.name) ||
        (['Property','MethodDefinition'].includes(p?.type) && p.key.name);
    }
    if (name && p?.type === 'Property') {
      const row = unit.parents.get(p);
      const tag = row?.properties?.find((field) => ['key', 'dataIndex'].includes(field.key?.name) && field.value?.type === 'Literal');
      if (tag) name = `${tag.key.name}:${tag.value.value}.${name}`;
      for (let a = p; (a = unit.parents.get(a)) && a !== unit.ast;) {
        if (a.type === 'VariableDeclarator' && a.id.name) { name = `${a.id.name}.${name}`; break; }
        if (['FunctionDeclaration','FunctionExpression','ArrowFunctionExpression'].includes(a.type)) break;
      }
    }
    if (n.type === 'ImportDeclaration') name = `import:${n.importKind}:${n.source.value}`;
    if (p?.type === 'ImportDeclaration') name = n.local?.name;
    if (!name && p === unit.ast) {
      const call = n.expression;
      const label = call?.type === 'CallExpression' && call.arguments[0]?.type === 'Literal' ? call.arguments[0].value : null;
      name = declName(n.declaration || n) || `${n.type}:${n.source?.value ?? label ?? ''}`;
    }
    if (name) {
      owner = `${owner}/${name}`;
      entries.push({selector: owner, node: n});
    }
    for (const key of unit.visitorKeys[n.type] || []) {
      const v = n[key];
      for (const c of Array.isArray(v) ? v : [v]) if (c?.type) visit(c, owner);
    }
  };
  visit(unit.ast, '');
  indexes.set(unit, entries);
  return entries;
}
function identified(unit, entry) {
  if (!entry || targets(unit).filter((e) => e.selector === entry.selector).length !== 1) return null;
  entry.fingerprint ??= hash([entry.selector, entry.node]);
  return entry;
}
function targetAt(unit, rule, line, column) {
  if (!unit) return null;
  if (!line && rule.startsWith('deslop/')) return {selector:'program', fingerprint: hash(unit.ast)};
  if (structural.has(rule)) return moduleShape(unit, rule);
  const matches = targets(unit).filter(({node: {loc}}) => loc.start.line <= line && loc.end.line >= line &&
    (!column || (loc.start.line !== line || loc.start.column < column) && (loc.end.line !== line || loc.end.column >= column - 1)))
    .sort((a,b) => (a.node.range[1]-a.node.range[0]) - (b.node.range[1]-b.node.range[0]));
  const inner = matches[0];
  if (inner && matches.some((e) => e.node.range[0] > inner.node.range[1] || e.node.range[1] < inner.node.range[0])) return null;
  return identified(unit, inner);
}
function historicalTarget(unit, rule, selector) {
  if (selector === 'program' && rule.startsWith('deslop/')) return {selector, fingerprint:hash(unit.ast)};
  if (structural.has(rule)) return moduleShape(unit, rule);
  return identified(unit, targets(unit).find((e) => e.selector === selector));
}
function witnesses(unit) { return witnessBlocks(unit, hash); }
function containsWitnesses(now, previous) {
  if (!Array.isArray(previous) || !previous.length) return false;
  const counts = new Map();
  for (const h of now) counts.set(h, (counts.get(h) || 0) + 1);
  return previous.every((h) => counts.get(h) > 0 && counts.set(h, counts.get(h)-1));
}
module.exports = { jsFile, targetAt, historicalTarget, witnesses, containsWitnesses };
