import { Component, lazy, Suspense, type PropsWithChildren } from 'react';
import type { ConsoleShellSurfaceSummary } from '@1flowbase/api-client';

const LazySurface = lazy(() => import('./PublishedShellSurface'));

class SurfaceBoundary extends Component<
  PropsWithChildren,
  { failed: boolean }
> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? null : this.props.children;
  }
}

export function PluginShellSurfacesHost({
  surfaces
}: {
  surfaces: readonly ConsoleShellSurfaceSummary[];
}) {
  return surfaces.map((surface) =>
    surface.slot === 'global_overlay' ? (
      <SurfaceBoundary
        key={JSON.stringify([
          surface.surface_id,
          surface.plugin_version,
          surface.source_sha256
        ])}
      >
        <Suspense fallback={null}>
          <LazySurface surface={surface} />
        </Suspense>
      </SurfaceBoundary>
    ) : null
  );
}
