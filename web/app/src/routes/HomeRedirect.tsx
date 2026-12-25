import { rendererFor } from '../shared/surface';
import { useMobileNavigation } from '../features/frontstage/api/mobile-navigation';
import { mobilePages } from '../features/frontstage/api/mobile-pages';
import { useQuery } from '@tanstack/react-query';
import { Navigate } from '@tanstack/react-router';
import { Button } from 'antd';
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

export function HomeRedirect() {
  const { t } = useTranslation('appShell');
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

  if (!workspaceId) return <Navigate to="/me" replace />;
  if (pageTreeQuery.isPending || (mobileHome && mobile.isPending))
    return <WorkspaceShellSkeleton mode="below-topbar" />;
  if (pageTreeQuery.isError) {
    return (
      <LazyRouteResult
        status="error"
        title={t('auto.console_navigation_load_failed')}
        extra={
          <Button onClick={() => void pageTreeQuery.refetch()}>
            {t('auto.retry')}
          </Button>
        }
      />
    );
  }

  if (mobileHome && mobile.data?.home_page_id) {
    const home = mobilePages(pageTreeQuery.data).get(mobile.data.home_page_id);
    if (home) return <Navigate to={home.path} replace />;
  }
  const firstPage = pageTreeQuery.data.find(
    (node) =>
      node.placement === 'topbar' && node.slug && (!mobileHome || !node.is_hidden)
  );
  if (!firstPage?.slug) return <Navigate to="/me" replace />;
  return <Navigate to="/$slug" params={{ slug: firstPage.slug }} replace />;
}
