import {
  takeDocumentSessionDiscovery,
  discardDocumentSessionDiscovery
} from './document-start-discovery';
import type { AuthSnapshot } from '../../../state/auth-store';
import { fetchCurrentMe, fetchCurrentSession } from './session';

export type AuthSessionDiscovery =
  | { status: 'authenticated'; snapshot: AuthSnapshot }
  | { status: 'anonymous' }
  | { status: 'unavailable' };

let discoveryFlight: Promise<AuthSessionDiscovery> | undefined;
let startupGeneration = 0;

// Snapshot storage and console requests are not part of anonymous discovery.
// Start them alongside shell loading; a discovery reset retires a pending module import.
export function prepareConsoleStartup(snapshot: AuthSnapshot, path?: string) {
  if (import.meta.env.VITEST) return;
  const generation = ++startupGeneration;
  void import('./early-console-startup-flight')
    .then((flight) => {
      if (generation === startupGeneration)
        flight.startEarlyConsoleStartupFlight(snapshot, path);
    })
    .catch(() => undefined);
}

let resetPrewarmCallback: (() => void) | undefined;

export function startAuthSessionDiscovery(): Promise<AuthSessionDiscovery> {
  discoveryFlight ??= discoverAuthSession();
  return discoveryFlight;
}

export function resetAuthSessionDiscovery() {
  discoveryFlight = undefined;
  resetPrewarmCallback?.();
  const generation = ++startupGeneration;
  void import('./early-console-startup-flight')
    .then((flight) => {
      if (generation === startupGeneration)
        flight.clearEarlyConsoleStartupState();
    })
    .catch(() => undefined);
  discardDocumentSessionDiscovery();
}

function finishAuthenticated(
  session: Awaited<ReturnType<typeof fetchCurrentSession>>,
  me: Awaited<ReturnType<typeof fetchCurrentMe>>
): AuthSessionDiscovery {
  const snapshot: AuthSnapshot = {
    csrfToken: session.csrf_token,
    actor: session.actor,
    me,
    availableRoles: session.available_roles
  };
  if (!import.meta.env.VITEST) {
    prepareConsoleStartup(snapshot);
    void Promise.all([
      import('../../../app/bootstrap/frontstage-startup-prefetch').then((m) => {
        resetPrewarmCallback = m.discardPrewarmedAuthenticatedQueryClient;
        m.prewarmAuthenticatedStartup(snapshot);
      }),
      import('../../../app/bootstrap/AuthenticatedStartup')
    ]).catch(() => undefined);
  }
  return { status: 'authenticated', snapshot };
}

function isUnauthorizedError(error: unknown) {
  return (
    typeof error === 'object' &&
    error !== null &&
    'status' in error &&
    error.status === 401
  );
}

async function discoverAuthSession(): Promise<AuthSessionDiscovery> {
  try {
    const docSession = takeDocumentSessionDiscovery();
    if (
      typeof window !== 'undefined' &&
      /^\/sign-in\/?$/u.test(window.location.pathname)
    ) {
      const session = await (docSession ?? fetchCurrentSession());
      if (!session) return { status: 'unavailable' };
      const me = await fetchCurrentMe();
      return me ? finishAuthenticated(session, me) : { status: 'unavailable' };
    }
    const [sRes, mRes] = await Promise.allSettled([
      docSession ?? Promise.resolve().then(() => fetchCurrentSession()),
      Promise.resolve().then(() => fetchCurrentMe())
    ]);
    if (sRes.status === 'rejected' || mRes.status === 'rejected') {
      return [sRes, mRes].some(
        (r) => r.status === 'rejected' && isUnauthorizedError(r.reason)
      )
        ? { status: 'anonymous' }
        : { status: 'unavailable' };
    }
    if (!sRes.value || !mRes.value) return { status: 'unavailable' };
    return finishAuthenticated(sRes.value, mRes.value);
  } catch (error) {
    return isUnauthorizedError(error)
      ? { status: 'anonymous' }
      : { status: 'unavailable' };
  }
}
