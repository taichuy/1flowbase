import { MobileFrontstage } from '../routes/MobileFrontstage';
import { accountPanel, rendererFor } from '../shared/surface';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../state/navigation-query-scope';
import {
  Navigate,
  Outlet,
  RouterProvider,
  createRootRoute,
  createRoute,
  createRouter,
  useRouterState
} from '@tanstack/react-router';
import { useQuery } from '@tanstack/react-query';
import {
  Suspense,
  useLayoutEffect,
  useState,
  type ReactNode
} from 'react';

import {
  applicationDetailQueryKey,
  fetchApplicationDetail
} from '../features/applications/api/applications';
import { getApplicationDefaultSection } from '../features/applications/lib/application-sections';
import type { ApplicationSectionKey } from '../features/applications/lib/application-sections';
import {
  fetchFrontstagePageTree,
  frontstagePageTreeQueryKey
} from '../features/frontstage/api/page-tree';
import type { MeSectionKey } from '../features/me/lib/me-sections';
import { RouteGuard } from '../routes/route-guards';
import { LazyRouteResult } from '../routes/LazyRouteResult';
import { SessionGuard } from '../routes/session-guard';
import {
  FRONTSTAGE_PAGE_BLOCK_CHILD_PATH,
  FRONTSTAGE_PAGE_TAB_CHILD_PATH,
  FRONTSTAGE_SLUG_PAGE_PATH,
  FRONTSTAGE_SLUG_PATH
} from '../routes/route-config';
import { WorkspaceShellSkeleton } from '../features/auth/components/anonymous-loading/WorkspaceShellSkeleton';
import { LoadingState } from '../shared/ui/loading-state/LoadingState';
import { useAuthStore } from '../state/auth-store';
import { i18nText } from '../shared/i18n/text';
import type { RolePermissionTab } from '../features/settings/components/RolePermissionPanel';
import type { SettingsExtensionCenterCategory } from '../features/settings/api/extensions/extensions';
import type { NetworkCenterPage } from '../features/settings/pages/network-center/NetworkCenterSection';
import {
  isApplicationI18nReady,
  isShellTopbarI18nReady,
  prepareApplicationI18n,
  prepareShellTopbarI18n
} from '../shared/i18n/app-i18n';
import { resolveAuthenticatedLocale } from '../shared/i18n/initial-locale';
import {
  getResolvedAppShellFrame,
  getResolvedFrontstageWorkspacePage,
  loadAppShellFrameModule,
  loadFrontstageWorkspacePageModule
} from './bootstrap/authenticated-shell-preload';
import { SettingsRoutePage } from '../features/settings/pages/settings-page/shell/settings-section-loaders';
import { resetRouteModuleRetry, retryRouteModule } from './bootstrap/route-module';
import { bootFailureCopy } from './bootstrap/boot-failure-copy';
import { matchesModuleLoadError, recoverDevModuleGraph } from './bootstrap/dev-module-recovery';
import {
  installPreloadSkewRecovery,
  lazyRetry as lazy,
  recoverStalePreloadOnce
} from './bootstrap/lazy-retry';

let applicationDetailPageFlight:
  | Promise<
      typeof import('../features/applications/pages/ApplicationDetailPage')
    >
  | undefined;

function loadApplicationDetailPage() {
  applicationDetailPageFlight ??=
    import('../features/applications/pages/ApplicationDetailPage');
  return applicationDetailPageFlight;
}

const ApplicationDetailPage = lazy(() =>
  loadApplicationDetailPage()
    .catch(retryRouteModule(import.meta.url, '../features/applications/pages/ApplicationDetailPage'))
    .catch((error: unknown) => {
      applicationDetailPageFlight = undefined;
      throw error;
    })
    .then((module) => ({
      default: module.ApplicationDetailPage
    }))
);

