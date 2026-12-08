import { existsSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import ts from 'typescript-legacy';
import { expect, test } from 'vitest';

import { applicationNamespacesForPath } from '../application-i18n-demand';
import {
  applicationTranslationLoaders,
  type ApplicationNamespace
} from '../application-i18n-resources';

const SRC_ROOT = path.resolve(__dirname, '../../..');
const KNOWN_NAMESPACES = new Set<string>(
  Object.keys(applicationTranslationLoaders)
);
const RESOLVE_EXTENSIONS = ['.ts', '.tsx'] as const;

interface ModuleEdge {
  target: string;
  grants: readonly ApplicationNamespace[];
}

interface ModuleSummary {
  usedNamespaces: ReadonlySet<ApplicationNamespace>;
  edges: readonly ModuleEdge[];
}

interface ClosureViolation {
  routePath: string;
  module: string;
  missingNamespace: ApplicationNamespace;
}

const LOADER_METHODS = new Set([
  'load',
  'demandPrimary',
  'activate',
  'activatePrimary'
]);

function resolveRelativeModule(fromFile: string, specifier: string): string | null {
  if (!specifier.startsWith('.')) return null;
  const base = path.resolve(path.dirname(fromFile), specifier);
  const candidates = [
    base,
    ...RESOLVE_EXTENSIONS.map((ext) => base + ext),
    ...RESOLVE_EXTENSIONS.map((ext) => path.join(base, `index${ext}`))
  ];
  for (const candidate of candidates) {
    if (
      existsSync(candidate) &&
      statSync(candidate).isFile() &&
      RESOLVE_EXTENSIONS.some((ext) => candidate.endsWith(ext))
    ) {
      return candidate;
    }
  }
  return null;
}

function unwrapExpression(expr: ts.Expression): ts.Expression {
  let current = expr;
  while (
    ts.isAsExpression(current) ||
    ts.isSatisfiesExpression(current) ||
    ts.isParenthesizedExpression(current) ||
    ts.isNonNullExpression(current)
  ) {
    current = current.expression;
  }
  return current;
}

function extractNamespaceList(
  expr: ts.Expression,
  constArrays: ReadonlyMap<string, readonly ApplicationNamespace[]>
): ApplicationNamespace[] {
  const unwrapped = unwrapExpression(expr);
  if (ts.isStringLiteralLike(unwrapped)) {
    return KNOWN_NAMESPACES.has(unwrapped.text)
      ? [unwrapped.text as ApplicationNamespace]
      : [];
  }
  if (ts.isArrayLiteralExpression(unwrapped)) {
    const out: ApplicationNamespace[] = [];
    for (const element of unwrapped.elements) {
      if (ts.isExpression(element)) {
        out.push(...extractNamespaceList(element, constArrays));
      }
    }
    return out;
  }
  if (ts.isIdentifier(unwrapped)) {
    return [...(constArrays.get(unwrapped.text) ?? [])];
  }
  return [];
}

function collectConstNamespaceArrays(
  sourceFile: ts.SourceFile
): Map<string, readonly ApplicationNamespace[]> {
  const map = new Map<string, readonly ApplicationNamespace[]>();
  for (const statement of sourceFile.statements) {
    if (!ts.isVariableStatement(statement)) continue;
    for (const decl of statement.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const unwrapped = unwrapExpression(decl.initializer);
      if (!ts.isArrayLiteralExpression(unwrapped)) continue;
      const items = extractNamespaceList(unwrapped, map);
      if (items.length > 0) {
        map.set(decl.name.text, items);
      }
    }
  }
  return map;
}

function isRuntimeImport(node: ts.ImportDeclaration): boolean {
  const clause = node.importClause;
  if (!clause) return true;
  if (clause.isTypeOnly) return false;
  if (clause.name) return true;
  const bindings = clause.namedBindings;
  if (!bindings) return true;
  if (ts.isNamespaceImport(bindings)) return true;
  return bindings.elements.some((element) => !element.isTypeOnly);
}

function isRuntimeExport(node: ts.ExportDeclaration): boolean {
  if (node.isTypeOnly) return false;
  const clause = node.exportClause;
  if (!clause || ts.isNamespaceExport(clause)) return true;
  return clause.elements.some((element) => !element.isTypeOnly);
}

function findEnclosingFunctionScope(node: ts.Node): ts.Node | null {
  let current: ts.Node | undefined = node.parent;
  while (current) {
    if (
      ts.isArrowFunction(current) ||
      ts.isFunctionExpression(current) ||
      ts.isFunctionDeclaration(current) ||
      ts.isMethodDeclaration(current)
    ) {
      return current;
    }
    current = current.parent;
  }
  return null;
}

function collectNamespaceGrantsInScope(
  scope: ts.Node,
  constArrays: ReadonlyMap<string, readonly ApplicationNamespace[]>
): ApplicationNamespace[] {
  const grants = new Set<ApplicationNamespace>();
  function visit(node: ts.Node) {
    if (
      node !== scope &&
      (ts.isArrowFunction(node) ||
        ts.isFunctionExpression(node) ||
        ts.isFunctionDeclaration(node) ||
        ts.isMethodDeclaration(node))
    ) {
      return;
    }
    if (ts.isCallExpression(node)) {
      if (
        ts.isIdentifier(node.expression) &&
        node.expression.text === 'ensureApplicationNamespaces' &&
        node.arguments[0]
      ) {
        for (const ns of extractNamespaceList(node.arguments[0], constArrays)) {
          grants.add(ns);
        }
      } else if (
        ts.isPropertyAccessExpression(node.expression) &&
        LOADER_METHODS.has(node.expression.name.text) &&
        node.arguments[1]
      ) {
        for (const ns of extractNamespaceList(node.arguments[1], constArrays)) {
          grants.add(ns);
        }
      }
    }
    ts.forEachChild(node, visit);
  }
  ts.forEachChild(scope, visit);
  return [...grants];
}

const summaryCache = new Map<string, ModuleSummary>();

function analyzeModule(filePath: string): ModuleSummary {
  const cached = summaryCache.get(filePath);
  if (cached) return cached;

  const sourceText = readFileSync(filePath, 'utf8');
  const scriptKind = filePath.endsWith('.tsx')
    ? ts.ScriptKind.TSX
    : ts.ScriptKind.TS;
  const sourceFile = ts.createSourceFile(
    filePath,
    sourceText,
    ts.ScriptTarget.Latest,
    true,
    scriptKind
  );
  const constArrays = collectConstNamespaceArrays(sourceFile);
  const usedNamespaces = new Set<ApplicationNamespace>();
  const edges: ModuleEdge[] = [];

  function visit(node: ts.Node) {
    if (
      ts.isImportDeclaration(node) &&
      ts.isStringLiteral(node.moduleSpecifier) &&
      isRuntimeImport(node)
    ) {
      const target = resolveRelativeModule(filePath, node.moduleSpecifier.text);
      if (target) edges.push({ target, grants: [] });
    } else if (
      ts.isExportDeclaration(node) &&
      node.moduleSpecifier &&
      ts.isStringLiteral(node.moduleSpecifier) &&
      isRuntimeExport(node)
    ) {
      const target = resolveRelativeModule(filePath, node.moduleSpecifier.text);
      if (target) edges.push({ target, grants: [] });
    } else if (ts.isCallExpression(node)) {
      if (
        node.expression.kind === ts.SyntaxKind.ImportKeyword &&
        node.arguments[0] &&
        ts.isStringLiteralLike(node.arguments[0])
      ) {
        const target = resolveRelativeModule(filePath, node.arguments[0].text);
        if (target) {
          const scope = findEnclosingFunctionScope(node);
          const grants = scope
            ? collectNamespaceGrantsInScope(scope, constArrays)
            : [];
          edges.push({ target, grants });
        }
      } else if (
        ts.isIdentifier(node.expression) &&
        node.expression.text === 'useTranslation' &&
        node.arguments[0]
      ) {
        for (const ns of extractNamespaceList(node.arguments[0], constArrays)) {
          usedNamespaces.add(ns);
        }
      } else if (
        ts.isIdentifier(node.expression) &&
        node.expression.text === 'i18nText' &&
        node.arguments[0]
      ) {
        for (const ns of extractNamespaceList(node.arguments[0], constArrays)) {
          usedNamespaces.add(ns);
        }
      } else if (
        ts.isPropertyAccessExpression(node.expression) &&
        node.expression.name.text === 't' &&
        node.arguments[0]
      ) {
        const keyArg = unwrapExpression(node.arguments[0]);
        if (ts.isStringLiteralLike(keyArg)) {
          const colonIndex = keyArg.text.indexOf(':');
          if (colonIndex > 0) {
            const candidate = keyArg.text.slice(0, colonIndex);
            if (KNOWN_NAMESPACES.has(candidate)) {
              usedNamespaces.add(candidate as ApplicationNamespace);
            }
          }
        }
        const optionsArg = node.arguments[1]
          ? unwrapExpression(node.arguments[1])
          : undefined;
        if (optionsArg && ts.isObjectLiteralExpression(optionsArg)) {
          for (const prop of optionsArg.properties) {
            if (
              ts.isPropertyAssignment(prop) &&
              ts.isIdentifier(prop.name) &&
              prop.name.text === 'ns'
            ) {
              for (const ns of extractNamespaceList(
                prop.initializer,
                constArrays
              )) {
                usedNamespaces.add(ns);
              }
            }
          }
        }
      }
    }
    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
  const summary: ModuleSummary = { usedNamespaces, edges };
  summaryCache.set(filePath, summary);
  return summary;
}

function findClosureViolations(
  routePath: string,
  entryFile: string,
  initialNamespaces: readonly ApplicationNamespace[]
): ClosureViolation[] {
  // Meet-over-all-paths dataflow on finite lattice (P(Namespace), superset):
  // MustAvail[v] = intersection of available namespace sets across all paths r ~> v.
  const mustAvail = new Map<string, Set<ApplicationNamespace>>();
  mustAvail.set(entryFile, new Set(initialNamespaces));
  const worklist = [entryFile];

  while (worklist.length > 0) {
    const current = worklist.pop()!;
    const currentAvail = mustAvail.get(current)!;
    const { edges } = analyzeModule(current);

    for (const { target, grants } of edges) {
      const propagated = new Set(currentAvail);
      for (const ns of grants) propagated.add(ns);

      const existing = mustAvail.get(target);
      if (!existing) {
        mustAvail.set(target, propagated);
        worklist.push(target);
        continue;
      }

      let narrowed = false;
      for (const ns of [...existing]) {
        if (!propagated.has(ns)) {
          existing.delete(ns);
          narrowed = true;
        }
      }
      if (narrowed) worklist.push(target);
    }
  }

  const violations: ClosureViolation[] = [];
  for (const [moduleFile, available] of mustAvail) {
    const { usedNamespaces } = analyzeModule(moduleFile);
    for (const ns of usedNamespaces) {
      if (!available.has(ns)) {
        violations.push({
          routePath,
          module: path.relative(SRC_ROOT, moduleFile).replace(/\\/g, '/'),
          missingNamespace: ns
        });
      }
    }
  }
  return violations;
}

function readSettingsSectionEntries(): Array<{
  sectionKey: string;
  entryFile: string;
}> {
  const registryFile = path.join(
    SRC_ROOT,
    'features/settings/pages/settings-page/shell/settings-section-registry.ts'
  );
  const sourceFile = ts.createSourceFile(
    registryFile,
    readFileSync(registryFile, 'utf8'),
    ts.ScriptTarget.Latest,
    true,
    ts.ScriptKind.TS
  );
  const entries: Array<{ sectionKey: string; entryFile: string }> = [];

  function visit(node: ts.Node) {
    if (
      ts.isPropertyAssignment(node) &&
      (ts.isIdentifier(node.name) || ts.isStringLiteral(node.name))
    ) {
      const sectionKey = node.name.text;
      let targetFile: string | null = null;
      function findImport(inner: ts.Node) {
        if (
          ts.isCallExpression(inner) &&
          inner.expression.kind === ts.SyntaxKind.ImportKeyword &&
          inner.arguments[0] &&
          ts.isStringLiteralLike(inner.arguments[0])
        ) {
          targetFile = resolveRelativeModule(
            registryFile,
            inner.arguments[0].text
          );
        }
        ts.forEachChild(inner, findImport);
      }
      findImport(node.initializer);
      if (targetFile) {
        entries.push({ sectionKey, entryFile: targetFile });
      }
    }
    ts.forEachChild(node, visit);
  }
  visit(sourceFile);
  return entries;
}

test('every route and settings section covers all transitively used i18n namespaces on every execution path', () => {
  const settingsEntries = readSettingsSectionEntries();
  expect(settingsEntries.length).toBeGreaterThan(0);

  const routeTargets: Array<{ routePath: string; entryFile: string }> = [
    ...settingsEntries.map(({ sectionKey, entryFile }) => ({
      routePath: `/settings/${sectionKey}`,
      entryFile
    })),
    {
      routePath: '/me/profile',
      entryFile: path.join(SRC_ROOT, 'features/me/pages/MePage.tsx')
    },
    {
      routePath: '/applications/app-1/orchestration',
      entryFile: path.join(
        SRC_ROOT,
        'features/applications/pages/ApplicationDetailPage.tsx'
      )
    },
    {
      routePath: '/workspace/pages/page-1',
      entryFile: path.join(
        SRC_ROOT,
        'features/frontstage/pages/FrontstageWorkspacePage.tsx'
      )
    }
  ];

  const violations = routeTargets.flatMap(({ routePath, entryFile }) =>
    findClosureViolations(
      routePath,
      entryFile,
      applicationNamespacesForPath(routePath)
    )
  );

  expect(violations).toEqual([]);
});

test('closure guard fails immediately if a route omits a required namespace', () => {
  const notificationsEntry = path.join(
    SRC_ROOT,
    'features/settings/pages/notifications/NotificationsPage.tsx'
  );
  const withoutNotifications = applicationNamespacesForPath(
    '/settings/communications'
  ).filter((ns) => ns !== 'notifications');

  const violations = findClosureViolations(
    '/settings/communications',
    notificationsEntry,
    withoutNotifications
  );

  expect(violations).toContainEqual(
    expect.objectContaining({
      routePath: '/settings/communications',
      missingNamespace: 'notifications'
    })
  );
});
