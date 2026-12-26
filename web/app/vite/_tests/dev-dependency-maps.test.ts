import { expect, test } from 'vitest';
import { dependencyMapTransform } from '../dev-runtime';

test('only dev optimizer outputs and raw Monaco dependencies opt out of synthetic identity maps', () => {
  const transform = dependencyMapTransform('/repo/cache');
  for (const id of [
    '/repo/src/editor.ts',
    '/repo/cache-other/deps/editor.js',
    '/repo/node_modules/local/editor.js',
    '/repo/cache/deps/editor.js.map'
  ]) {
    expect(transform('export {}', id)).toBeNull();
  }
  for (const id of [
    '/repo/cache/deps/editor.js?v=version',
    '/repo/node_modules/monaco-editor/esm/vs/language/typescript/lib/lib.js'
  ]) {
    expect(transform('export {}', id)).toEqual({
      code: 'export {}\n',
      map: { mappings: '' }
    });
  }
});
