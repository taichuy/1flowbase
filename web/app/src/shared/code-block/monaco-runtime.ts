import { registerMonacoTypeScript } from './monaco-type-support';

type MonacoEditorModule = typeof import('@monaco-editor/react');

let runtimeFlight: Promise<MonacoEditorModule> | undefined;

const syntax = {
  javascript: () =>
    Promise.all([
      import('monaco-editor/esm/vs/basic-languages/javascript/javascript.contribution.js'),
      registerMonacoTypeScript()
    ]),
  typescript: () =>
    Promise.all([
      import('monaco-editor/esm/vs/basic-languages/typescript/typescript.contribution.js'),
      registerMonacoTypeScript()
    ]),
  sql: () =>
    import('monaco-editor/esm/vs/basic-languages/sql/sql.contribution.js'),
  json: () =>
    import('monaco-editor/esm/vs/language/json/monaco.contribution.js')
};

export function loadMonacoEditorModule(
  language?: keyof typeof syntax
): Promise<MonacoEditorModule> {
  const runtime = loadMonacoCore();
  return language
    ? Promise.all([runtime, syntax[language]()]).then(
        ([editorModule]) => editorModule
      )
    : runtime;
}

function loadMonacoCore(): Promise<MonacoEditorModule> {
  if (runtimeFlight) return runtimeFlight;

  runtimeFlight = Promise.all([
    import('@monaco-editor/react'),
    import('./monaco-configuration')
  ])
    .then(([editorModule, configuration]) => {
      configuration.initializeMonacoEditor();
      return editorModule;
    })
    .catch((error: unknown) => {
      runtimeFlight = undefined;
      throw error;
    });

  return runtimeFlight;
}
