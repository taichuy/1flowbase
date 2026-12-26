import { Button } from 'antd';
import type { CancellationToken, editor, languages, Position } from 'monaco-editor';
import type { Monaco, OnMount } from '@monaco-editor/react';
import {
  useCallback,
  useEffect,
  useRef,
  useState
} from 'react';

import type {
  BlockSourceDeclarationLoader,
  BlockSourceExtraLib
} from './extra-lib';
import { createDeclarationSession } from './declarations/session';
import { i18nText } from '../i18n/text';
import { loadMonacoEditorModule } from './monaco-runtime';
import { loadMonacoTypeScript } from './monaco-type-support';
import { LoadingState } from '../ui/loading-state/LoadingState';

const EDITOR_LOADING = <LoadingState compact />;

type EditorModule = Awaited<ReturnType<typeof loadMonacoEditorModule>>;

export interface BlockSourceEditorProps {
  ariaLabel: string;
  diagnostics?: readonly BlockSourceEditorDiagnostic[];
  extraLibs?: readonly BlockSourceExtraLib[];
  declarationLoader?: BlockSourceDeclarationLoader;
  height?: string | number;
  path: string;
  readOnly?: boolean;
  value: string;
  onChange: (value: string, modelPath: string) => void;
  onMount?: OnMount;
  onOpeningChange?: (opening: boolean) => void;
  sourceLoading?: boolean;
  sourceFailed?: boolean;
}

export interface BlockSourceEditorDiagnostic {
  code?: string;
  message: string;
  sourceLocation?: {
    line: number;
    column: number;
    endLine?: number;
    endColumn?: number;
  };
}

const EMPTY_DIAGNOSTICS: readonly BlockSourceEditorDiagnostic[] = [];
const EMPTY_EXTRA_LIBS: readonly BlockSourceExtraLib[] = [];

const configuredDefaults = new WeakSet<Monaco['languages']['typescript']['typescriptDefaults']>();

function configureTypeScript(typeScript: Monaco['languages']['typescript']) {
  const defaults = typeScript.typescriptDefaults;
  if (configuredDefaults.has(defaults)) return;
  defaults.setCompilerOptions({
    allowNonTsExtensions: true,
    allowSyntheticDefaultImports: true,
    esModuleInterop: true,
    jsx: typeScript.JsxEmit.Preserve,
    moduleResolution: typeScript.ModuleResolutionKind.NodeJs,
    target: typeScript.ScriptTarget.ES2022
  });
  configuredDefaults.add(defaults);
}

