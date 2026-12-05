import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, test } from 'vitest';

import {
  collectDndKitModuleSources,
  generateNativeDndKitDevModules
} from '../../../../../../build/native-dnd-kit-modules';

describe('@dnd-kit native module inventory', () => {
  test('I1953-AC-001/003 keeps dev imports independent from the dnd-kit catalog size', () => {
    const inventory = collectDndKitModuleSources({
      projectRoot: process.cwd()
    });
    const generatedModule = generateNativeDndKitDevModules(inventory);

    expect(generatedModule).toContain('const moduleSourceSet = new Set(');
    expect(generatedModule).toContain('/* @vite-ignore */');
    expect(generatedModule.match(/import\(/gu)).toHaveLength(1);
    expect(generatedModule).not.toContain('const loaders');
    expect(
      inventory.find(({ moduleSource }) => moduleSource === '@dnd-kit/core')
        ?.devLoaderSource
    ).toBe('@dnd-kit/core/dist/core.esm.js');
  });

  test('I1929-AC-002/003 discovers every installed package root and resolvable JavaScript subpath', () => {
    const inventory = collectDndKitModuleSources({
      projectRoot: process.cwd()
    });
    const moduleSources = inventory.map(({ moduleSource }) => moduleSource);

    expect(moduleSources).toEqual(
      expect.arrayContaining([
        '@dnd-kit/core',
        '@dnd-kit/modifiers',
        '@dnd-kit/sortable',
        '@dnd-kit/utilities',
        '@dnd-kit/core/dist/index.js',
        '@dnd-kit/core/dist/index'
      ])
    );
    expect(
      moduleSources.some((source) => source.endsWith('.development.js'))
    ).toBe(false);
    expect(
      inventory.every(
        ({ moduleSource, packageName, packageVersion }) =>
          moduleSource.startsWith(`${packageName}/`) ||
          (moduleSource === packageName &&
            packageName.startsWith('@dnd-kit/') &&
            packageVersion.length > 0)
      )
    ).toBe(true);
  });

  test('I1929-AC-003 automatically inventories a newly installed @dnd-kit package after rebuild', () => {
    const projectRoot = mkdtempSync(join(tmpdir(), 'flowbase-dnd-kit-'));
    const packageRoot = join(
      projectRoot,
      'node_modules/@dnd-kit/future-package'
    );
    try {
      mkdirSync(join(packageRoot, 'dist'), { recursive: true });
      writeFileSync(
        join(packageRoot, 'package.json'),
        JSON.stringify({
          name: '@dnd-kit/future-package',
          version: '1.2.3',
          module: './dist/future-package.esm.js'
        })
      );
      writeFileSync(
        join(packageRoot, 'dist/index.js'),
        'export const ready = true;'
      );

      expect(collectDndKitModuleSources({ projectRoot })).toEqual(
        expect.arrayContaining([
          {
            devLoaderSource:
              '@dnd-kit/future-package/dist/future-package.esm.js',
            loaderSource: '@dnd-kit/future-package',
            moduleSource: '@dnd-kit/future-package',
            packageName: '@dnd-kit/future-package',
            packageVersion: '1.2.3'
          },
          {
            devLoaderSource:
              '@dnd-kit/future-package/dist/future-package.esm.js',
            loaderSource: '@dnd-kit/future-package/dist/index.js',
            moduleSource: '@dnd-kit/future-package/dist/index.js',
            packageName: '@dnd-kit/future-package',
            packageVersion: '1.2.3'
          }
        ])
      );
    } finally {
      rmSync(projectRoot, { recursive: true, force: true });
    }
  });
});
