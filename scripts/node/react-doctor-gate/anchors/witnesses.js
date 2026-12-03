// Each original case/fixture remains a separate witness. Suite setup and local
// helper implementations are part of its proof; adding an unrelated sibling is not.
function witnessBlocks(unit, digest) {
  if (!unit) return [];
  const roots = unit.ast.body;
  const outer = new Map();
  for (const n of unit.nodes) outer.set(n, unit.parents.get(n) === unit.ast ? n : outer.get(unit.parents.get(n)));
  const children = (n) => (unit.visitorKeys[n.type] || []).flatMap((k) => [].concat(n[k] || []).filter((v) => v?.type));
  function testCall(stmt) {
    const call = stmt.expression;
    if (stmt.type !== 'ExpressionStatement' || call?.type !== 'CallExpression') return null;
    let base = call.callee;
    while ((base?.type === 'MemberExpression' && !base.computed) || base?.type === 'CallExpression') {
      if (base.type === 'MemberExpression' && !['each', 'skip', 'todo', 'concurrent', 'fails', 'sequential', 'skipIf', 'runIf'].includes(base.property.name)) return null;
      base = base.object || base.callee;
    }
    if (!['test', 'it', 'describe', 'suite'].includes(base?.name)) return null;
    return { call, suite: ['describe', 'suite'].includes(base.name) };
  }
  const isExport = (s) => {
    const lhs = s.expression?.left;
    return s.type.startsWith('Export') || (lhs?.type === 'MemberExpression' &&
      (lhs.object?.name === 'exports' || (lhs.object?.name === 'module' && lhs.property?.name === 'exports')));
  };
  const exports = roots.filter(isExport);
  const cases = roots.filter(testCall);
  if (!cases.length && !exports.length) return roots.map(digest).sort();
  const setup = roots.filter((s) => (s.type === 'ImportDeclaration' && !s.specifiers.length) ||
    (!testCall(s) && !s.type.endsWith('Declaration') && !isExport(s)));
  const out = [];
  function witness(stmt, frames) {
    const info = testCall(stmt);
    const callback = info?.call.arguments.at(-1);
    if (info?.suite && callback?.body?.type === 'BlockStatement') {
      const body = callback.body.body;
      const nested = body.filter(testCall);
      if (nested.length) {
        const shell = { ...stmt, expression: { ...info.call, arguments: [...info.call.arguments.slice(0, -1),
          { ...callback, body: { ...callback.body, body: body.filter((s) => !testCall(s)) } }] } };
        for (const child of nested) witness(child, [...frames, shell]);
        return;
      }
    }
    const owner = outer.get(stmt);
    const deps = new Set();
    const seen = new Set();
    const scan = (n) => {
      if (seen.has(n)) return;
      seen.add(n);
      if (n.type === 'Identifier') {
        for (const def of unit.binding(n)?.defs || []) {
          const dep = outer.get(def.node);
          if (!dep || dep === owner) continue;
          if (dep.type === 'ImportDeclaration') deps.add(def.node);
          else if (!deps.has(dep)) { deps.add(dep); scan(dep); }
        }
      }
      for (const c of children(n)) scan(c);
    };
    for (const part of [...setup, ...frames, stmt]) scan(part);
    const bound = [...deps].sort((a,b) => a.range[0] - b.range[0]).map((n) => {
      const imp = outer.get(n);
      return imp?.type === 'ImportDeclaration' ? {...imp, specifiers:[n]} : n;
    });
    out.push(digest([setup, ...frames, stmt, bound]));
  }
  for (const stmt of [...cases, ...exports]) witness(stmt, []);
  return out.sort();
}
module.exports = { witnessBlocks };
