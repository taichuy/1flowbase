import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type PropsWithChildren
} from 'react';
import { useNavigate, useRouterState } from '@tanstack/react-router';
import { useQuery } from '@tanstack/react-query';
import {
  fetchConsoleShellSurfaces,
  type ConsoleShellSurfaceSummary
} from '@1flowbase/api-client';
import { shellSurfacesQueryKey } from '../../shared/api/shell-surfaces';
import { useAuthStore } from '../../state/auth-store';
import {
  selectNavigationQueryScope,
  navigationQueryStaleTime
} from '../../state/navigation-query-scope';
import {
  bindShellSurfaceCommands,
  EMPTY_SPOTLIGHT_STATE,
  ShellSurfaceBridgeContext,
  type ShellSpotlightRect,
  type ShellSpotlightSpec,
  type ShellSpotlightState
} from './bridge';
import { SurfaceMenuContext } from './menu-context';
import { createTriggerChannel } from './trigger-channel';
import { PluginShellSurfacesHost } from './PluginShellSurfacesHost';
import { clickSpotlightTarget, hoverSpotlightTarget, hasSpotlightTarget } from './spotlight-query';
import { ShellSpotlightOverlay } from './ShellSpotlightOverlay';

const empty: readonly ConsoleShellSurfaceSummary[] = [];
type LocationProps = {
  pathname: string;
  search: string;
  navigate: (to: string) => Promise<void>;
};

function Runtime({
  children,
  pathname,
  search,
  navigate
}: PropsWithChildren<LocationProps>) {
  const scope = useAuthStore(selectNavigationQueryScope);
  const authenticated = useAuthStore(
    (s) => s.sessionStatus === 'authenticated' && !!s.actor
  );
  const list = useQuery({
    queryKey: [...shellSurfacesQueryKey, scope],
    queryFn: ({ signal }) => fetchConsoleShellSurfaces(signal),
    enabled: authenticated,
    staleTime: navigationQueryStaleTime,
    retry: false
  });
  const surfaces = authenticated && list.isSuccess ? list.data.items : empty;
  const epoch = JSON.stringify([
    scope,
    surfaces.map((s) => [s.surface_id, s.plugin_version, s.source_sha256])
  ]);
  const channel = useMemo(createTriggerChannel, [epoch]);
  return (
    <SurfaceMenuContext.Provider value={{ surfaces, trigger: channel.trigger }}>
      {children}
      {surfaces.length > 0 && (
        <MountedSurfaces
          key={epoch}
          surfaces={surfaces}
          subscribeTrigger={channel.subscribe}
          pathname={pathname}
          search={search}
          navigate={navigate}
        />
      )}
    </SurfaceMenuContext.Provider>
  );
}

function MountedSurfaces({
  surfaces,
  subscribeTrigger,
  pathname,
  search,
  navigate
}: LocationProps & {
  surfaces: readonly ConsoleShellSurfaceSummary[];
  subscribeTrigger: ReturnType<typeof createTriggerChannel>['subscribe'];
}) {
  const [spotlightSpec, setSpotlightSpec] = useState<ShellSpotlightSpec | null>(
    null
  );
  const [spotlightState, setSpotlightState] = useState<ShellSpotlightState>(
    EMPTY_SPOTLIGHT_STATE
  );
  const setSpotlight = useCallback((spec: ShellSpotlightSpec | null) => {
    setSpotlightSpec(spec);
    if (!spec) {
      setSpotlightState((prev) =>
        prev.active ? { ...EMPTY_SPOTLIGHT_STATE, viewport: prev.viewport } : prev
      );
    } else {
      setSpotlightState((prev) => ({
        ...prev,
        active: true,
        backdrop: spec.backdrop === true
      }));
    }
  }, []);
  const setSpotlightTarget = useCallback(
    (targetId: string | null) => {
      setSpotlight(targetId ? { targetId } : null);
    },
    [setSpotlight]
  );
  const handleGeometryChange = useCallback(
    (
      found: boolean,
      rect: ShellSpotlightRect | null,
      viewport: { width: number; height: number }
    ) => {
      setSpotlightState((prev) => ({
        ...prev,
        active: true,
        found,
        rect,
        viewport
      }));
    },
    []
  );
  const handleTargetClick = useCallback(() => {
    setSpotlightState((prev) => ({
      ...prev,
      targetClickSeq: prev.targetClickSeq + 1
    }));
  }, []);
  const handleBackdropClick = useCallback(() => {
    setSpotlightState((prev) => ({
      ...prev,
      backdropClickSeq: prev.backdropClickSeq + 1
    }));
  }, []);
  const commands = useMemo(
    () => ({ navigate, setSpotlightTarget, setSpotlight, clickSpotlightTarget, hoverSpotlightTarget, hasSpotlightTarget }),
    [navigate, setSpotlightTarget, setSpotlight]
  );
  const bridge = useMemo(
    () => ({
      ...commands,
      location: { pathname, search },
      subscribeTrigger,
      spotlightState
    }),
    [pathname, search, commands, subscribeTrigger, spotlightState]
  );
  useLayoutEffect(() => bindShellSurfaceCommands(bridge), [bridge]);
  return (
    <ShellSurfaceBridgeContext.Provider value={bridge}>
      <PluginShellSurfacesHost surfaces={surfaces} />
      <ShellSpotlightOverlay
        spec={spotlightSpec}
        onGeometryChange={handleGeometryChange}
        onTargetClick={handleTargetClick}
        onBackdropClick={handleBackdropClick}
      />
    </ShellSurfaceBridgeContext.Provider>
  );
}

function RoutedRuntime({ children }: PropsWithChildren) {
  const location = useRouterState({ select: (s) => s.location });
  const routerNavigate = useNavigate();
  const navigate = useCallback(
    (to: string) => {
      const parsed = new URL(to, window.location.origin);
      const searchEntries = Array.from(parsed.searchParams.entries());
      const search =
        searchEntries.length > 0 ? Object.fromEntries(searchEntries) : {};
      return routerNavigate({
        to: parsed.pathname,
        search,
        hash: parsed.hash ? parsed.hash.slice(1) : undefined
      });
    },
    [routerNavigate]
  );
  return (
    <Runtime
      pathname={location.pathname}
      search={location.searchStr}
      navigate={navigate}
    >
      {children}
    </Runtime>
  );
}
function listen(handler: () => void) {
  window.addEventListener('popstate', handler);
  return () => window.removeEventListener('popstate', handler);
}
const browserHref = () => window.location.href;
async function browserNavigate(to: string) {
  window.history.pushState({}, '', to);
  window.dispatchEvent(new PopStateEvent('popstate'));
}
function BrowserRuntime({ children }: PropsWithChildren) {
  const location = new URL(useSyncExternalStore(listen, browserHref));
  return (
    <Runtime
      pathname={location.pathname}
      search={location.search}
      navigate={browserNavigate}
    >
      {children}
    </Runtime>
  );
}
export function ShellSurfaceRuntimeProvider({
  children,
  routed
}: PropsWithChildren<{ routed?: boolean }>) {
  return routed ? (
    <RoutedRuntime>{children}</RoutedRuntime>
  ) : (
    <BrowserRuntime>{children}</BrowserRuntime>
  );
}