if (/^\/applications\/[^/]+(?:\/|$)/u.test(window.location.pathname)) {
  void loadApplicationDetailPage().catch(() => {
    applicationDetailPageFlight = undefined;
  });
}
const AppShellFrame = lazy(() =>
  loadAppShellFrameModule().then((module) => ({
    default: module.AppShellFrame
  }))
);
const HomeRedirect = lazy(() =>
  import('../routes/HomeRedirect').then((module) => ({
    default: module.HomeRedirect
  }))
);
const AuthenticatedSignInRedirect = lazy(() =>
  import('../features/auth/pages/AuthenticatedSignInRedirect').then(
    (module) => ({
      default: module.AuthenticatedSignInRedirect
    })
  )
);
const FrontstageWorkspacePage = lazy(() =>
  loadFrontstageWorkspacePageModule().then((module) => ({
    default: module.FrontstageWorkspacePage
  }))
);
const MobileAccountPage = lazy(() =>
  import('../app-shell/AccountMenu').then(({ MobileAccountPage }) => ({ default: MobileAccountPage }))
);
const MePage = lazy(() =>
  import('../features/me/pages/MePage').then((module) => ({
    default: module.MePage
  }))
);
const McpAuthorizePage = lazy(() =>
  import('../features/auth/pages/mcp-authorization/McpAuthorizePage').then(
    (module) => ({ default: module.McpAuthorizePage })
  )
);

function NotFoundPage() {
  return (
    <LazyRouteResult
      status="404"
      title={i18nText('app', 'auto.page_not_found')}
    />
  );
}

function ShellLoadingFallback() {
  return <WorkspaceShellSkeleton mode="full" />;
}

function RouteLoadingFallback() {
  return <WorkspaceShellSkeleton mode="canvas-only" />;
}

function LazyRouteBoundary({
  children,
  preferCompactFallback = false
}: {
  children: ReactNode;
  preferCompactFallback?: boolean;
}) {
  return (
    <Suspense
      fallback={
        preferCompactFallback ? (
          <LoadingState compact />
        ) : (
          <RouteLoadingFallback />
        )
      }
    >
      {children}
    </Suspense>
  );
}

function ShellCommitMarker({ onCommit }: { onCommit: () => void }) {
  useLayoutEffect(() => {
    onCommit();
  }, [onCommit]);
  return null;
}

function ShellLayout() {
  const pathname = useRouterState({
    select: (state) => state.location.pathname
  });
  const [hasCommittedShell, setHasCommittedShell] = useState(() =>
    Boolean(getResolvedAppShellFrame())
  );
  const ActiveShellFrame = getResolvedAppShellFrame() ?? AppShellFrame;

  const frame = (content: ReactNode) => (
        <ActiveShellFrame pathname={pathname} useRouterLinks>
          <LazyRouteBoundary preferCompactFallback={hasCommittedShell}>
            {content}
          </LazyRouteBoundary>
        </ActiveShellFrame>
  );
  return (
    <SessionGuard>
      <Suspense
        fallback={
          hasCommittedShell ? (
            <LoadingState fullscreen />
          ) : (
            <ShellLoadingFallback />
          )
        }
      >
        <ShellCommitMarker onCommit={() => setHasCommittedShell(true)} />
        {rendererFor('shell.frame') === 'mobile' ? (
          <MobileFrontstage Page={FrontStageSlugRoute}>{frame}</MobileFrontstage>
        ) : frame(<Outlet />)}
      </Suspense>
    </SessionGuard>
  );
}

function ApplicationIndexRedirect() {
  const { applicationId } = applicationIndexRoute.useParams();

  const detail = useQuery({
    queryKey: applicationDetailQueryKey(applicationId),
    queryFn: () => fetchApplicationDetail(applicationId)
  });
  if (detail.isPending) return <LoadingState compact />;
  if (detail.isError)
    return (
      <LazyRouteResult
        status="error"
        title={i18nText('applications', 'auto.application_load_failed')}
      />
    );
  return (
    <Navigate
      to={
        getApplicationDefaultSection(detail.data.application_type) === 'logs'
          ? '/applications/$applicationId/logs'
          : '/applications/$applicationId/orchestration'
      }
      params={{ applicationId }}
      replace
    />
  );
}

function ApplicationSectionRoute({
  applicationId,
  requestedSectionKey
}: {
  applicationId: string;
  requestedSectionKey: ApplicationSectionKey;
}) {
  return (
    <RouteGuard routeId="application-detail">
      <ApplicationDetailPage
        applicationId={applicationId}
        requestedSectionKey={requestedSectionKey}
      />
    </RouteGuard>
  );
}

