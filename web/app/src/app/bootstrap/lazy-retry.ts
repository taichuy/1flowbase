import {
  createElement,
  lazy,
  type ComponentType,
  type LazyExoticComponent,
  type ReactNode
} from 'react';

const PRELOAD_RECOVERY_PREFIX = '1flowbase.preload-skew';

export function recoverStalePreloadOnce(scope = window.location.pathname): boolean {
  if (import.meta.env.DEV) return false;
  try {
    const key = `${PRELOAD_RECOVERY_PREFIX}:${scope}`;
    const lastAttempt = Number(sessionStorage.getItem(key) || '0');
    const now = Date.now();
    // Bound to at most one automatic reload per path within a 30s window.
    if (lastAttempt > 0 && now - lastAttempt < 30_000) return false;
    sessionStorage.setItem(key, String(now));
  } catch {
    return false;
  }
  window.location.reload();
  return true;
}

let preloadListenerInstalled = false;

export function installPreloadSkewRecovery(): void {
  if (preloadListenerInstalled || typeof window === 'undefined') return;
  preloadListenerInstalled = true;
  window.addEventListener('vite:preloadError', (event) => {
    if (recoverStalePreloadOnce()) {
      event.preventDefault();
    }
  });
}

/**
 * Wraps React.lazy so a rejected dynamic import throws cleanly through React 19's
 * synchronous error-boundary replay pass, then evicts the failed lazy instance on
 * microtask so a subsequent remount/reset re-invokes `loader()`.
 */
export function lazyRetry<T extends (props: never) => ReactNode>(
  loader: () => Promise<{ default: T }>
): T {
  type ErasedComponent = ComponentType<Record<string, unknown>>;
  let active: LazyExoticComponent<ErasedComponent> | null = null;

  function ensureActive(): LazyExoticComponent<ErasedComponent> {
    if (!active) {
      const created = lazy(() =>
        (loader() as unknown as Promise<{ default: ErasedComponent }>).catch(
          (error: unknown) => ({
            default: (() => {
              queueMicrotask(() => {
                if (active === created) active = null;
              });
              throw error;
            }) as ErasedComponent
          })
        )
      );
      active = created;
    }
    return active;
  }

  function RetryableLazyBoundaryTarget(props: Record<string, unknown>) {
    return createElement(ensureActive(), props);
  }
  return RetryableLazyBoundaryTarget as unknown as T;
}
