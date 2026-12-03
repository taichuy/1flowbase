import type { Monaco } from '@monaco-editor/react';

// Register Monaco's language activation callback before it sees the first model.
// The contribution loads the providers and worker asynchronously on activation.
export function registerMonacoTypeScript() {
  return import('monaco-editor/esm/vs/language/typescript/monaco.contribution.js');
}

export async function loadMonacoTypeScript(monaco: Monaco) {
  const languages = monaco.languages;
  if (!languages.typescript) {
    const typeScript = await registerMonacoTypeScript();
    Object.assign(languages, { typescript: typeScript });
  }
  return languages.typescript;
}
