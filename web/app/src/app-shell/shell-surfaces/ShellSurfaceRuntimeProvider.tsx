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
import { bindShellSurfaceCommands, ShellSurfaceBridgeContext } from './bridge';
import { SurfaceMenuContext } from './menu-context';
import { createTriggerChannel } from './trigger-channel';
import { PluginShellSurfacesHost } from './PluginShellSurfacesHost';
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
  const channel = useMemo(
    () => ({ epoch, ...createTriggerChannel() }),
    [epoch]
  );
  const menu = useMemo(
    () => ({ surfaces, trigger: channel.trigger }),
    [surfaces, channel]
  );
  return (
    <SurfaceMenuContext.Provider value={menu}>
      {children}
      {surfaces.length > 0 && (
        <MountedSurfaces
          key={channel.epoch}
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
  const [spotlightTargetId, setSpotlightTarget] = useState<string | null>(null);
  const commands = useMemo(
    () => ({ navigate, setSpotlightTarget }),
    [navigate]
  );
  const bridge = useMemo(
    () => ({ ...commands, location: { pathname, search }, subscribeTrigger }),
    [pathname, search, commands, subscribeTrigger]
  );
  useLayoutEffect(() => bindShellSurfaceCommands(bridge), [bridge]);
  return (
    <ShellSurfaceBridgeContext.Provider value={bridge}>
      <PluginShellSurfacesHost surfaces={surfaces} />
      <ShellSpotlightOverlay targetId={spotlightTargetId} />
    </ShellSurfaceBridgeContext.Provider>
  );
}

function RoutedRuntime({ children }: PropsWithChildren) {
  const location = useRouterState({ select: (s) => s.location });
  const routerNavigate = useNavigate();
  const navigate = useCallback(
    (to: string) => routerNavigate({ href: to }),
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
