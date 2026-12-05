import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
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
  const channel = useMemo(
    () => ({ epoch, ...createTriggerChannel() }),
    [epoch]
  );
  const menu = useMemo(
    () => ({ surfaces, trigger: channel.trigger }),
    [surfaces, channel]
  );
  const epochRef = useRef(channel.epoch);
  useLayoutEffect(() => {
    epochRef.current = channel.epoch;
  }, [channel.epoch]);
  const [spotlightRecord, setSpotlightRecord] = useState<{
    epoch: string;
    spec: ShellSpotlightSpec | null;
    state: ShellSpotlightState;
  }>(() => ({
    epoch: channel.epoch,
    spec: null,
    state: EMPTY_SPOTLIGHT_STATE
  }));
  const spotlightSpec =
    spotlightRecord.epoch === channel.epoch ? spotlightRecord.spec : null;
  const spotlightState =
    spotlightRecord.epoch === channel.epoch
      ? spotlightRecord.state
      : EMPTY_SPOTLIGHT_STATE;
  const setSpotlight = useCallback((spec: ShellSpotlightSpec | null) => {
    const activeEpoch = epochRef.current;
    setSpotlightRecord((prev) => {
      const baseState =
        prev.epoch === activeEpoch ? prev.state : EMPTY_SPOTLIGHT_STATE;
      return {
        epoch: activeEpoch,
        spec,
        state: !spec
          ? baseState.active
            ? { ...EMPTY_SPOTLIGHT_STATE, viewport: baseState.viewport }
            : baseState
          : {
              ...baseState,
              active: true,
              backdrop: spec.backdrop === true
            }
      };
    });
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
      const activeEpoch = epochRef.current;
      setSpotlightRecord((prev) => {
        const baseState =
          prev.epoch === activeEpoch ? prev.state : EMPTY_SPOTLIGHT_STATE;
        return {
          epoch: activeEpoch,
          spec: prev.epoch === activeEpoch ? prev.spec : null,
          state: {
            ...baseState,
            active: true,
            found,
            rect,
            viewport
          }
        };
      });
    },
    []
  );
  const handleTargetClick = useCallback(() => {
    const activeEpoch = epochRef.current;
    setSpotlightRecord((prev) => {
      const baseState =
        prev.epoch === activeEpoch ? prev.state : EMPTY_SPOTLIGHT_STATE;
      return {
        epoch: activeEpoch,
        spec: prev.epoch === activeEpoch ? prev.spec : null,
        state: {
          ...baseState,
          targetClickSeq: baseState.targetClickSeq + 1
        }
      };
    });
  }, []);
  const handleBackdropClick = useCallback(() => {
    const activeEpoch = epochRef.current;
    setSpotlightRecord((prev) => {
      const baseState =
        prev.epoch === activeEpoch ? prev.state : EMPTY_SPOTLIGHT_STATE;
      return {
        epoch: activeEpoch,
        spec: prev.epoch === activeEpoch ? prev.spec : null,
        state: {
          ...baseState,
          backdropClickSeq: baseState.backdropClickSeq + 1
        }
      };
    });
  }, []);
  const commands = useMemo(
    () => ({
      navigate,
      setSpotlightTarget,
      setSpotlight,
      clickSpotlightTarget,
      hoverSpotlightTarget,
      hasSpotlightTarget
    }),
    [navigate, setSpotlightTarget, setSpotlight]
  );
  const bridge = useMemo(
    () => ({
      ...commands,
      location: { pathname, search },
      subscribeTrigger: channel.subscribe,
      spotlightState
    }),
    [commands, pathname, search, channel, spotlightState]
  );
  useLayoutEffect(() => bindShellSurfaceCommands(commands), [commands]);

  return (
    <ShellSurfaceBridgeContext.Provider value={bridge}>
      <SurfaceMenuContext.Provider value={menu}>
        {children}
        {surfaces.length > 0 && (
          <PluginShellSurfacesHost key={channel.epoch} surfaces={surfaces} />
        )}
        <ShellSpotlightOverlay
          spec={spotlightSpec}
          onGeometryChange={handleGeometryChange}
          onTargetClick={handleTargetClick}
          onBackdropClick={handleBackdropClick}
        />
      </SurfaceMenuContext.Provider>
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
