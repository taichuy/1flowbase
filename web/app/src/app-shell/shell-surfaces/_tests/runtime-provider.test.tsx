import { act, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { expect, test, vi } from 'vitest';
import {
  fetchConsoleShellSurfaces,
  type ConsoleShellSurfaceSummary
} from '@1flowbase/api-client';
import { ShellSurfaceRuntimeProvider } from '../ShellSurfaceRuntimeProvider';
import { setPreferenceActor } from '../../../test/fixtures/preference-auth';
import { shellSurfacesQueryKey } from '../../../shared/api/shell-surfaces';
import { useSurfaceMenu } from '../menu-context';

vi.mock('@1flowbase/api-client', () => ({
  fetchConsoleShellSurfaces: vi.fn()
}));
vi.mock('../PluginShellSurfacesHost', () => ({
  PluginShellSurfacesHost: () => null
}));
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
      </ShellSurfaceRuntimeProvider>
    </QueryClientProvider>
  );
  try {
    expect(await screen.findByText('fixture:one')).toBeVisible();
    await act(() =>
      client.invalidateQueries({ queryKey: shellSurfacesQueryKey })
    );
    await waitFor(() => expect(screen.queryByText('fixture:one')).not.toBeInTheDocument());
    expect(fetchConsoleShellSurfaces).toHaveBeenCalledTimes(2);
  } finally {
    view.unmount();
    client.clear();
    setPreferenceActor(null);
  }
});
