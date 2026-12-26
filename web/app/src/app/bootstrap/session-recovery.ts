import type { QueryClient } from '@tanstack/react-query';
import { ApiClientError } from '@1flowbase/api-client/auth';
import { fetchCurrentSession } from '../../features/auth/api/session';
import { useAuthStore } from '../../state/auth-store';

// Only the session endpoint can expire the authenticated runtime. A failed
// query or mutation is a signal to check, never permission to replay a write.
export function watchSession(client: QueryClient, standalone = true) {
  let disposed = false;
  let flight:
    | { actor: unknown; epoch: number; result: Promise<boolean> }
    | undefined;
  let epoch = 0;
  function verify() {
    const { actor } = useAuthStore.getState();
    if (!actor || disposed) return Promise.resolve(false);
    if (flight?.actor === actor && flight.epoch === epoch) return flight.result;
    const result = check(epoch).finally(() => {
      if (flight?.result === result) flight = undefined;
    });
    flight = { actor, epoch, result };
    return result;
  }
  async function check(start: number) {
    const { actor, csrfToken } = useAuthStore.getState();
    if (!actor) return false;
    try {
      const session = await fetchCurrentSession();
      const current = useAuthStore.getState();
      if (
        disposed ||
        start !== epoch ||
        current.actor !== actor ||
        current.csrfToken !== csrfToken
      )
        return false;
      // A different active identity must bootstrap its own scoped caches.
      if (
        session.actor.id !== actor.id ||
        session.actor.current_workspace_id !== actor.current_workspace_id ||
        session.actor.effective_display_role !== actor.effective_display_role ||
        session.csrf_token !== csrfToken
      ) {
        window.location.reload();
        return false;
      }
      return true;
    } catch (error) {
      const current = useAuthStore.getState();
      if (
        !disposed &&
        start === epoch &&
        current.actor === actor &&
        current.csrfToken === csrfToken &&
        error instanceof ApiClientError &&
        error.status === 401
      ) {
        current.expireSession();
      }
      return false;
    }
  }
  function onError(error: unknown) {
    if (error instanceof ApiClientError && error.status === 401) void verify();
  }
  const queries = client.getQueryCache().subscribe((event) => {
    if (event.type === 'updated' && event.action.type === 'error')
      onError(event.action.error);
  });
  const mutations = client.getMutationCache().subscribe((event) => {
    if (event.type === 'updated' && event.action.type === 'error')
      onError(event.action.error);
  });
  const resume = () => {
    if (document.visibilityState === 'visible') void verify();
  };
  if (standalone) {
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('online', verify);
  }
  return Object.assign(
    () => {
      disposed = true;
      queries();
      mutations();
      document.removeEventListener('visibilitychange', resume);
      window.removeEventListener('online', verify);
    },
    {
      verify,
      networkChanged: () => {
        epoch++;
      }
    }
  );
}
