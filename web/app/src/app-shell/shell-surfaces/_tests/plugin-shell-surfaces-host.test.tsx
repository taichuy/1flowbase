import { render, screen, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import type { ConsoleShellSurfaceSummary } from '@1flowbase/api-client';
import { PluginShellSurfacesHost } from '../PluginShellSurfacesHost';

const { loaded } = vi.hoisted(() => ({ loaded: vi.fn() }));
vi.mock('../PublishedShellSurface', () => {
  loaded();
  return {
    default: ({ surface }: { surface: ConsoleShellSurfaceSummary }) => {
      if (surface.surface_id === 'test:bad') throw new Error('fixture');
      return <div>{surface.title}</div>;
    }
  };
});
const surface: ConsoleShellSurfaceSummary = {
  surface_id: 'test:ok',
  title: 'Healthy overlay',
  plugin_code: 'test',
  plugin_version: '1',
  contribution_code: 'ok',
  slot: 'global_overlay',
  source_sha256: 'a'
};

test('loads only on demand and isolates a failed surface from the shell and its sibling', async () => {
  const frame = (surfaces: ConsoleShellSurfaceSummary[]) => (
    <>
      <main>Shell</main>
      <PluginShellSurfacesHost surfaces={surfaces} />
    </>
  );
  const view = render(frame([]));
  expect(loaded).not.toHaveBeenCalled();
  view.rerender(frame([{ ...surface, surface_id: 'test:bad' }, surface]));
  expect(screen.getByText('Shell')).toBeVisible();
  await waitFor(() =>
    expect(screen.getByText('Healthy overlay')).toBeVisible()
  );
  expect(screen.getByText('Shell')).toBeVisible();
  view.rerender(frame([]));
  expect(screen.queryByText('Healthy overlay')).not.toBeInTheDocument();
});
