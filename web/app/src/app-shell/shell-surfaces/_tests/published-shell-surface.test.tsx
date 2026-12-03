import { act, render } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import {
  fetchConsoleShellSurfaceDocument,
  type ConsoleShellSurfaceDocument
} from '@1flowbase/api-client';
import PublishedShellSurface from '../PublishedShellSurface';
import { ShellSpotlightOverlay } from '../ShellSpotlightOverlay';
import { loadAntdStyleModule } from '../../../features/frontstage/lib/native-modules/antd-style-runtime';

const { released, allowStyleProvider, deferred } = vi.hoisted(() => {
  function deferred() {
    let resolve!: () => void;
    const promise = new Promise<void>((done) => {
      resolve = done;
    });
    return { promise, resolve };
  }
  return { released: vi.fn(), allowStyleProvider: deferred(), deferred };
});
vi.mock(
  '../../../features/frontstage/lib/native-modules/antd-style-runtime',
  async (original) => {
    const runtime = await original<
      typeof import('../../../features/frontstage/lib/native-modules/antd-style-runtime')
    >();
    return {
      ...runtime,
      loadAntdStyleModule: vi.fn(async () => {
        const module = await runtime.loadAntdStyleModule();
        await allowStyleProvider.promise;
        return module;
      })
    };
  }
);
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
test('published source renders after loader release and stacks above the spotlight fallback', async () => {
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
  const { promise: preparationReleased, resolve } = deferred();
  released.mockImplementationOnce(resolve);
  vi.mocked(fetchConsoleShellSurfaceDocument).mockResolvedValue(doc);
  const view = render(<PublishedShellSurface surface={doc} />);
  await act(async () => {
    await preparationReleased;
  });
  const styleLoader = vi.mocked(loadAntdStyleModule);
  expect(styleLoader).toHaveBeenCalledTimes(1);
  expect(released).toHaveBeenCalledTimes(1);
  const shadow = view.container.firstElementChild?.shadowRoot;
  expect(shadow).toBeInstanceOf(ShadowRoot);
  expect(shadow?.textContent).not.toContain('Published overlay');
  await act(async () => {
    allowStyleProvider.resolve();
    await styleLoader.mock.results[0].value;
  });
  expect(shadow?.textContent).toContain('Published overlay');
  const paragraph = shadow?.querySelector('p');
  expect(paragraph).not.toBeNull();
  view.rerender(<PublishedShellSurface surface={{ ...doc }} />);
  expect(shadow?.querySelector('p')).toBe(paragraph);
  expect(fetchConsoleShellSurfaceDocument).toHaveBeenCalledTimes(1);
  // No browser Top Layer in jsdom: these roots must still stack above page overlays.
  const pageOverlay = document.createElement('div');
  // Assistant page-reference selection uses this document-layer z-index.
  Object.assign(pageOverlay.style, { position: 'fixed', zIndex: '2147483599' });
  document.body.append(pageOverlay);
  const { unmount: unmountSpotlight } = render(<ShellSpotlightOverlay spec={{ targetId: 'missing', backdrop: true }} />);
  try {
    const layer = document.body.querySelector<HTMLElement>('div[popover][data-shell-spotlight-el="true"]')!;
    const surface = shadow!.host;
    expect(surface).toHaveAttribute('data-shell-surface-root', 'true');
    expect(layer.querySelector('.shell-surface-spotlight-backdrop--full')).not.toBeNull();
    // The published controls precede the backdrop in the DOM; paint order cannot rely on append order.
    expect(surface.compareDocumentPosition(layer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(Number(getComputedStyle(layer).zIndex)).toBeGreaterThan(Number(getComputedStyle(pageOverlay).zIndex));
    expect(Number(getComputedStyle(surface).zIndex)).toBeGreaterThan(Number(getComputedStyle(layer).zIndex));
  } finally {
    unmountSpotlight();
    pageOverlay.remove();
    view.unmount();
  }
  expect(released).toHaveBeenCalledTimes(1);
});
