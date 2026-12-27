import { afterEach, expect, test, vi } from 'vitest';
import { QueryClient } from '@tanstack/react-query';
import { useAuthStore, resetAuthStore } from '../../../state/auth-store';
import { fetchCurrentSession } from '../../../features/auth/api/session';
import { watchSession } from '../session-recovery';
import { ApiClientError } from '@1flowbase/api-client/auth';
vi.mock('../../../features/auth/api/session', () => ({
  fetchCurrentSession: vi.fn()
}));
const session = vi.mocked(fetchCurrentSession);
const login = () =>
  useAuthStore
    .getState()
    .setAuthenticated({
      csrfToken: 'csrf',
      actor: {
        id: 'owner',
        account: 'owner',
        effective_display_role: 'root',
        current_workspace_id: 'ws'
      },
      me: null
    });
afterEach(() => {
  resetAuthStore();
  vi.resetAllMocks();
});
test.each([401, 403, 503])(
  'API rejection verifies session, only session 401 signs out: %i',
  async (status) => {
    login();
    const client = new QueryClient();
    const stop = watchSession(client);
    try {
      session.mockRejectedValue(
        new ApiClientError({ status, message: 'session' })
      );
      await client
        .fetchQuery({
          queryKey: ['protected'],
          queryFn: async () => {
            throw new ApiClientError({ status: 401, message: 'request' });
          }
        })
        .catch(() => {});
      expect(session).toHaveBeenCalledTimes(1);
      expect(useAuthStore.getState().sessionStatus).toBe(
        status === 401 ? 'anonymous' : 'authenticated'
      );
    } finally {
      stop();
    }
  }
);
test('resume joins an ongoing check; stale session rejection cannot clear a new login', async () => {
  login();
  let fail!: (error: Error) => void;
  session.mockReturnValue(
    new Promise((_, reject) => {
      fail = reject;
    })
  );
  const stop = watchSession(new QueryClient());
  try {
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(new Event('online'));
    expect(session).toHaveBeenCalledTimes(1);
    login();
    fail(new ApiClientError({ status: 401, message: 'old' }));
    await Promise.resolve();
    expect(useAuthStore.getState().sessionStatus).toBe('authenticated');
  } finally {
    stop();
  }
});

test('a rejected write is never replayed when verification fails offline', async () => {
  login();
  const client = new QueryClient();
  const stop = watchSession(client);
  try {
    session.mockRejectedValue(new TypeError('offline'));
    const mutationFn = vi
      .fn()
      .mockRejectedValue(
        new ApiClientError({ status: 401, message: 'request' })
      );
    await client
      .getMutationCache()
      .build(client, { mutationFn })
      .execute(undefined)
      .catch(() => {});
    expect(session).toHaveBeenCalledTimes(1);
    expect(mutationFn).toHaveBeenCalledTimes(1);
    expect(useAuthStore.getState().sessionStatus).toBe('authenticated');
  } finally {
    stop();
  }
});
