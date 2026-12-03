import { describe, expect, test } from 'vitest';

import {
  NATIVE_ANTD_PRODUCT_LOADERS_VIRTUAL_ID,
  nativeAntDesignEsModulesPlugin,
  rewriteProductAntDesignImports
} from '../native-antd-es-modules';

describe('product Ant Design leaf imports', () => {
  test('rewrites values while preserving erased root types', () => {
    expect(
      rewriteProductAntDesignImports(
        "import { Button, Modal as Dialog, type MenuProps } from 'antd';"
      )
    ).toBe(
      [
        "import type { MenuProps } from 'antd';",
        'import Button from "antd/es/button";',
        'import Dialog from "antd/es/modal";'
      ].join('\n')
    );
  });

  test('does not rewrite unrelated modules', () => {
    const source = "import { Button } from '@other/ui';";
    expect(rewriteProductAntDesignImports(source)).toBe(source);
  });
});

describe('serve-mode single Ant Design instance bridge', () => {
  test('routes product antd/es loaders and overlay imports through pre-bundled antd in serve mode', async () => {
    const servePlugin = nativeAntDesignEsModulesPlugin('serve');
    const resolveHook = servePlugin.resolveId;
    const loadHook = servePlugin.load;
    const resolveHandler =
      typeof resolveHook === 'function' ? resolveHook : resolveHook?.handler;
    const loadHandler =
      typeof loadHook === 'function' ? loadHook : loadHook?.handler;

    const buttonId = await resolveHandler?.call({} as never, 'antd/es/button', '/app/src/demo.tsx', {} as never);
    expect(typeof buttonId).toBe('string');
    const buttonCode = await loadHandler?.call({} as never, buttonId as string);
    expect(buttonCode).toContain("import { Button } from 'antd';");

    const ctxId = await resolveHandler?.call(
      {} as never,
      'antd/es/config-provider/context',
      '/app/src/demo.tsx',
      {} as never
    );
    const ctxCode = await loadHandler?.call({} as never, ctxId as string);
    expect(ctxCode).toContain('ConfigProvider.ConfigContext');

    const loadersId = await resolveHandler?.call(
      {} as never,
      NATIVE_ANTD_PRODUCT_LOADERS_VIRTUAL_ID,
      '/app/src/registry.ts',
      {} as never
    );
    const loadersCode = await loadHandler?.call({} as never, loadersId as string);
    expect(loadersCode).toContain('loadAntDesignRootModuleFromDomain().then((mod) => ({ default: mod["Button"] }))');

    const buildPlugin = nativeAntDesignEsModulesPlugin('build');
    const buildLoad =
      typeof buildPlugin.load === 'function' ? buildPlugin.load : buildPlugin.load?.handler;
    const buildLoadersCode = await buildLoad?.call({} as never, loadersId as string);
    expect(buildLoadersCode).toContain('import("antd/es/button/index.js")');
    expect(buildLoadersCode?.match(/"antd\/es\/button\/index\.js": \(\) => import/g)).toHaveLength(1);
    const aliases = JSON.parse(buildLoadersCode?.match(/const aliasToCanonical = (.+);/)?.[1] ?? '{}');
    expect(aliases['antd/es/button']).toBe('antd/es/button/index.js');
    expect(aliases['antd/es/button/index']).toBe('antd/es/button/index.js');
    expect(aliases).not.toHaveProperty(['antd/es/button/index.js']);
  });
});
