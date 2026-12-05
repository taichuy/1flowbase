import type { BlockProtocolError } from '@1flowbase/page-protocol';

import {
  validateNativeTrustedBlockJavaScript,
  validateNativeTrustedBlockSource
} from '../native-trusted-block-source-policy.ts';
import { RUNTIME_CAPABILITY_GUARD_BINDING_NAMES } from '../native-trusted-block/runtime-capability-guard.ts';
import {
  DEFAULT_EXPORT_IDENTIFIER,
  MODULES_IDENTIFIER,
  RESERVED_TRANSFORM_IDENTIFIERS,
  applyEdits,
  collectInjectedModules,
  createModuleBindingPreamble,
  parseTopLevelModuleSyntax,
  tokenizeJavaScriptSource
} from '../native-trusted-block/source-evaluator-transform.ts';
import {
  NATIVE_REACT_JSX_RUNTIME_IMPORT_SOURCE,
  type NativeTrustedBlockImportBinding,
  type NativeTrustedBlockInjectedModule
} from '../native-trusted-block/source-evaluator-types.ts';
import { transformNativeReactTsx } from './tsx-transform.ts';

export type NativeReactComponentTransformResult =
  | {
      ok: true;
      source: string;
      injectedModules: NativeTrustedBlockInjectedModule[];
      importBindings: NativeTrustedBlockImportBinding[];
      executableBody: string;
      executablePreambleLines: number;
      moduleMapIdentifier: string;
      runtimeCapabilityGuardBindingIdentifiers: readonly string[];
      defaultExportIdentifier: string;
      sourceMap: unknown;
      errors: [];
    }
  | { ok: false; errors: BlockProtocolError[] };

export function transformNativeReactComponentSource(
  source: unknown,
  moduleSources: ReadonlySet<string> = new Set()
): NativeReactComponentTransformResult {
  if (typeof source !== 'string') {
    const invalidSource = validateNativeTrustedBlockSource(source);
    return invalidSource.ok
      ? transformFailure(
          'source',
          'Native React component source must be a string.'
        )
      : { ok: false, errors: invalidSource.errors };
  }

  const acceptedImportSources = new Set(moduleSources);
  const tsx = transformNativeReactTsx(source);
  if (!tsx.ok) return tsx;

  const policy = validateNativeTrustedBlockJavaScript(tsx.code, {
    allowedImportSources: acceptedImportSources,
    scopedModal: true,
    scopedNotification: true,
    compilerGeneratedImportSources: new Set([
      NATIVE_REACT_JSX_RUNTIME_IMPORT_SOURCE
    ])
  });
  if (!policy.ok) return policy;

  const tokens = tokenizeJavaScriptSource(tsx.code);
  const reservedToken = tokens.find((token) =>
    RESERVED_TRANSFORM_IDENTIFIERS.has(token.value)
  );
  if (reservedToken) {
    return transformFailure(
      'source.identifiers',
      `Identifier '${reservedToken.value}' is reserved by the Native React compiler.`
    );
  }

  const parsed = parseTopLevelModuleSyntax(
    tsx.code,
    tokens,
    acceptedImportSources
  );
  if (!parsed.ok) return { ok: false, errors: [parsed.error] };
  const bindings = collectInjectedModules(parsed.value.imports);
  if (!bindings.ok) return { ok: false, errors: [bindings.error] };

  const executableSource = applyEdits(tsx.code, [
    ...parsed.value.imports.map((declaration) => ({
      start: declaration.start,
      end: declaration.end,
      replacement: preserveLineBreaks(
        tsx.code.slice(declaration.start, declaration.end)
      )
    })),
    {
      start: parsed.value.defaultExport.start,
      end: parsed.value.defaultExport.end,
      replacement: parsed.value.defaultExport.replacement
    }
  ]);
  const modulePreamble = createModuleBindingPreamble(
    bindings.value.injectedModules
  );

  return {
    ok: true,
    source,
    injectedModules: bindings.value.injectedModules,
    importBindings: bindings.value.importBindings,
    executableBody: [
      ...modulePreamble,
      executableSource.trim(),
      `return ${DEFAULT_EXPORT_IDENTIFIER};`
    ].join('\n'),
    executablePreambleLines: modulePreamble.length,
    moduleMapIdentifier: MODULES_IDENTIFIER,
    runtimeCapabilityGuardBindingIdentifiers:
      RUNTIME_CAPABILITY_GUARD_BINDING_NAMES,
    defaultExportIdentifier: DEFAULT_EXPORT_IDENTIFIER,
    sourceMap: tsx.sourceMap,
    errors: []
  };
}

function preserveLineBreaks(value: string): string {
  return value.replace(/[^\r\n]/g, ' ');
}

function transformFailure(
  path: string,
  message: string
): NativeReactComponentTransformResult {
  return {
    ok: false,
    errors: [{ code: 'transform_failed', path, message }]
  };
}