function ensureRouteApplicationI18n({
  location
}: {
  location: { pathname: string };
}) {
  const locale = resolveAuthenticatedLocale(useAuthStore.getState().me);
  if (isApplicationI18nReady(locale, location.pathname)) {
    return undefined;
  }
  return prepareApplicationI18n(locale, location.pathname).then(
    () => undefined
  );
}

const rootRoute = createRootRoute({
  beforeLoad: ({ location }) => {
    const locale = resolveAuthenticatedLocale(useAuthStore.getState().me);
    if (isShellTopbarI18nReady(locale, location.pathname)) {
      return undefined;
    }
    return prepareShellTopbarI18n(locale, location.pathname).then(
      () => undefined
    );
  },
  component: () => <Outlet />,
  notFoundComponent: NotFoundPage
});

const shellRoute = createRoute({
  getParentRoute: () => rootRoute,
  id: 'shell',
  component: ShellLayout,
  notFoundComponent: NotFoundPage
});

const homeRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/',
  validateSearch: (
    search: Record<string, unknown>
  ): { invite?: string } => ({
    ...(typeof search.invite === 'string' && search.invite.trim().length > 0
      ? { invite: search.invite.trim() }
      : {})
  }),
  component: () => {
    const { invite } = homeRoute.useSearch();
    if (invite) {
      return (
        <Navigate
          to="/sign-in"
          search={{ login_entry_id: undefined, invite }}
          replace
        />
      );
    }
    return (
      <RouteGuard routeId="home">
        <HomeRedirect />
      </RouteGuard>
    );
  }
});

const applicationIndexRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId',
  component: ApplicationIndexRedirect,
  notFoundComponent: NotFoundPage
});

const applicationOrchestrationRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId/orchestration',
  notFoundComponent: NotFoundPage,
  component: () => {
    const { applicationId } = applicationOrchestrationRoute.useParams();

    return (
      <ApplicationSectionRoute
        applicationId={applicationId}
        requestedSectionKey="orchestration"
      />
    );
  }
});

const applicationApiRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId/api',
  notFoundComponent: NotFoundPage,
  component: () => {
    const { applicationId } = applicationApiRoute.useParams();

    return (
      <ApplicationSectionRoute
        applicationId={applicationId}
        requestedSectionKey="api"
      />
    );
  }
});

const applicationCollectorRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId/collector',
  component: () => {
    const { applicationId } = applicationCollectorRoute.useParams();
    return (
      <ApplicationSectionRoute
        applicationId={applicationId}
        requestedSectionKey="collector"
      />
    );
  }
});

const applicationLogsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId/logs',
  validateSearch: (search: Record<string, unknown>) => ({
    run_id:
      typeof search.run_id === 'string' && search.run_id.trim().length > 0
        ? search.run_id
        : undefined,
    view: search.view === 'trace' ? ('trace' as const) : undefined
  }),
  notFoundComponent: NotFoundPage,
  component: () => {
    const { applicationId } = applicationLogsRoute.useParams();

    return (
      <ApplicationSectionRoute
        applicationId={applicationId}
        requestedSectionKey="logs"
      />
    );
  }
});

const applicationMonitoringRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId/monitoring',
  notFoundComponent: NotFoundPage,
  component: () => {
    const { applicationId } = applicationMonitoringRoute.useParams();

    return (
      <ApplicationSectionRoute
        applicationId={applicationId}
        requestedSectionKey="monitoring"
      />
    );
  }
});

const applicationStatisticsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/applications/$applicationId/statistics',
  notFoundComponent: NotFoundPage,
  component: () => {
    const { applicationId } = applicationStatisticsRoute.useParams();

    return (
      <ApplicationSectionRoute
        applicationId={applicationId}
        requestedSectionKey="statistics"
      />
    );
  }
});

function renderSettingsRoute(
  requestedSectionKey?: string,
  modelProviderTab?: 'providers' | 'pricing' | 'request-logs',
  rolePermissionTab?: RolePermissionTab,
  networkCenterPage?: NetworkCenterPage,
  extensionCenterCategory?: SettingsExtensionCenterCategory,
  extensionCenterCursor?: string,
  extensionCenterQ?: string
) {
  return (
    <RouteGuard routeId="settings">
      <SettingsRoutePage
        requestedSectionKey={requestedSectionKey}
        modelProviderTab={modelProviderTab}
        rolePermissionTab={rolePermissionTab}
        networkCenterPage={networkCenterPage}
        extensionCenterCategory={extensionCenterCategory}
        extensionCenterCursor={extensionCenterCursor}
        extensionCenterQ={extensionCenterQ}
      />
    </RouteGuard>
  );
}

