import { expect, test, vi } from 'vitest';
import { compileNativeReactComponent } from '@1flowbase/page-runtime';
import { createFrontstageNativeReactModuleRegistry } from '../../registry';
import { createShellSurfaceModuleRegistry } from '../registry';

const shell = '@1flowbase/shell-extension';
const settings = '@1flowbase/plugin-settings';
const imported = (source: string, name: string) =>
  `import { ${name} } from '${source}'; export default function Block(){return <span>{typeof ${name}}</span>}`;

test('ordinary pages cannot compile or resolve shell commands; only shell opts in', async () => {
  const page = createFrontstageNativeReactModuleRegistry();
  const surface = createShellSurfaceModuleRegistry([]);
  expect(
    compileNativeReactComponent(imported(shell, 'navigate'), page.definitions)
      .ok
  ).toBe(false);
  await expect(page.load(shell)).rejects.toThrow();
  expect(
    compileNativeReactComponent(
      imported(shell, 'navigate'),
      surface.definitions
    ).ok
  ).toBe(true);
  expect(typeof (await surface.load(shell)).navigate).toBe('function');
  for (const [source, name] of [
    [settings, 'request'],
    [settings, 'openStream'],
    ['@1flowbase/data-table', 'DataTable'],
    ['react-dom', 'createPortal'],
    ['antd', 'Upload']
  ] as const) {
    expect(
      compileNativeReactComponent(imported(source, name), surface.definitions)
        .ok
    ).toBe(false);
  }
  await expect(surface.load(settings)).rejects.toThrow();
  expect(
    compileNativeReactComponent(imported('antd', 'Button'), surface.definitions)
      .ok
  ).toBe(true);
  expect(await surface.load('antd')).not.toHaveProperty('Upload');
});

test('adds declared fetched modules without allowing product or DOM module impersonation', async () => {
  const asset = {
    module_source: '@example/widgets',
    exports: ['Pill'],
    load: vi.fn(async () => ({ module: { Pill: 'widget' } }))
  };
  const registry = createShellSurfaceModuleRegistry([asset]);
  expect(await registry.load(asset.module_source)).toEqual({ Pill: 'widget' });
  for (const source of [
    settings,
    shell,
    'react-dom/client',
    'antd/es/upload'
  ]) {
    expect(() =>
      createShellSurfaceModuleRegistry([{ ...asset, module_source: source }])
    ).toThrow();
  }
});
