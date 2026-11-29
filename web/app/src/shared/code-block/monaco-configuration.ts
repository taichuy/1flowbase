import loader from '@monaco-editor/loader';
import 'monaco-editor/esm/vs/editor/edcore.main.js';
import * as monaco from 'monaco-editor/esm/vs/editor/editor.api.js';
import EditorWorker from 'monaco-editor/esm/vs/editor/editor.worker?worker';

export function initializeMonacoEditor() {
  self.MonacoEnvironment = {
    async getWorker(_moduleId, label) {
      if (label === 'json') {
        const { default: JsonWorker } = await import(
          'monaco-editor/esm/vs/language/json/json.worker?worker'
        );
        return new JsonWorker();
      }
      if (label === 'typescript' || label === 'javascript') {
        const { default: TypeScriptWorker } = await import(
          'monaco-editor/esm/vs/language/typescript/ts.worker?worker'
        );
        return new TypeScriptWorker();
      }
      return new EditorWorker();
    }
  };
  loader.config({ monaco });
}