function renderMeRoute(requestedSectionKey?: MeSectionKey) {
  return (
    <RouteGuard routeId="me">
      {rendererFor('account.me') === 'mobile' && !requestedSectionKey ? (
        <MobileAccountPage />
      ) : (
        <MePage requestedSectionKey={requestedSectionKey} />
      )}
    </RouteGuard>
  );
}

function FrontStageSlugRoute({
  slug,
  pageId,
  tabRef,
  blockId,
  blockInputSearch
}: {
  slug: string;
  pageId?: string;
  tabRef?: string;
  blockId?: string;
  blockInputSearch?: Record<string, unknown>;
}) {
  const workspaceId = useAuthStore(
    (state) => state.actor?.current_workspace_id
  );
  const sessionStatus = useAuthStore((state) => state.sessionStatus);
  const navigationScope = useAuthStore(selectNavigationQueryScope);
  const pageTreeQuery = useQuery({
    queryKey: frontstagePageTreeQueryKey(workspaceId ?? '', navigationScope),
    staleTime: navigationQueryStaleTime,
    queryFn: () => fetchFrontstagePageTree(workspaceId ?? ''),
    enabled: Boolean(workspaceId),
    retry: false
  });
  const rootNode = pageTreeQuery.data?.find(
    (node) => node.placement === 'topbar' && node.slug === slug
  );
  if (sessionStatus === 'unknown') return <LoadingState compact />;
  if (sessionStatus === 'anonymous') {
    return (
      <SessionGuard>
        <LoadingState compact />
      </SessionGuard>
    );
  }
  if (!workspaceId) return <Navigate to="/" replace />;
  if (pageTreeQuery.isLoading) return <LoadingState compact />;
  if (!rootNode) return <NotFoundPage />;
  const ActiveWorkspacePage =
    getResolvedFrontstageWorkspacePage() ?? FrontstageWorkspacePage;
  return (
    <SessionGuard>
      <ActiveWorkspacePage
        workspaceId={workspaceId}
        pageId={pageId}
        tabRef={tabRef}
        blockId={blockId}
        blockInputSearch={blockInputSearch}
        rootNode={rootNode}
      />
    </SessionGuard>
  );
}

const settingsIndexRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute()
});

const settingsDocsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/docs',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('docs')
});

const settingsApiKeyAuthenticationRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/api-key-authentication',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('api-key-authentication')
});

const settingsAuthCenterRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/auth-center',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('auth-center')
});

const settingsSystemRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/system',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('system')
});

const settingsThemeRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/theme',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('theme')
});

const settingsSystemRuntimeRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/system-runtime',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('system-runtime')
});

const settingsHostInfrastructureRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/host-infrastructure',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('host-infrastructure')
});

const settingsMemoryObservationRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/memory-observation',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('memory-observation')
});

const settingsI18nRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/i18n',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('i18n')
});

const settingsFilesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/files',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('files')
});

const settingsApplicationsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/applications',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('applications')
});

const settingsBackupsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/backups',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('backups')
});

const settingsExtensionCenterRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/extension-center',
  notFoundComponent: NotFoundPage,
  component: () => (
    <Navigate
      to="/settings/extension-center/$category"
      params={{ category: 'installed' }}
      search={{ q: undefined, cursor: undefined }}
      replace
    />
  )
});

const extensionCenterCategories = new Set<SettingsExtensionCenterCategory>([
  'application-templates',
  'installed',
  'discover',
  'plugins',
  'agent-flow',
  'capability-plugins',
  'host-extensions',
  'i18n',
  'mcp',
  'model-pricing',
  'runtime-extensions',
  'ui-components'
]);

const settingsExtensionCenterCategoryRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/extension-center/$category',
  validateSearch: (search: Record<string, unknown>) => ({
    q:
      typeof search.q === 'string' && search.q.trim().length > 0
        ? search.q.trim()
        : undefined,
    cursor:
      typeof search.cursor === 'string' && search.cursor.trim().length > 0
        ? search.cursor
        : undefined
  }),
  notFoundComponent: NotFoundPage,
  component: () => {
    const { category } = settingsExtensionCenterCategoryRoute.useParams();
    const { q, cursor } = settingsExtensionCenterCategoryRoute.useSearch();
    if (
      !extensionCenterCategories.has(
        category as SettingsExtensionCenterCategory
      )
    ) {
      return <NotFoundPage />;
    }
    return renderSettingsRoute(
      'extension-center',
      undefined,
      undefined,
      undefined,
      category as SettingsExtensionCenterCategory,
      cursor,
      q
    );
  }
});

const settingsDataModelsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/data-models',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('data-models')
});

const settingsModelProvidersRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/model-providers',
  notFoundComponent: NotFoundPage,
  component: () => <Navigate to="/settings/model-providers/providers" replace />
});

const settingsModelProviderInstancesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/model-providers/providers',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('model-providers', 'providers')
});

const settingsModelProviderRequestLogsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/model-providers/request-logs',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('model-providers', 'request-logs')
});

const settingsModelProviderPricingRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/model-providers/pricing',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('model-providers', 'pricing')
});

const settingsNetworkCenterProxyTypesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/network-center/proxy-types',
  notFoundComponent: NotFoundPage,
  component: () =>
    renderSettingsRoute('network-center', undefined, undefined, 'proxy-types')
});

const settingsNetworkCenterProxyPoolsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/network-center/proxy-pools',
  notFoundComponent: NotFoundPage,
  component: () =>
    renderSettingsRoute('network-center', undefined, undefined, 'proxy-pools')
});

const settingsNetworkCenterRoutingRulesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/network-center/routing-rules',
  notFoundComponent: NotFoundPage,
  component: () =>
    renderSettingsRoute('network-center', undefined, undefined, 'routing-rules')
});

const settingsMcpManagementRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/mcp-management',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('mcp-management')
});

const settingsUiManagementRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/ui-management',
  notFoundComponent: NotFoundPage,
  component: () => (
    <Navigate to="/settings/ui-management/blocks" replace />
  )
});

const settingsUiManagementBlocksRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/ui-management/blocks',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('ui-management')
});

const settingsUiManagementTemplatesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/ui-management/code-templates',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('ui-management')
});

const settingsUiManagementComponentsRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/ui-management/components',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('ui-management')
});

const settingsUiManagementRoutesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/ui-management/routes',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('ui-management')
});

const settingsMembersRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/members',
  validateSearch: (search: Record<string, unknown>) => ({
    tabs:
      search.tabs === 'credits'
        ? 'credits'
        : search.tabs === 'departments'
          ? 'departments'
          : 'members'
  }),
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('members')
});

const settingsRolesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles',
  notFoundComponent: NotFoundPage,
  component: () => <Navigate to="/settings/roles/console-policy" replace />
});

const settingsRolesDynamicRoutesRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/dynamic-routes',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('roles', undefined, 'dynamic-routes')
});

const settingsRolesTableGeneralPolicyRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/table-general-policy',
  notFoundComponent: NotFoundPage,
  component: () =>
    renderSettingsRoute('roles', undefined, 'table-general-policy')
});

const settingsRolesTableSinglePolicyRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/table-single-policy',
  notFoundComponent: NotFoundPage,
  component: () =>
    renderSettingsRoute('roles', undefined, 'table-single-policy')
});

const settingsRolesConsolePolicyRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/console-policy',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('roles', undefined, 'console-policy')
});

const settingsRolesApplicationAllowlistRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/application-allowlist',
  notFoundComponent: NotFoundPage,
  component: () =>
    renderSettingsRoute('roles', undefined, 'application-allowlist')
});

const settingsRolesPluginPolicyRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/plugin-policy',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('roles', undefined, 'plugin-policy')
});

const settingsRolesOtherPolicyRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/roles/other-policy',
  notFoundComponent: NotFoundPage,
  component: () => renderSettingsRoute('roles', undefined, 'other-policy')
});

const settingsDynamicRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/settings/$sectionKey',
  notFoundComponent: NotFoundPage,
  component: () => {
    const { sectionKey } = settingsDynamicRoute.useParams();

    return renderSettingsRoute(sectionKey);
  }
});

const meIndexRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/me',
  validateSearch: (search: Record<string, unknown>) => {
    if (search.tab === 'ai' || search.tab === 'inbox') return { tab: search.tab };
    const panel = accountPanel(search.panel);
    return panel ? { panel } : {};
  },
  notFoundComponent: NotFoundPage,
  component: () => renderMeRoute()
});

const meProfileRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/me/profile',
  notFoundComponent: NotFoundPage,
  component: () => renderMeRoute('profile')
});

const meSecurityRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: '/me/security',
  notFoundComponent: NotFoundPage,
  component: () => renderMeRoute('security')
});

const frontstageSlugRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: FRONTSTAGE_SLUG_PATH,
  notFoundComponent: NotFoundPage,
  component: () => {
    const { slug } = frontstageSlugRoute.useParams();
    return <FrontStageSlugRoute slug={slug} />;
  }
});

const frontstageSlugPageRoute = createRoute({
  getParentRoute: () => shellRoute,
  path: FRONTSTAGE_SLUG_PAGE_PATH,
  notFoundComponent: NotFoundPage,
  component: function FrontstageSlugPageRouteComponent() {
    const { slug, pageId } = frontstageSlugPageRoute.useParams();
    const childRouteState = useRouterState({
      select: (state) => {
        const blockMatch = state.matches.find(
          (match) => match.routeId === frontstageSlugPageBlockRoute.id
        );
        const tabMatch = state.matches.find(
          (match) => match.routeId === frontstageSlugPageTabRoute.id
        );
        return {
          blockId:
            typeof blockMatch?.params.blockId === 'string'
              ? blockMatch.params.blockId
              : undefined,
          blockInputSearch:
            blockMatch?.search && typeof blockMatch.search === 'object'
              ? (blockMatch.search as Record<string, unknown>)
              : undefined,
          tabRef:
            typeof tabMatch?.params.tabRef === 'string'
              ? tabMatch.params.tabRef
              : undefined
        };
      }
    });
    return (
      <FrontStageSlugRoute
        slug={slug}
        pageId={pageId}
        tabRef={childRouteState.tabRef}
        blockId={childRouteState.blockId}
        blockInputSearch={childRouteState.blockInputSearch}
      />
    );
  }
});

const frontstageSlugPageBlockRoute = createRoute({
  getParentRoute: () => frontstageSlugPageRoute,
  path: FRONTSTAGE_PAGE_BLOCK_CHILD_PATH,
  validateSearch: (search: Record<string, unknown>) =>
    Object.fromEntries(
      Object.entries(search).filter(
        (entry): entry is [string, string] => typeof entry[1] === 'string'
      )
    ),
  notFoundComponent: NotFoundPage,
  component: () => null
});

const frontstageSlugPageTabRoute = createRoute({
  getParentRoute: () => frontstageSlugPageRoute,
  path: FRONTSTAGE_PAGE_TAB_CHILD_PATH,
  notFoundComponent: NotFoundPage,
  component: () => null
});

const signInRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/sign-in',
  validateSearch: (
    search: Record<string, unknown>
  ): { login_entry_id?: string; invite?: string } => ({
    ...(typeof search.login_entry_id === 'string' &&
    search.login_entry_id.trim().length > 0
      ? { login_entry_id: search.login_entry_id }
      : {}),
    ...(typeof search.invite === 'string' && search.invite.trim().length > 0
      ? { invite: search.invite.trim() }
      : {})
  }),
  component: () => {
    const { invite } = signInRoute.useSearch();
    if (!invite) {
      return <Navigate to="/" replace />;
    }
    return (
      <LazyRouteBoundary>
        <AuthenticatedSignInRedirect invite={invite} />
      </LazyRouteBoundary>
    );
  }
});

const mcpAuthorizeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/mcp/authorize',
  validateSearch: (search: Record<string, unknown>) => ({
    request_id:
      typeof search.request_id === 'string' ? search.request_id : undefined
  }),
  component: () => {
    const { request_id } = mcpAuthorizeRoute.useSearch();
    return (
      <LazyRouteBoundary>
        <McpAuthorizePage requestId={request_id} />
      </LazyRouteBoundary>
    );
  }
});

