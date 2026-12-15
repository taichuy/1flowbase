import {
  Component,
  Suspense,
  type ComponentType,
  type PropsWithChildren
} from 'react';
import { createRouter } from '@tanstack/react-router';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { lazyRetry, recoverStalePreloadOnce } from '../bootstrap/lazy-retry';
import { retryRouteModule } from '../bootstrap/route-module';
import { AppRouterProvider } from '../router';

const capturedRoutes = vi.hoisted(
  () => new Map<string, ComponentType<Record<string, never>>>()
);

vi.mock('@tanstack/react-router', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@tanstack/react-router')>();
  return {
    ...actual,
    RouterProvider: () => null,
    createRouter: vi.fn(actual.createRouter),
    createRoute: vi.fn(((options: Parameters<typeof actual.createRoute>[0]) => {
      const route = actual.createRoute(options);
      if ('path' in options && typeof options.path === 'string' && options.component) {
        route.useParams = (() => ({ applicationId: 'app-1' })) as typeof route.useParams;
        capturedRoutes.set(
          options.path,
          options.component as ComponentType<Record<string, never>>
        );
      }
      return route;
    }) as typeof actual.createRoute)
  };
});

vi.mock('../../routes/route-guards', () => ({
  RouteGuard: ({ children }: PropsWithChildren) => children
}));

class ResetBoundaryInner extends Component<
  PropsWithChildren,
  { failed: boolean }
> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? (
      <div data-testid="lazy-failed" />
    ) : (
      this.props.children
    );
  }
}

function ResetBoundary({
  epoch,
  children
}: PropsWithChildren<{ epoch: number }>) {
  return <ResetBoundaryInner key={epoch}>{children}</ResetBoundaryInner>;
}

test('production route failures log the cause but only render recovery copy', () => {
  window.localStorage.removeItem('1flowbase.ui.locale_preference');
  vi.stubEnv('DEV', false);
  const log = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    render(<AppRouterProvider />);
    const routerResult = vi.mocked(createRouter).mock.results.at(-1)?.value;
    expect(typeof routerResult?.options.defaultErrorComponent).toBe('function');
    const { defaultErrorComponent, defaultOnCatch } = routerResult!.options;
    const Fallback = defaultErrorComponent!;
    const error = new Error('private route exception');
    defaultOnCatch!(error, { componentStack: '' });
    expect(log).toHaveBeenCalledWith('[1flowbase-router] route error', error);
    render(<Fallback error={error} reset={() => {}} />);
    expect(screen.getByRole('alert')).not.toHaveTextContent(error.message);
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Please reload the page.'
    );
    const reload = vi.fn();
    vi.stubGlobal('window', { location: { reload } });
    fireEvent.click(screen.getByRole('button', { name: 'Reload' }));
    expect(reload).toHaveBeenCalledOnce();
  } finally {
    log.mockRestore();
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  }
});

test('a failed application detail route import clears its flight cache and succeeds on retry', async () => {
  const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    const MonitoringRoute = capturedRoutes.get(
      '/applications/$applicationId/monitoring'
    );
    expect(typeof MonitoringRoute).toBe('function');
    const RouteTarget = MonitoringRoute!;

    let online = false;
    vi.doMock('../../features/applications/pages/ApplicationDetailPage', () => {
      if (!online) {
        throw new Error('offline');
      }
      return {
        ApplicationDetailPage: () => <div data-testid="app-detail-recovered" />
      };
    });

    const { rerender } = render(
      <ResetBoundary epoch={1}>
        <Suspense fallback={null}>
          <RouteTarget />
        </Suspense>
      </ResetBoundary>
    );
    expect(await screen.findByTestId('lazy-failed')).toBeVisible();

    online = true;
    rerender(
      <ResetBoundary epoch={2}>
        <Suspense fallback={null}>
          <RouteTarget />
        </Suspense>
      </ResetBoundary>
    );
    expect(await screen.findByTestId('app-detail-recovered')).toBeVisible();
  } finally {
    errSpy.mockRestore();
    vi.doUnmock('../../features/applications/pages/ApplicationDetailPage');
  }
});

