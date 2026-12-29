import authenticatedRuntimeUrl from 'virtual:1flowbase-authenticated-preload';
import type { RuntimeConcurrencyProfile } from '../../../shared/utils/runtime-concurrency-profile';
import { canPrefetchPublicAuth } from './public-auth-loading';
import { createLowPriorityPreload, hasModulePreload } from './preload-link';

export function preloadAuthenticatedRuntime(
  isActive: () => boolean,
  pendingDeltaLinks: Set<HTMLLinkElement>,
  profile: RuntimeConcurrencyProfile
): void {
  const link = createLowPriorityPreload(authenticatedRuntimeUrl);
  if (hasModulePreload(link.href)) return;
  link.addEventListener(
    'load',
    () => {
      performance.mark?.('anonymous:authenticated-prewarm-end');
      if (isActive())
        streamTransitionDeltaPreloads(isActive, pendingDeltaLinks, profile);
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
}

function prioritizeActiveLocaleInQueue(queue: readonly string[]): string[] {
  const docLang = document.documentElement.lang;
  const rawLang =
    docLang && !/^en$/iu.test(docLang)
      ? docLang
      : navigator.language || docLang;
  const inactiveRe = /^en\b/iu.test(rawLang)
    ? /\/i18n-shell-zh-[^/]+\.js$/u
    : /\/i18n-shell-en-[^/]+\.js$/u;
  const primary: string[] = [];
  const tail: string[] = [];
  let inTail = false;
  for (const href of queue) {
    if (inactiveRe.test(href)) continue;
    inTail ||= /\/(?:frontstage-canvas|native-host)-/u.test(href);
    (inTail ? tail : primary).push(href);
  }
  return primary.concat(tail);
}

function streamTransitionDeltaPreloads(
  isActive: () => boolean,
  pendingDeltaLinks: Set<HTMLLinkElement>,
  profile: RuntimeConcurrencyProfile
): void {
  if (typeof window.fetch !== 'function') return;
  void window
    .fetch('/authenticated-prewarm.json', { credentials: 'same-origin' })
    .then((res) => (res.ok && isActive() ? res.json() : null))
    .then((manifest: { files?: readonly string[] } | null) => {
      if (!isActive() || !Array.isArray(manifest?.files)) return;
      const seen = new Set<string>();
      const rawQueue: string[] = [];
      for (const f of manifest.files) {
        if (f.endsWith('.js') && !seen.has(f)) {
          seen.add(f);
          rawQueue.push(`/${f.replace(/^\/+/u, '')}`);
        }
      }
      const ordered = prioritizeActiveLocaleInQueue(rawQueue);
      let cursor = 0;
      let inFlight = 0;
      const limit = Math.max(1, profile.prewarmConcurrencyLimit);
      const pump = () => {
        while (
          inFlight < limit &&
          cursor < ordered.length &&
          isActive() &&
          canPrefetchPublicAuth()
        ) {
          const href = ordered[cursor++]!;
          if (hasModulePreload(new URL(href, document.baseURI).href)) continue;
          inFlight += 1;
          const link = createLowPriorityPreload(href);
          pendingDeltaLinks.add(link);
          link.onload = link.onerror = () => {
            pendingDeltaLinks.delete(link);
            inFlight = Math.max(0, inFlight - 1);
            pump();
          };
          document.head.append(link);
        }
      };
      pump();
    })
    .catch(() => undefined);
}
