import { StrictMode } from 'react';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import { SessionNotice } from '../SessionNotice';

afterEach(() => {
  vi.useRealTimers();
  resetAuthStore();
});

test('expiry feedback lasts three seconds without consuming the return path', () => {
  vi.useFakeTimers();
  window.history.replaceState(null, '', '/me?tab=profile');
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf',
    me: null,
    actor: {
      id: 'user',
      account: 'root',
      effective_display_role: 'member',
      current_workspace_id: 'workspace'
    }
  });
  useAuthStore.getState().expireSession();
  render(
    <StrictMode>
      <SessionNotice />
    </StrictMode>
  );
  act(() => vi.advanceTimersByTime(2999));
  expect(screen.getByRole('status')).toHaveTextContent(
    /登录已过期|Session expired/
  );
  act(() => vi.advanceTimersByTime(1));
  expect(screen.queryByRole('status')).not.toBeInTheDocument();
  expect(useAuthStore.getState().expired).toEqual({
    actorId: 'user',
    workspaceId: 'workspace',
    path: '/me?tab=profile'
  });
});

test.each(['pointerdown', 'keydown', 'wheel', 'scroll', 'click'])(
  'dismisses on %s without swallowing input or replaying',
  (type) => {
    useAuthStore.getState().setAnonymous();
    const view = render(<SessionNotice />);
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    act(() => useAuthStore.getState().setAnonymous('signed_out'));
    expect(screen.getByRole('status')).toHaveTextContent(
      /已退出登录|Signed out/
    );
    expect(
      fireEvent(document.body, new Event(type, { cancelable: true }))
    ).toBe(true);
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    view.unmount();
    render(<SessionNotice />);
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  }
);