test('lazyRetry exposes a rejected load and retries it after a boundary reset', async () => {
  const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    // React may replay the render; another loader call does not mean connectivity returned.
    let rejectImport!: (error: Error) => void;
    const offline = new Promise<never>((_, reject) => { rejectImport = reject; });
    let finishImport!: () => void;
    const recovered = new Promise<void>((resolve) => { finishImport = resolve; });
    let online = false;
    const loader = vi.fn(async () => {
      if (!online) return offline;
      await recovered;
      return { default: () => <div data-testid="recovered-lazy-view" /> };
    });
    const LazyTarget = lazyRetry(loader);
    const tree = (epoch: number) => (
      <ResetBoundary epoch={epoch}>
        <Suspense fallback={null}>
          <LazyTarget />
        </Suspense>
      </ResetBoundary>
    );

    const { rerender } = render(tree(1));
    await act(async () => rejectImport(new Error('transient network blip')));
    expect(screen.getByTestId('lazy-failed')).toBeVisible();
    const offlineAttempts = loader.mock.calls.length;
    online = true;
    rerender(tree(2));
    await act(async () => finishImport());
    expect(screen.getByTestId('recovered-lazy-view')).toBeVisible();
    expect(loader.mock.calls.length).toBeGreaterThan(offlineAttempts);
  } finally {
    errSpy.mockRestore();
  }
});

test('preload skew recovery reloads only once per scope within the window', () => {
  const clock = vi.spyOn(Date, 'now').mockReturnValue(100_000);
  try {
    vi.stubEnv('DEV', false);
    sessionStorage.clear();
    const reload = vi.fn();
    vi.stubGlobal('window', { location: { pathname: '/settings', reload } });
    expect(recoverStalePreloadOnce('/settings')).toBe(true);
    expect(recoverStalePreloadOnce('/settings')).toBe(false);
    expect(reload).toHaveBeenCalledOnce();
    expect(recoverStalePreloadOnce('/applications')).toBe(true);
    expect(reload).toHaveBeenCalledTimes(2);
  } finally {
    clock.mockRestore();
    sessionStorage.clear();
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  }
});

test('a route resource failure offers local retry without consuming the dev reload budget', () => {
  vi.stubEnv('DEV', true);
  const log = vi.spyOn(console, 'error').mockImplementation(() => {});
  const reset = vi.fn();
  sessionStorage.clear();
  try {
    render(<AppRouterProvider />);
    const router = vi.mocked(createRouter).mock.results.at(-1)!.value;
    const Fallback = router.options.defaultErrorComponent!;
    const error = new TypeError('Failed to fetch dynamically imported module: /private.js');
    router.options.defaultOnCatch!(error, { componentStack: '' });
    expect(Object.keys(sessionStorage).some(key => key.startsWith('1flowbase.dev-runtime.reload:'))).toBe(false);
    render(<Fallback error={error} reset={reset} />);
    expect(screen.getByRole('alert')).not.toHaveTextContent(/generation|private.js|依赖图/);
    fireEvent.click(screen.getByRole('button', { name: /Retry|重试/ }));
    expect(reset).toHaveBeenCalledOnce();
  } finally {
    log.mockRestore();
    vi.unstubAllEnvs();
  }
});

test.each([false, true])('does not replay non-module failures in DEV=%s', async (dev) => {
  vi.stubEnv('DEV', dev);
  try {
    const cause = new Error('Permission denied');
    const load = vi.fn().mockRejectedValue(cause);
    await expect(load().catch(retryRouteModule(window.location.href, './page'))).rejects.toBe(cause);
    expect(load).toHaveBeenCalledOnce();
  } finally {
    vi.unstubAllEnvs();
  }
});

test.each([
  [false, true, '/page'],
  [true, false, '/page'],
  [true, true, 'https://other.invalid/page']
] as const)('no module replay for production, offline or foreign entries (%s, %s, %s)', async (dev, online, path) => {
  vi.stubEnv('DEV', dev);
  const connection = vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(online);
  try {
    const error = new TypeError('Failed to fetch dynamically imported module: /page.tsx');
    await expect(Promise.reject(error).catch(retryRouteModule(window.location.href, path))).rejects.toBe(error);
  } finally {
    connection.mockRestore();
    vi.unstubAllEnvs();
  }
});
