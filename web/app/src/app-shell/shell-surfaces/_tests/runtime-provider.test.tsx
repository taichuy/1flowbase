import { act, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { useEffect } from 'react';
import { expect, test, vi } from 'vitest';
import {
  fetchConsoleShellSurfaces,
  type ConsoleShellSurfaceSummary
} from '@1flowbase/api-client';
import { ApplicationBootBoundary } from '../../../app/ApplicationBootBoundary';
import { useAuthStore } from '../../../state/auth-store';
import * as bridge from '../bridge';
import { ShellSurfaceRuntimeProvider } from '../ShellSurfaceRuntimeProvider';
import { setPreferenceActor } from '../../../test/fixtures/preference-auth';
import { shellSurfacesQueryKey } from '../../../shared/api/shell-surfaces';
import { useSurfaceMenu } from '../menu-context';
import {
  navigate,
  spotlight,
  useShellLocation,
  useShellSpotlight
} from '../../../features/frontstage/lib/native-modules/shell-surfaces/runtime';

vi.mock('@1flowbase/api-client', () => ({
  fetchConsoleShellSurfaces: vi.fn()
}));
vi.mock('../PluginShellSurfacesHost', () => ({
  PluginShellSurfacesHost: ({ surfaces }: { surfaces: ConsoleShellSurfaceSummary[] }) =>
    surfaces.some((surface) => surface.surface_id === 'fixture:clear-on-unmount')
      ? <ExtensionProbe />
      : null
}));

const clearOnUnmount = vi.fn(() => spotlight.clear());

function ExtensionProbe() {
  const { pathname, search } = useShellLocation();
  useEffect(() => () => clearOnUnmount(), []);
  return <output>Extension mounted at {pathname}{search}</output>;
}

function SpotlightProbe() {
  const { active } = useShellSpotlight();
  return <output>Spotlight {active ? 'active' : 'inactive'}</output>;
}

function Probe() {
  return (
    <output>
      {useSurfaceMenu()
        .surfaces.map((s) => s.surface_id)
        .join(',')}
    </output>
  );
}
const surface: ConsoleShellSurfaceSummary = {
  surface_id: 'fixture:one',
  plugin_code: 'fixture',
  plugin_version: '1',
  title: 'One',
  contribution_code: 'one',
  source_sha256: 'test',
  slot: 'global_overlay'
};

test('fetches only when authenticated; a role switch removes the previous list before the next list resolves', async () => {
  setPreferenceActor(null);
  vi.mocked(fetchConsoleShellSurfaces)
    .mockResolvedValueOnce({ items: [surface] })
    .mockImplementation(() => new Promise(() => {}));
  const client = new QueryClient();
  const view = render(
    <QueryClientProvider client={client}>
      <ShellSurfaceRuntimeProvider>
        <Probe />
      </ShellSurfaceRuntimeProvider>
    </QueryClientProvider>
  );
  try {
    expect(fetchConsoleShellSurfaces).not.toHaveBeenCalled();
    act(() => setPreferenceActor({ role: 'admin', permissions: [] }));
    expect(await screen.findByText('fixture:one')).toBeVisible();
    act(() => setPreferenceActor({ role: 'member', permissions: [] }));
    expect(screen.queryByText('fixture:one')).not.toBeInTheDocument();
    await waitFor(() =>
      expect(fetchConsoleShellSurfaces).toHaveBeenCalledTimes(2)
    );
  } finally {
    view.unmount();
    client.clear();
    setPreferenceActor(null);
  }
});

test('extension lifecycle invalidation removes a disabled contribution without waiting for staleTime', async () => {
  setPreferenceActor({ role: 'admin', permissions: [] });
  vi.mocked(fetchConsoleShellSurfaces)
    .mockReset()
    .mockResolvedValueOnce({ items: [surface] })
    .mockResolvedValue({ items: [] });
  const client = new QueryClient();
  const view = render(
    <QueryClientProvider client={client}>
      <ShellSurfaceRuntimeProvider>
        <Probe />
        <SpotlightProbe />
      </ShellSurfaceRuntimeProvider>
    </QueryClientProvider>
  );
  try {
    expect(await screen.findByText('fixture:one')).toBeVisible();
    act(() => spotlight.highlight('old-surface-target'));
    expect(screen.getByText('Spotlight active')).toBeVisible();
    await act(() =>
      client.invalidateQueries({ queryKey: shellSurfacesQueryKey })
    );
    await waitFor(() => expect(screen.queryByText('fixture:one')).not.toBeInTheDocument());
    expect(screen.getByText('Spotlight inactive')).toBeVisible();
    expect(fetchConsoleShellSurfaces).toHaveBeenCalledTimes(2);
  } finally {
    view.unmount();
    client.clear();
    setPreferenceActor(null);
  }
});

test('logout unmounts the shell safely before extension cleanup and late spotlight commands', async () => {
  clearOnUnmount.mockClear();
  setPreferenceActor({ role: 'admin', permissions: [] });
  vi.mocked(fetchConsoleShellSurfaces).mockReset().mockResolvedValue({
    items: [{ ...surface, surface_id: 'fixture:clear-on-unmount' }]
  });
  const client = new QueryClient();
  const view = render(
    <ApplicationBootBoundary>
      <QueryClientProvider client={client}>
        <ShellSurfaceRuntimeProvider />
      </QueryClientProvider>
    </ApplicationBootBoundary>
  );
  try {
    expect(await screen.findByText(/^Extension mounted at /)).toBeVisible();
    const lateCommands = Promise.resolve().then(() => {
      const query = { selector: 'button' };
      spotlight.focus({ ...query, backdrop: true });
      spotlight.highlight('topbar');
      return [spotlight.exists(query), spotlight.click(query), spotlight.hover(query)];
    });
    view.rerender(
      <ApplicationBootBoundary><button>Sign in</button></ApplicationBootBoundary>
    );
    expect(clearOnUnmount).toHaveBeenCalledOnce();
    await expect(lateCommands).resolves.toEqual([false, false, false]);
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeVisible();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  } finally {
    view.unmount();
    client.clear();
    setPreferenceActor(null);
  }
});

test('a policy scope change clears spotlight while the next surface list is pending, without releasing commands', async () => {
  clearOnUnmount.mockClear();
  setPreferenceActor({ role: 'admin', permissions: [] });
  const extension = { ...surface, surface_id: 'fixture:clear-on-unmount' };
  let resolveNext!: (value: { items: ConsoleShellSurfaceSummary[] }) => void;
  const next = new Promise<{ items: ConsoleShellSurfaceSummary[] }>((resolve) => {
    resolveNext = resolve;
  });
  vi.mocked(fetchConsoleShellSurfaces).mockReset()
    .mockResolvedValueOnce({ items: [extension] })
    .mockReturnValueOnce(next);
  const client = new QueryClient();
  const bind = vi.spyOn(bridge, 'bindShellSurfaceCommands');
  const view = render(
    <QueryClientProvider client={client}>
      <ShellSurfaceRuntimeProvider>
        <SpotlightProbe />
        <button>Shell action</button>
      </ShellSurfaceRuntimeProvider>
    </QueryClientProvider>
  );
  try {
    expect(await screen.findByText(/^Extension mounted at /)).toBeVisible();
    act(() => spotlight.focus({ selector: 'button', backdrop: true }));
    expect(screen.getByText('Spotlight active')).toBeVisible();
    expect(document.querySelector('[data-shell-spotlight-el]')).not.toBeNull();
    act(() => {
      const me = useAuthStore.getState().me!;
      useAuthStore.setState({ me: { ...me, policy_fingerprint: 'next-policy' } });
    });
    expect(screen.queryByText(/^Extension mounted at /)).not.toBeInTheDocument();
    expect(clearOnUnmount).toHaveBeenCalledOnce();
    expect(screen.getByText('Spotlight inactive')).toBeVisible();
    expect(document.querySelector('[data-shell-spotlight-el]')).toBeNull();
    expect(spotlight.exists({ selector: 'button' })).toBe(true);
    act(() => spotlight.highlight('shell-action'));
    expect(screen.getByText('Spotlight active')).toBeVisible();
    resolveNext({ items: [extension] });
    expect(await screen.findByText(/^Extension mounted at /)).toBeVisible();
    expect(screen.getByText('Spotlight inactive')).toBeVisible();
    expect(bind).toHaveBeenCalledOnce();
  } finally {
    view.unmount();
    client.clear();
    setPreferenceActor(null);
    bind.mockRestore();
  }
});

test('pathname, search and spotlight updates leave the same command binding in place', async () => {
  setPreferenceActor({ role: 'admin', permissions: [] });
  vi.mocked(fetchConsoleShellSurfaces).mockReset().mockResolvedValue({
    items: [{ ...surface, surface_id: 'fixture:clear-on-unmount' }]
  });
  const href = window.location.href;
  const bind = vi.spyOn(bridge, 'bindShellSurfaceCommands');
  const client = new QueryClient();
  const view = render(
    <QueryClientProvider client={client}>
      <ShellSurfaceRuntimeProvider>
        <button data-guide-target="route-action">Route action</button>
      </ShellSurfaceRuntimeProvider>
    </QueryClientProvider>
  );
  try {
    expect(await screen.findByText(/^Extension mounted at /)).toBeVisible();
    const target = screen.getByRole('button', { name: 'Route action' });
    const rect = vi.spyOn(target, 'getBoundingClientRect');
    rect.mockReturnValue(new DOMRect(20, 60, 80, 24));
    act(() => spotlight.highlight('route-action'));
    const ring = document.querySelector('.shell-surface-spotlight');
    expect(ring).toHaveStyle({ left: '20px' });
    rect.mockReturnValue(new DOMRect(40, 60, 80, 24));
    act(() => window.dispatchEvent(new Event('resize')));
    expect(ring).toHaveStyle({ left: '40px' });
    await act(() => navigate('/next-shell-page?tab=updated'));
    expect(screen.getByText('Extension mounted at /next-shell-page?tab=updated')).toBeVisible();
    expect(bind).toHaveBeenCalledOnce();
  } finally {
    view.unmount();
    client.clear();
    setPreferenceActor(null);
    bind.mockRestore();
    window.history.replaceState(null, '', href);
  }
});
