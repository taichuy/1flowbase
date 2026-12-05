import { act, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

const sessionApi = vi.hoisted(() => ({
  fetchCurrentSession: vi.fn(),
  fetchCurrentMe: vi.fn()
}));

const runtimeBehavior = vi.hoisted(() => ({
  throwInAnonymous: false
}));

vi.mock('../../features/auth/api/session', () => sessionApi);

vi.mock('../AnonymousAppRuntime', () => ({
  AnonymousAppRuntime: () => {
    if (runtimeBehavior.throwInAnonymous) {
      throw new Error('anonymous runtime crash');
    }
    return <div data-testid="anonymous-runtime-surface" />;
  }
}));

vi.mock('../bootstrap/AuthenticatedStartup', () => ({
  AuthenticatedStartup: () => (
    <div data-testid="authenticated-runtime-surface" />
  )
}));

import { resetAuthSessionDiscovery } from '../../features/auth/api/auth-session-discovery';
import {
  resetAuthStore,
  useAuthStore,
  type AuthSnapshot
} from '../../state/auth-store';
import { App } from '../App';

const AUTH_SNAPSHOT: AuthSnapshot = {
  csrfToken: 'csrf-token-1',
  actor: {
    id: 'user-1',
    account: 'root',
    effective_display_role: 'root',
    current_workspace_id: 'workspace-1'
  },
  me: {
    id: 'user-1',
    account: 'root',
    email: 'root@example.com',
    phone: null,
    nickname: 'Root',
    name: 'Root',
    avatar_url: null,
    introduction: '',
    effective_display_role: 'root',
    policy_fingerprint: 'fp-1'
  },
  availableRoles: [{ code: 'root', name: 'Root', scope_kind: 'system' }]
};

describe('App in-SPA session transitions with unmocked AuthBootstrap', () => {
  beforeEach(() => {
    window.history.pushState({}, '', '/sign-in');
    runtimeBehavior.throwInAnonymous = false;
    sessionApi.fetchCurrentSession.mockReset();
    sessionApi.fetchCurrentMe.mockReset();
    resetAuthSessionDiscovery();
    resetAuthStore();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  test('in-SPA sign-in after anonymous boot is not overwritten by initial discoveryFlight', async () => {
    sessionApi.fetchCurrentSession.mockRejectedValue({ status: 401 });

    render(<App />);
    expect(
      await screen.findByTestId('anonymous-runtime-surface')
    ).toBeVisible();
    expect(useAuthStore.getState().sessionStatus).toBe('anonymous');

    act(() => {
      useAuthStore.getState().setAuthenticated(AUTH_SNAPSHOT);
    });

    expect(
      await screen.findByTestId('authenticated-runtime-surface')
    ).toBeVisible();
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(useAuthStore.getState().sessionStatus).toBe('authenticated');
    expect(screen.getByTestId('authenticated-runtime-surface')).toBeVisible();
    expect(sessionApi.fetchCurrentSession).toHaveBeenCalledTimes(1);
  });

  test('in-SPA sign-out after authenticated boot is not overwritten by initial discoveryFlight', async () => {
    window.history.pushState({}, '', '/');
    sessionApi.fetchCurrentSession.mockResolvedValue({
      actor: AUTH_SNAPSHOT.actor,
      session: {
        id: 'session-1',
        user_id: 'user-1',
        tenant_id: 'tenant-1',
        current_workspace_id: 'workspace-1',
        active_role_code: 'root'
      },
      available_roles: AUTH_SNAPSHOT.availableRoles,
      policy_fingerprint: 'fp-1',
      csrf_token: AUTH_SNAPSHOT.csrfToken,
      cookie_name: 'flowbase_console_session'
    });
    sessionApi.fetchCurrentMe.mockResolvedValue(AUTH_SNAPSHOT.me);

    render(<App />);
    expect(
      await screen.findByTestId('authenticated-runtime-surface')
    ).toBeVisible();
    expect(useAuthStore.getState().sessionStatus).toBe('authenticated');

    act(() => {
      useAuthStore.getState().setAnonymous();
    });

    expect(
      await screen.findByTestId('anonymous-runtime-surface')
    ).toBeVisible();
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(useAuthStore.getState().sessionStatus).toBe('anonymous');
    expect(screen.getByTestId('anonymous-runtime-surface')).toBeVisible();
    expect(sessionApi.fetchCurrentSession).toHaveBeenCalledTimes(1);
  });

  test('resets inner runtime error boundary across anonymous -> authenticated transition without remounting AuthBootstrap', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    runtimeBehavior.throwInAnonymous = true;
    sessionApi.fetchCurrentSession.mockRejectedValue({ status: 401 });

    render(<App />);
    expect(await screen.findByRole('alert')).toBeVisible();

    act(() => {
      useAuthStore.getState().setAuthenticated(AUTH_SNAPSHOT);
    });

    expect(
      await screen.findByTestId('authenticated-runtime-surface')
    ).toBeVisible();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(useAuthStore.getState().sessionStatus).toBe('authenticated');
  });
});