export function BlockSourceEditor({
  ariaLabel,
  diagnostics = EMPTY_DIAGNOSTICS,
  extraLibs = EMPTY_EXTRA_LIBS,
  declarationLoader,
  height = '100%',
  onChange,
  onMount,
  onOpeningChange,
  sourceLoading = false,
  sourceFailed = false,
  path,
  readOnly = false,
  value
}: BlockSourceEditorProps) {
  const [runtime, setRuntime] = useState<EditorModule | 'failed' | null>(null);
  useEffect(() => {
    if (runtime !== null) return;
    let active = true;
    void loadMonacoEditorModule('typescript').then(
      (module) => {
        if (active) setRuntime(module);
      },
      () => {
        if (active) setRuntime('failed');
      }
    );
    return () => {
      active = false;
    };
  }, [runtime]);
  const Editor = runtime && runtime !== 'failed' ? runtime.default : null;
  const monacoRef = useRef<Monaco | null>(null);
  const editorRef = useRef<Parameters<OnMount>[0] | null>(null);
  const [ready, setReady] = useState(false);
  // Only gate the initial reveal. Later tab reads must not hide the workspace.
  const [revealed, setRevealed] = useState(false);
  const opening = Boolean(onOpeningChange) && !revealed && !sourceFailed &&
    runtime !== 'failed' && (!ready || sourceLoading);
  if (onOpeningChange && !opening && !revealed) setRevealed(true);

  // The mounted editor owns the window's loading indicator only until reveal.
  const openingRef = useCallback((node: HTMLDivElement | null) => {
    if (!node || !opening || !onOpeningChange) return;
    onOpeningChange(true);
    return () => onOpeningChange(false);
  }, [onOpeningChange, opening]);
  const [languageReady, setLanguageReady] = useState(false);
  const [languageError, setLanguageError] = useState(false);
  const registeredMarkersRef = useRef<{
    monaco: Monaco;
    model: NonNullable<ReturnType<Parameters<OnMount>[0]['getModel']>>;
    owner: string;
  } | null>(null);
  const declarationSessionRef = useRef<ReturnType<
    typeof createDeclarationSession
  > | null>(null);
  const [declarationError, setDeclarationError] = useState(false);
  const [declarationRetry, setDeclarationRetry] = useState(0);

  useEffect(() => {
    const monaco = monacoRef.current;
    if (!ready || !monaco || languageReady) return;
    let cancelled = false;
    void loadMonacoTypeScript(monaco)
      .then((typeScript) => {
        if (cancelled) return;
        configureTypeScript(typeScript);
        declarationSessionRef.current = createDeclarationSession(monaco);
        setLanguageError(false);
        setLanguageReady(true);
      })
      .catch(() => {
        if (!cancelled) setLanguageError(true);
      });
    return () => {
      cancelled = true;
    };
  }, [ready, languageReady, declarationRetry]);

  useEffect(() => {
    if (!declarationLoader) return;
    let cancelled = false;
    // Start alongside the Monaco import, not after Monaco finishes mounting.
    void declarationLoader.loadForSource(value).then(
      (files) => {
        if (cancelled) return;
        declarationSessionRef.current?.register(files);
        setDeclarationError(false);
      },
      () => {
        if (!cancelled) setDeclarationError(true);
      }
    );
    return () => {
      cancelled = true;
    };
  }, [declarationLoader, value, languageReady, declarationRetry]);

  useEffect(() => {
    const editor = editorRef.current;
    const monaco = monacoRef.current;
    const session = declarationSessionRef.current;
    if (!languageReady || !declarationLoader || !editor || !monaco || !session) return;
    let disposed = false;
    let retriggered = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const provider = monaco.languages.registerCompletionItemProvider(
      'typescript',
      {
        triggerCharacters: ['"', "'", '/'],
        async provideCompletionItems(
          model: editor.ITextModel,
          _position: Position,
          _context: languages.CompletionContext,
          token: CancellationToken
        ) {
          if (model !== editor.getModel()) return { suggestions: [] };
          try {
            const changed = await session.loadAll(declarationLoader);
            if (!disposed) setDeclarationError(false);
            // Built-in TS suggestions may have started before addExtraLib. Once
            // the complete import inventory is installed, run that provider again.
            if (
              changed &&
              !retriggered &&
              !disposed &&
              !token.isCancellationRequested &&
              model === editor.getModel()
            ) {
              retriggered = true;
              timer = setTimeout(() => {
                if (
                  !disposed &&
                  model === editor.getModel() &&
                  editor.hasTextFocus()
                ) {
                  editor.trigger(
                    'native-declarations',
                    'editor.action.triggerSuggest',
                    {}
                  );
                }
              }, 0);
            }
          } catch {
            if (!disposed) setDeclarationError(true);
          }
          return { suggestions: [] };
        }
      }
    );
    return () => {
      disposed = true;
      clearTimeout(timer);
      provider.dispose();
    };
  }, [declarationLoader, languageReady, declarationRetry]);

  const registerDiagnostics = useCallback(
    (editor: Parameters<OnMount>[0], monaco: Monaco) => {
      if (
        typeof editor.getModel !== 'function' ||
        typeof monaco.editor?.setModelMarkers !== 'function'
      ) {
        return;
      }
      const model = editor.getModel();
      if (!model) return;
      const owner = `1flowbase:block-source:${path}`;
      const registered = registeredMarkersRef.current;
      if (
        registered &&
        (registered.model !== model || registered.owner !== owner)
      ) {
        registered.monaco.editor.setModelMarkers(
          registered.model,
          registered.owner,
          []
        );
      }
      monaco.editor.setModelMarkers(
        model,
        owner,
        diagnostics.map((diagnostic) => {
          const line = diagnostic.sourceLocation?.line ?? 1;
          const column = diagnostic.sourceLocation?.column ?? 1;
          return {
            severity: monaco.MarkerSeverity.Error,
            message: diagnostic.message,
            source: '1flowbase',
            ...(diagnostic.code ? { code: diagnostic.code } : {}),
            startLineNumber: line,
            startColumn: column,
            endLineNumber: diagnostic.sourceLocation?.endLine ?? line,
            endColumn:
              diagnostic.sourceLocation?.endColumn ?? Math.max(2, column + 1)
          };
        })
      );
      registeredMarkersRef.current = { monaco, model, owner };
    },
    [diagnostics, path]
  );

  useEffect(() => {
    declarationSessionRef.current?.register(extraLibs);
  }, [extraLibs, languageReady]);

  useEffect(() => {
    const editor = editorRef.current;
    const monaco = monacoRef.current;
    if (editor && monaco) registerDiagnostics(editor, monaco);
  }, [registerDiagnostics]);

  useEffect(
    () => () => {
      declarationSessionRef.current?.dispose();
      declarationSessionRef.current = null;
      const registeredMarkers = registeredMarkersRef.current;
      if (registeredMarkers) {
        registeredMarkers.monaco.editor.setModelMarkers(
          registeredMarkers.model,
          registeredMarkers.owner,
          []
        );
      }
    },
    []
  );

  // Reuse the same fallback while ownership moves from the import to Monaco.
  const fallback = opening ? null : EDITOR_LOADING;
  return (
    <div
      ref={openingRef}
      aria-busy={!ready}
      aria-label={ariaLabel}
      role="group"
      style={{ height }}
    >
      {declarationError || languageError ? (
        <Button
          size="small"
          onClick={() => setDeclarationRetry((attempt) => attempt + 1)}
        >
          {i18nText('frontstage', 'auto.code_load_or_save_failed')} ·{' '}
          {i18nText('frontstage', 'auto.retry')}
        </Button>
      ) : null}
      {runtime === 'failed' ? (
        <Button onClick={() => setRuntime(null)}>
          {i18nText('frontstage', 'auto.code_load_or_save_failed')} ·{' '}
          {i18nText('frontstage', 'auto.retry')}
        </Button>
      ) : Editor ? (
        <Editor
          height="100%"
          loading={fallback}
          language="typescript"
          path={path}
          value={value}
          onMount={(editor, monaco) => {
            editorRef.current = editor;
            monacoRef.current = monaco;
            setReady(true);
            registerDiagnostics(editor, monaco);
            onMount?.(editor, monaco);
          }}
          onChange={(nextValue) => {
            const modelPath = editorRef.current?.getModel()?.uri.toString();
            if (modelPath) onChange(nextValue ?? '', modelPath);
          }}
          options={{
            ariaLabel,
            automaticLayout: true,
            editContext: false,
            fontSize: 13,
            lineNumbersMinChars: 3,
            minimap: { enabled: false },
            padding: { top: 12, bottom: 12 },
            readOnly,
            scrollBeyondLastLine: false,
            tabSize: 2,
            wordWrap: 'on'
          }}
        />
      ) : fallback}
    </div>
  );
}
