import { isTemporaryReadFailure } from '../features/frontstage/lib/api-errors';
import { useEffect, useEffectEvent, useRef } from 'react';
import { ApiClientError } from '@1flowbase/api-client/auth';
import { mobile as host } from '../features/frontstage/lib/native-modules/mobile/runtime';
import { rendererFor } from '../shared/surface';
import { useMobileNavigation } from '../features/frontstage/api/mobile-navigation';
import { mobilePages } from '../features/frontstage/api/mobile-pages';
import { useQuery } from '@tanstack/react-query';
import { Navigate } from '@tanstack/react-router';
import { App, Button, Space } from 'antd';
import { useTranslation } from 'react-i18next';

import {
  fetchFrontstagePageTree,
  frontstagePageTreeQueryKey
} from '../features/frontstage/api/page-tree';
import { WorkspaceShellSkeleton } from '../features/auth/components/anonymous-loading/WorkspaceShellSkeleton';
import { useAuthStore } from '../state/auth-store';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../state/navigation-query-scope';
import { LazyRouteResult } from './LazyRouteResult';

function HomeFailure({
  denied,
  offline,
  retry
}: {
  denied: boolean;
  offline: boolean;
  retry: () => void;
}) {
  const { t } = useTranslation('appShell');
  const { message } = App.useApp();
  return (
    <LazyRouteResult
      status={denied ? 'warning' : 'info'}
      title={
        denied
          ? t('dock.home_denied')
          : offline
            ? t('dock.home_offline')
            : t('dock.home_unavailable')
      }
      subTitle={denied ? t('dock.home_workspace') : t('dock.home_connection')}
      extra={
        <Space wrap>
          <Button type="primary" disabled={offline} onClick={retry}>
            {t('auto.retry')}
          </Button>
          {!denied && rendererFor('shell.home') === 'mobile' && (
            <Button
              onClick={() =>
                void host.settings.open().catch((error) => {
                  if (error?.message !== 'cancelled')
                    void message.error(t('dock.unavailable'));
                })
              }
            >
              {t('dock.server')}
            </Button>
          )}
        </Space>
      }
    />
  );
}

export function HomeRedirect() {
  const workspaceId = useAuthStore(
    (state) => state.actor?.current_workspace_id
  );
  const navigationScope = useAuthStore(selectNavigationQueryScope);
  const mobileHome = rendererFor('shell.home') === 'mobile';
  const { query: mobile } = useMobileNavigation(mobileHome);
  const pageTreeQuery = useQuery({
    queryKey: frontstagePageTreeQueryKey(workspaceId ?? '', navigationScope),
    queryFn: () => fetchFrontstagePageTree(workspaceId ?? ''),
    staleTime: navigationQueryStaleTime,
    enabled: Boolean(workspaceId),
    retry: false
  });

  // Shell and startup prefetch share this query and may start it with retry disabled.
  const { error, refetch, isPaused, isFetching } = pageTreeQuery;
  const status = error instanceof ApiClientError ? error.status : undefined;
  const transient = isTemporaryReadFailure(error);
  const retriedScope = useRef<string | null>(null);
  const recover = useEffectEvent(() => {
    if (!transient || isPaused || isFetching || retriedScope.current === navigationScope) return;
    retriedScope.current = navigationScope;
    void refetch();
  });
  useEffect(() => {
    if (!workspaceId || isFetching || isPaused || !transient || retriedScope.current === navigationScope) return;
    const timer = window.setTimeout(() => recover(), 1000);
    return () => window.clearTimeout(timer);
  }, [workspaceId, navigationScope, transient, isFetching, isPaused]);

  if (!workspaceId) return <Navigate to="/me" replace />;
  const blocked =
    (isPaused && !pageTreeQuery.data) ||
    (mobileHome && mobile.isPaused && mobile.isPending) ||
    (pageTreeQuery.isError && !(transient && pageTreeQuery.data));
  if (blocked) {
    if (transient && !isPaused && retriedScope.current !== navigationScope)
      return <WorkspaceShellSkeleton mode="below-topbar" />;
    return (
      <HomeFailure
        denied={status === 403}
        offline={isPaused || mobile.isPaused}
        retry={() => {
          void refetch();
          if (mobile.isError) void mobile.refetch();
        }}
      />
    );
  }
  if (pageTreeQuery.isPending || (mobileHome && mobile.isPending))
    return <WorkspaceShellSkeleton mode="below-topbar" />;
  if (mobileHome && mobile.data?.home_page_id) {
    const home = mobilePages(pageTreeQuery.data ?? []).get(
      mobile.data.home_page_id
    );
    if (home) return <Navigate to={home.path} replace />;
  }
  const firstPage = pageTreeQuery.data?.find(
    (node) =>
      node.placement === 'topbar' &&
      node.slug &&
      (!mobileHome || !node.is_hidden)
  );
  if (!firstPage?.slug) return <Navigate to="/me" replace />;
  return <Navigate to="/$slug" params={{ slug: firstPage.slug }} replace />;
}
