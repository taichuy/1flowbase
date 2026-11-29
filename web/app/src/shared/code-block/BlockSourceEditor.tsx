import { Button } from 'antd';
import type { CancellationToken, editor, languages, Position } from 'monaco-editor';
import type { Monaco, OnMount } from '@monaco-editor/react';
import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useReducer,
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

const Editor = lazy(() => loadMonacoEditorModule('typescript'));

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

type EditorLoadState = {
  phase: 'unmounted' | 'mounted' | 'language-ready' | 'language-error';
  attempt: number;
};

function reduceEditorLoad(
  state: EditorLoadState,
  event: 'mount' | 'language-ready' | 'language-error' | 'retry'
): EditorLoadState {
  switch (event) {
    case 'mount':
      return state.phase === 'unmounted' ? { ...state, phase: 'mounted' } : state;
    case 'retry':
      return { ...state, attempt: state.attempt + 1 };
    default:
      return state.phase === event ? state : { ...state, phase: event };
  }
}

export function BlockSourceEditor({
  ariaLabel,
  diagnostics = EMPTY_DIAGNOSTICS,
  extraLibs = EMPTY_EXTRA_LIBS,
  declarationLoader,
  height = '100%',
  onChange,
  onMount,
  path,
  readOnly = false,
  value
}: BlockSourceEditorProps) {
  const monacoRef = useRef<Monaco | null>(null);
  const editorRef = useRef<Parameters<OnMount>[0] | null>(null);
  const [{ phase, attempt }, dispatch] = useReducer(reduceEditorLoad, {
    phase: 'unmounted',
    attempt: 0
  });
  const ready = phase !== 'unmounted';
  const languageReady = phase === 'language-ready';
  const registeredMarkersRef = useRef<{
    monaco: Monaco;
    model: NonNullable<ReturnType<Parameters<OnMount>[0]['getModel']>>;
    owner: string;
  } | null>(null);
  const declarationSessionRef = useRef<ReturnType<
    typeof createDeclarationSession
  > | null>(null);
  const [declarationError, setDeclarationError] = useState(false);

  useEffect(() => {
    const monaco = monacoRef.current;
    if (!ready || !monaco || languageReady) return;
    let cancelled = false;
    void loadMonacoTypeScript(monaco)
      .then((typeScript) => {
        if (cancelled) return;
        configureTypeScript(typeScript);
        declarationSessionRef.current = createDeclarationSession(monaco);
        dispatch('language-ready');
      })
      .catch(() => {
        if (!cancelled) dispatch('language-error');
      });
    return () => {
      cancelled = true;
    };
  }, [ready, languageReady, attempt]);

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
  }, [declarationLoader, value, languageReady, attempt]);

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
  }, [declarationLoader, languageReady, attempt]);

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

  return (
    <div
      aria-busy={!ready}
      aria-label={ariaLabel}
      role="group"
      style={{ height }}
    >
      {declarationError || phase === 'language-error' ? (
        <Button
          size="small"
          onClick={() => dispatch('retry')}
        >
          {i18nText('frontstage', 'auto.code_load_or_save_failed')} ·{' '}
          {i18nText('frontstage', 'auto.retry')}
        </Button>
      ) : null}
      <Suspense fallback={<LoadingState compact />}>
        <Editor
          height="100%"
          language="typescript"
          path={path}
          value={value}
          onMount={(editor, monaco) => {
            editorRef.current = editor;
            monacoRef.current = monaco;
            dispatch('mount');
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
      </Suspense>
    </div>
  );
}
