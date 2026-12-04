import {
  Component,
  Suspense,
  type ComponentType,
  type PropsWithChildren
} from 'react';
import { createRouter } from '@tanstack/react-router';
import { fireEvent, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { lazyRetry, recoverStalePreloadOnce } from '../bootstrap/lazy-retry';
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

test('lazyRetry evicts a rejected React.lazy payload and preload skew recovery is 1-shot bounded', async () => {
  const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    let attempts = 0;
    const LazyTarget = lazyRetry(async () => {
      attempts += 1;
      if (attempts === 1) {
        throw new Error('transient network blip');
      }
      return { default: () => <div data-testid="recovered-lazy-view" /> };
    });

    const { rerender } = render(
      <ResetBoundary epoch={1}>
        <Suspense fallback={null}>
          <LazyTarget />
        </Suspense>
      </ResetBoundary>
    );
    expect(await screen.findByTestId('lazy-failed')).toBeVisible();

    rerender(
      <ResetBoundary epoch={2}>
        <Suspense fallback={null}>
          <LazyTarget />
        </Suspense>
      </ResetBoundary>
    );
    expect(await screen.findByTestId('recovered-lazy-view')).toBeVisible();

    vi.stubEnv('DEV', false);
    sessionStorage.clear();
    const reload = vi.fn();
    vi.stubGlobal('window', { location: { pathname: '/settings', reload } });
    expect(recoverStalePreloadOnce('/settings')).toBe(true);
    expect(recoverStalePreloadOnce('/settings')).toBe(false);
    expect(reload).toHaveBeenCalledOnce();
  } finally {
    errSpy.mockRestore();
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  }
});
