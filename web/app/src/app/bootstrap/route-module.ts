import { importBrowserModule } from '../../shared/code-block/fetched-modules/browser-import';
import { matchesModuleLoadError } from './dev-module-recovery';

// The browser module map shares one URL across prefetch, React replays and
// concurrent renders. Only a deliberate retry should create another URL.
let retryEpoch = 0;

export function resetRouteModuleRetry() {
  retryEpoch++;
}

export function retryRouteModule(owner: string, path: string) {
  const epoch = retryEpoch;
  return (error: unknown) => {
    if (
      !import.meta.env.DEV ||
      !matchesModuleLoadError(error) ||
      navigator.onLine === false
    ) {
      throw error;
    }
    // Never import a URL from an exception. Use the registered entry only.
    const entry = new URL(`${path}.tsx`, owner);
    if (entry.origin !== window.location.origin) throw error;
    entry.searchParams.set('route-retry', String(epoch));
    return importBrowserModule(entry.href);
  };
}
