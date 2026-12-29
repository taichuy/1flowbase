import { useEffect, type RefObject } from 'react';
import {
  resolveRuntimeConcurrencyProfile,
  type RuntimeConcurrencyProfile
} from '../../../shared/utils/runtime-concurrency-profile';
import { canPrefetchPublicAuth } from './public-auth-loading';

let prewarmEpoch = 0;
const pendingDeltaLinks = new Set<HTMLLinkElement>();

export function pauseAuthenticatedPrewarm(
  options: { removePendingLinks?: boolean } = {}
): void {
  prewarmEpoch += 1;
  if (
    options.removePendingLinks ??
    resolveRuntimeConcurrencyProfile().removePendingPrewarmOnSubmit
  ) {
    for (const link of pendingDeltaLinks) link.remove();
  }
  pendingDeltaLinks.clear();
}

export function useAuthenticatedPrewarm(
  host: RefObject<HTMLElement | null>,
  identity: unknown,
  concurrencyProfile?: RuntimeConcurrencyProfile
) {
  useEffect(() => {
    const target = host.current;
    if (!target || typeof window.requestIdleCallback !== 'function') return;
    const profile = concurrencyProfile ?? resolveRuntimeConcurrencyProfile();
    let cancelled = false;
    let idle: number | undefined;
    let started = false;
    const epoch = prewarmEpoch;
    const isActive = () =>
      !cancelled && target.isConnected && prewarmEpoch === epoch;
    const form = () => target.querySelector('form');
    const canStart = () => isActive() && form() && canPrefetchPublicAuth();
    const onSubmit = () =>
      pauseAuthenticatedPrewarm({
        removePendingLinks: profile.removePendingPrewarmOnSubmit
      });
    target.addEventListener('submit', onSubmit, true);
    const observe = () => {
      if (!form()) {
        if (idle !== undefined) window.cancelIdleCallback(idle);
        idle = undefined;
        return;
      }
      if (started || idle !== undefined || !canPrefetchPublicAuth()) return;
      performance.mark?.('anonymous:form-committed');
      idle = window.requestIdleCallback(() => {
        idle = undefined;
        if (!canStart()) return;
        started = true;
        // Submission or an entry change can retire the form during the import.
        void import('./prewarm-queue')
          .then(({ preloadAuthenticatedRuntime }) => {
            if (canStart())
              preloadAuthenticatedRuntime(isActive, pendingDeltaLinks, profile);
          })
          .catch(() => undefined);
      });
    };
    const observer = new MutationObserver(observe);
    observer.observe(target, { childList: true, subtree: true });
    observe();
    return () => {
      cancelled = true;
      target.removeEventListener('submit', onSubmit, true);
      observer.disconnect();
      if (idle !== undefined) window.cancelIdleCallback(idle);
    };
  }, [host, identity, concurrencyProfile]);
}
