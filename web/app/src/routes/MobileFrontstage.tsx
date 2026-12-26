import { LoadingState } from '../shared/ui/loading-state/LoadingState';
import {
  Suspense,
  createContext,
  useLayoutEffect,
  useRef,
  type ComponentType,
  type ReactNode
} from 'react';
import { Outlet, useRouterState } from '@tanstack/react-router';
import { useAuthStore } from '../state/auth-store';
import { selectNavigationQueryScope } from '../state/navigation-query-scope';
import { FrontstageRuntimeActivityContext } from '../features/frontstage/lib/page-canvas/runtime-activity';
import {
  FRONTSTAGE_SLUG_PAGE_PATH,
  FRONTSTAGE_SLUG_PAGE_TAB_PATH
} from './route-config';

export const MobileHomePath = createContext('/');

type Target = { slug: string; pageId: string; tabRef?: string };

// Only keep ordinary frontstage pages behind dock routes. Block deep links,
// settings and all other routes still belong to their normal router outlet.
export function MobileFrontstage({
  Page,
  children
}: {
  Page: ComponentType<Target>;
  children: (content: ReactNode) => ReactNode;
}) {
  const scope = useAuthStore(selectNavigationQueryScope);
  const session = useAuthStore((s) => s.csrfToken);
  const route = useRouterState({
    select: (state) => {
      const match = state.matches.at(-1);
      const path = match?.pathname ?? state.location.pathname;
      const profile = /^\/me\/?$/.test(path);
      const params = match?.params as Partial<Target> | undefined;
      const target =
        (match?.fullPath === FRONTSTAGE_SLUG_PAGE_PATH ||
          match?.fullPath === FRONTSTAGE_SLUG_PAGE_TAB_PATH) &&
        match.status === 'success' &&
        params?.slug &&
        params.pageId
          ? { slug: params.slug, pageId: params.pageId, tabRef: params.tabRef }
          : null;
      return { path, profile, target };
    }
  });
  const last = useRef<{
    scope: string;
    session: string | null;
    path: string;
    target: Target;
  } | null>(null);
  const current = route.target
    ? { scope, session, path: route.path, target: route.target }
    : null;
  const retained =
    route.profile &&
    last.current?.scope === scope &&
    last.current.session === session
      ? last.current
      : null;
  const page = current ?? retained;
  useLayoutEffect(() => {
    last.current = page;
  }, [page]);
  return (
    <MobileHomePath.Provider value={retained?.path ?? '/'}>
      {children(
        <>
          {page && (
            <div
              hidden={!current}
              style={{ display: current ? 'contents' : 'none' }}
            >
              <FrontstageRuntimeActivityContext.Provider
                value={Boolean(current)}
              >
                <Page {...page.target} />
              </FrontstageRuntimeActivityContext.Provider>
            </div>
          )}
          {/* Loading a dock route must not suspend the retained block scheduler. */}
          {!current && (
            <Suspense fallback={<LoadingState compact />}>
              <Outlet />
            </Suspense>
          )}
        </>
      )}
    </MobileHomePath.Provider>
  );
}