const shellChildRoutes = [
  homeRoute,
  applicationIndexRoute,
  applicationCollectorRoute,
  applicationOrchestrationRoute,
  applicationApiRoute,
  applicationLogsRoute,
  applicationMonitoringRoute,
  applicationStatisticsRoute,
  // Keep embedded apps hidden because the roadmap is distant and may change.
  settingsIndexRoute,
  settingsDocsRoute,
  settingsApiKeyAuthenticationRoute,
  settingsAuthCenterRoute,
  settingsSystemRoute,
  settingsThemeRoute,
  settingsSystemRuntimeRoute,
  settingsHostInfrastructureRoute,
  settingsMemoryObservationRoute,
  settingsI18nRoute,
  settingsApplicationsRoute,
  settingsBackupsRoute,
  settingsExtensionCenterRoute,
  settingsExtensionCenterCategoryRoute,
  settingsFilesRoute,
  settingsDataModelsRoute,
  settingsModelProvidersRoute,
  settingsModelProviderInstancesRoute,
  settingsModelProviderRequestLogsRoute,
  settingsModelProviderPricingRoute,
  settingsNetworkCenterProxyTypesRoute,
  settingsNetworkCenterProxyPoolsRoute,
  settingsNetworkCenterRoutingRulesRoute,
  settingsMcpManagementRoute,
  settingsUiManagementRoute,
  settingsUiManagementBlocksRoute,
  settingsUiManagementTemplatesRoute,
  settingsUiManagementComponentsRoute,
  settingsUiManagementRoutesRoute,
  settingsMembersRoute,
  settingsRolesRoute,
  settingsRolesDynamicRoutesRoute,
  settingsRolesTableGeneralPolicyRoute,
  settingsRolesTableSinglePolicyRoute,
  settingsRolesConsolePolicyRoute,
  settingsRolesApplicationAllowlistRoute,
  settingsRolesPluginPolicyRoute,
  settingsRolesOtherPolicyRoute,
  settingsDynamicRoute,
  meIndexRoute,
  meProfileRoute,
  meSecurityRoute,
  frontstageSlugRoute,
  frontstageSlugPageRoute.addChildren([
    frontstageSlugPageBlockRoute,
    frontstageSlugPageTabRoute
  ])
] as const;

for (const route of shellChildRoutes) {
  (
    route.options as { beforeLoad?: typeof ensureRouteApplicationI18n }
  ).beforeLoad ??= ensureRouteApplicationI18n;
}

const routeTree = rootRoute.addChildren([
  shellRoute.addChildren([...shellChildRoutes]),
  signInRoute,
  mcpAuthorizeRoute
]);

function RouteErrorFallback({ error, reset }: { error: unknown; reset: () => void }) {
  const canRetry = import.meta.env.DEV && matchesModuleLoadError(error);
  const { language, title, detail, retry } = bootFailureCopy(error);
  return (
    <div className="application-bootstrap-failure" role="alert" lang={language}>
      <strong>{title}</strong>
      <span>{detail}</span>
      {canRetry ? (
        <button
          type="button"
          onClick={() => {
            resetRouteModuleRetry();
            reset();
          }}
        >
          {language.startsWith('zh') ? '重试当前页面' : 'Retry this page'}
        </button>
      ) : null}
      <button type="button" onClick={() => window.location.reload()}>{retry}</button>
    </div>
  );
}

function createAppRouter() {
  return createRouter({
    routeTree,
    scrollRestoration: rendererFor('shell.frame') === 'mobile',
    defaultErrorComponent: RouteErrorFallback,
    defaultOnCatch: (error) => {
      console.error('[1flowbase-router] route error', error);
      if (import.meta.env.DEV) {
        if (!matchesModuleLoadError(error)) recoverDevModuleGraph(error);
      } else if (matchesModuleLoadError(error)) {
        recoverStalePreloadOnce();
      }
    },
    defaultNotFoundComponent: NotFoundPage,
    notFoundMode: 'root'
  });
}

declare module '@tanstack/react-router' {
  interface Register {
    router: ReturnType<typeof createAppRouter>;
  }
}

export function AppRouterProvider() {
  installPreloadSkewRecovery();
  const [router] = useState(createAppRouter);

  return <RouterProvider router={router} />;
}
