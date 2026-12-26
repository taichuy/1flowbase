import { useEffect, type RefObject } from 'react';
import authenticatedRuntimeUrl from 'virtual:1flowbase-authenticated-preload';
import {
  resolveRuntimeConcurrencyProfile,
  type RuntimeConcurrencyProfile
} from '../../../shared/utils/runtime-concurrency-profile';
import { canPrefetchPublicAuth } from './public-auth-loading';

import { createLowPriorityPreload, hasModulePreload } from './preload-link';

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
    const isActive = () => !cancelled && target.isConnected;
    const form = () => target.querySelector('form');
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
        if (!isActive() || !form() || !canPrefetchPublicAuth()) return;
        started = true;
        const link = createLowPriorityPreload(authenticatedRuntimeUrl);
        if (hasModulePreload(link.href)) return;
        link.addEventListener(
          'load',
          () => {
            performance.mark?.('anonymous:authenticated-prewarm-end');
            void import('./prewarm-queue')
              .then(({ streamTransitionDeltaPreloads }) => {
                const active = () => isActive() && prewarmEpoch === epoch;
                if (active())
                  streamTransitionDeltaPreloads(
                    active,
                    pendingDeltaLinks,
                    profile
                  );
              })
              .catch(() => undefined);
          },
          { once: true }
        );
        link.addEventListener(
          'error',
          () => performance.mark?.('anonymous:authenticated-prewarm-failed'),
          { once: true }
        );
        performance.mark?.('anonymous:authenticated-prewarm-start');
        document.head.append(link);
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
