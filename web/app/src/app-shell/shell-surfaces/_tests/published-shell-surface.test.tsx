import { act, render } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import {
  fetchConsoleShellSurfaceDocument,
  type ConsoleShellSurfaceDocument
} from '@1flowbase/api-client';
import PublishedShellSurface from '../PublishedShellSurface';
import { loadAntdStyleModule } from '../../../features/frontstage/lib/native-modules/antd-style-runtime';

const { released } = vi.hoisted(() => ({ released: vi.fn() }));
vi.mock('@1flowbase/api-client', async (original) => ({
  ...(await original<typeof import('@1flowbase/api-client')>()),
  fetchConsoleShellSurfaceDocument: vi.fn()
}));
vi.mock(
  '../../../shared/code-block/fetched-modules/registry',
  async (original) => {
    const { createFetchedNativeReactModuleRegistry: create } =
      await original<
        typeof import('../../../shared/code-block/fetched-modules/registry')
      >();
    return {
      createFetchedNativeReactModuleRegistry: (
        ...args: Parameters<typeof create>
      ) => {
        const loader = create(...args);
        return {
          registry: loader.registry,
          dispose: () => {
            loader.dispose();
            released();
          }
        };
      }
    };
  }
);
// Replace the compiler worker transport, not evaluation or the Shadow DOM portal.
vi.mock(
  '../../../shared/code-block/native-react-compiler-browser',
  async () => {
    const { compileNativeReactComponent } =
      await import('@1flowbase/page-runtime');
    return {
      compileNativeReactComponentInBrowser: ({
        source,
        moduleDefinitions
      }: {
        source: string;
        moduleDefinitions: Parameters<typeof compileNativeReactComponent>[1];
      }) => compileNativeReactComponent(source, moduleDefinitions)
    };
  }
);
test('published source renders in shadow after the preparation loader has been released', async () => {
  const doc: ConsoleShellSurfaceDocument = {
    surface_id: 'fixture:render',
    contribution_code: 'render',
    plugin_code: 'fixture',
    plugin_version: '1',
    source_sha256: 'test',
    title: 'Render',
    slot: 'global_overlay',
    source:
      "import { spotlight } from '@1flowbase/shell-extension'; export default function Surface(props) { return <p>{Object.keys(props).length === 0 && typeof spotlight.clear === 'function' ? 'Published overlay' : 'Unexpected ABI'}</p>; }",
    language: 'jsx',
    code_modules: []
  };
  // Keep the real provider but await its cold dynamic import outside React's
  // commit. Coverage instrumentation used to make the DOM polling race it.
  await loadAntdStyleModule();
  const { promise: preparationReleased, resolve } = Promise.withResolvers<void>();
  released.mockImplementationOnce(resolve);
  vi.mocked(fetchConsoleShellSurfaceDocument).mockResolvedValue(doc);
  const view = render(<PublishedShellSurface surface={doc} />);
  await act(async () => {
    await preparationReleased;
  });
  expect(view.container.firstElementChild?.shadowRoot?.textContent).toContain(
    'Published overlay'
  );
  expect(released).toHaveBeenCalledTimes(1);
  view.unmount();
  expect(released).toHaveBeenCalledTimes(1);
});
