import { act, renderHook } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import type { PropsWithChildren } from 'react';

import {
  bindShellSurfaceCommands,
  EMPTY_SPOTLIGHT_STATE,
  ShellSurfaceBridgeContext
} from '../../../../../../app-shell/shell-surfaces/bridge';
import {
  useAuthStore,
  resetAuthStore
} from '../../../../../../state/auth-store';
import { patchUserPreferences } from '../../../../../../shared/user-preferences/user-preferences';
import { setPreferenceActor } from '../../../../../../test/fixtures/preference-auth';
import {
  navigate,
  spotlight,
  useShellLocation,
  useShellPreferences,
  useShellSpotlight,
  useShellTrigger,
  useShellAccess,
  useShellUiMode
} from '../runtime';

vi.mock('../../../../../../shared/user-preferences/user-preferences', () => ({
  patchUserPreferences: vi.fn()
}));
afterEach(() => {
  resetAuthStore();
  vi.clearAllMocks();
});

test('the mounted shell receives validated SPA and spotlight commands; trigger unsubscribes', async () => {
  const unsubscribe = vi.fn();
  const bridge = {
    location: { pathname: '/me', search: '?tab=x' },
    navigate: vi.fn(async () => {}),
    subscribeTrigger: vi.fn(() => unsubscribe),
    setSpotlightTarget: vi.fn(),
    setSpotlight: vi.fn(),
    spotlightState: EMPTY_SPOTLIGHT_STATE
  };
  const release = bindShellSurfaceCommands(bridge);
  const handler = vi.fn();
  const hook = renderHook(
    () => {
      useShellTrigger('p:s', handler);
      return { location: useShellLocation(), spot: useShellSpotlight() };
    },
    {
      wrapper: ({ children }: PropsWithChildren) => (
        <ShellSurfaceBridgeContext.Provider value={bridge}>
          {children}
        </ShellSurfaceBridgeContext.Provider>
      )
    }
  );
  try {
    expect(hook.result.current.location).toEqual(bridge.location);
    expect(hook.result.current.spot).toEqual(EMPTY_SPOTLIGHT_STATE);
    expect(bridge.subscribeTrigger).toHaveBeenCalledWith('p:s', handler);
    await expect(navigate('//evil.example')).rejects.toThrow();
    await navigate('/me#account');
    expect(bridge.navigate.mock.calls).toEqual([['/me#account']]);
    spotlight.highlight('topbar');
    spotlight.focus({ selector: 'button', textIncludes: 'Create', backdrop: true });
    spotlight.clear();
    expect(bridge.setSpotlightTarget.mock.calls).toEqual([['topbar'], [null]]);
    expect(bridge.setSpotlight.mock.calls).toEqual([
      [{ selector: 'button', textIncludes: 'Create', backdrop: true }]
    ]);
  } finally {
    hook.unmount();
    release();
  }
  expect(unsubscribe).toHaveBeenCalledTimes(1);
  await expect(navigate('/')).rejects.toThrow();
});

test('preferences wait for me, merge consecutive patches and publish the server response', async () => {
  setPreferenceActor({ role: 'root', permissions: [] });
  const me = useAuthStore.getState().me!;
  useAuthStore.setState({ me: null });
  const { result } = renderHook(() => useShellPreferences('guide'));
  expect(result.current.ready).toBe(false);
  await expect(result.current.patch({ done: true })).rejects.toThrow();
  act(() =>
    useAuthStore
      .getState()
      .setMe({ ...me, meta: { shell_extensions: { guide: { step: 1 } } } })
  );
  vi.mocked(patchUserPreferences).mockImplementation(async (meta) => ({
    ...me,
    meta
  }));
  await act(async () => {
    await Promise.all([
      result.current.patch({ step: 2 }),
      result.current.patch({ done: true })
    ]);
  });
  expect(patchUserPreferences).toHaveBeenLastCalledWith(
    { shell_extensions: { guide: { step: 2, done: true } } },
    'preference-csrf'
  );
  expect(result.current.value).toEqual({ step: 2, done: true });
});

test('access and design mode use the current actor and effective permissions', () => {
  setPreferenceActor({ role: 'member', permissions: [] });
  const { result } = renderHook(() => ({
    access: useShellAccess(),
    mode: useShellUiMode()
  }));
  expect(result.current.access).toMatchObject({
    userId: 'preference-user',
    workspaceId: 'workspace-1',
    activeRole: 'member',
    isRoot: false
  });
  expect(result.current.mode.canUseDesignMode).toBe(false);
  act(() => result.current.mode.setDesignMode(true));
  expect(result.current.mode.isDesignMode).toBe(false);
  act(() => setPreferenceActor({ role: 'root', permissions: [] }));
  expect(result.current.access.isRoot).toBe(true);
  expect(result.current.access.can('frontstage.page.design')).toBe(true);
  act(() => useAuthStore.setState(({ actor }) => ({
    actor: { ...actor!, effective_display_role: 'member', is_root: true }
  })));
  expect(result.current.access).toMatchObject({ activeRole: 'member', isRoot: true });
});
