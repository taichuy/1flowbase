import { pageActivation } from '../lib/runtime-cache/page-activation';
import { useAuthStore } from '../../../state/auth-store';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../../../state/navigation-query-scope';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Navigate, useNavigate } from '@tanstack/react-router';
import { FrontstageRuntimeActivityContext } from '../lib/page-canvas/runtime-activity';
import {
  useState,
  useContext,
  lazy,
  Suspense,
  useEffect,
  useMemo,
  useRef
} from 'react';

import { LazyRouteResult } from '../../../routes/LazyRouteResult';

import {
  FRONTSTAGE_SLUG_PAGE_BLOCK_PATH,
  FRONTSTAGE_SLUG_PAGE_PATH,
  FRONTSTAGE_SLUG_PAGE_TAB_PATH,
  FRONTSTAGE_SLUG_PATH
} from '../../../routes/route-config';
import { i18nText } from '../../../shared/i18n/text';
import { LoadingState } from '../../../shared/ui/loading-state/LoadingState';
import {
  fetchFrontstagePageContent,
  frontstagePageContentQueryKey
} from '../api/page-content';
import {
  fetchFrontstagePageTabs,
  frontstagePageTabsQueryKey,
  type FrontstagePageTab
} from '../api/page-tabs';
import {
  fetchFrontstagePageTree,
  frontstagePageTreeQueryKey,
  type FrontstagePageTreeNode
} from '../api/page-tree';
import { useFrontstagePageTreeMutations } from '../hooks/use-frontstage-page-tree-mutations';
import {
  isTemporaryReadFailure,
  isForbiddenResponseError,
  isNotFoundResponseError
} from '../lib/api-errors';
import {
  fetchFrontstageBlockRoots,
  fetchFrontstageBlockRuntimeAssembly,
  frontstageBlockTreeQueryKeys
} from '../api/block-tree';
import {
  getFirstTopLevelPageId,
  resolveSelectedPageId
} from '../lib/page-tree';
import { createFrontstageBlockRouteInputs } from '../lib/page-canvas/runtime-assembly';
import type { FrontStagePageProps } from './frontstage-page/page-props';
import { FrontstageWorkspaceShell } from './frontstage-page/workspace-shell/FrontstageWorkspaceShell';
import { RetainedFrontstagePages } from './frontstage-page/runtime-session/RetainedFrontstagePages';
import { refreshCurrentFrontstagePage } from './frontstage-page/refresh-current-page';

// Keep the same component type after resolution so the first dock switch does not remount it.
const LazyFrontStagePage = lazy(() =>
  import('./FrontStagePage').then((module) => ({
    default: module.FrontStagePage
  }))
);

export interface FrontstageWorkspacePageProps {
  workspaceId: string;
  pageId?: string;
  tabRef?: string;
  blockId?: string;
  blockInputSearch?: Record<string, unknown>;
  rootNode?: FrontstagePageTreeNode;
}

export function FrontstageWorkspacePage({
  workspaceId,
  pageId,
  tabRef,
  blockId,
  blockInputSearch,
  rootNode
}: FrontstageWorkspacePageProps) {
  const active = useContext(FrontstageRuntimeActivityContext);
  const queryClient = useQueryClient();
  const managed = pageActivation.get(queryClient);
  // React Query still owns cold reads and explicit invalidations. Warm activations use ETag.
  const structureFreshness =
    managed && !blockId ? Infinity : navigationQueryStaleTime;
  const navigationScope = useAuthStore(selectNavigationQueryScope);
  const actorId = useAuthStore((state) => state.actor?.id);
  const sessionIdentity = useAuthStore((state) => state.csrfToken);
  const navigate = useNavigate();
  const pageTreeQuery = useQuery({
    queryKey: frontstagePageTreeQueryKey(workspaceId, navigationScope),
    staleTime: navigationQueryStaleTime,
    queryFn: () => fetchFrontstagePageTree(workspaceId),
    retry: false
  });
  const pageTreeMutations = useFrontstagePageTreeMutations(workspaceId);
  const pageTreeFromApi =
    rootNode?.kind === 'group'
      ? rootNode.children
      : rootNode?.kind === 'page'
        ? [rootNode]
        : pageTreeQuery.data;
  const scopedPageTreeRootId = rootNode?.kind === 'group' ? rootNode.id : null;
  const resolvePageTreeParentId = (parentId: string | null) =>
    parentId ?? scopedPageTreeRootId;
  const effectivePageId = rootNode?.kind === 'page' ? rootNode.id : pageId;
  const selectedPageId =
    rootNode?.kind === 'page'
      ? rootNode.id
      : pageTreeFromApi
        ? rootNode?.kind === 'group' && !pageId
          ? getFirstTopLevelPageId(pageTreeFromApi)
          : resolveSelectedPageId({
              pageId: effectivePageId,
              pageTree: pageTreeFromApi
            }).selectedPageId
        : null;
  const blockRuntimeAssemblyQuery = useQuery({
    queryKey:
      selectedPageId && blockId
        ? frontstageBlockTreeQueryKeys.runtimeAssembly(
            workspaceId,
            selectedPageId,
            blockId
          )
        : [
            'frontstage',
            workspaceId,
            'pages',
            'unselected',
            'blocks',
            'runtime-assembly'
          ],
    queryFn: () => {
      if (!selectedPageId || !blockId) {
        throw new Error(
          'Frontstage runtime assembly query requires page and block ids'
        );
      }
      return fetchFrontstageBlockRuntimeAssembly(
        workspaceId,
        selectedPageId,
        blockId
      );
    },
    enabled: Boolean(selectedPageId && blockId),
    retry: false
  });
  const pageTabsKey = useMemo(
    () =>
      selectedPageId
        ? frontstagePageTabsQueryKey(workspaceId, selectedPageId)
        : (['frontstage', workspaceId, 'pages', 'unselected', 'tabs'] as const),
    [selectedPageId, workspaceId]
  );
  if (selectedPageId) {
    queryClient.setQueryDefaults(pageTabsKey, {
      staleTime: navigationQueryStaleTime
    });
  }
  const pageTabsQuery = useQuery({
    queryKey: pageTabsKey,
    queryFn: () => {
      if (!selectedPageId) {
        throw new Error('FrontStage page tabs query requires selected page');
      }

      return fetchFrontstagePageTabs(workspaceId, selectedPageId);
    },
    staleTime: structureFreshness,
    enabled: active && Boolean(selectedPageId),
    retry: false
  });
  const defaultTabs = pageTabsQuery.data?.filter((tab) => tab.is_default) ?? [];
  const defaultTab = defaultTabs.length === 1 ? defaultTabs[0] : undefined;
  const runtimeTarget = blockRuntimeAssemblyQuery.data?.layers.at(-1);
  const blockRuntimeInputs = createFrontstageBlockRouteInputs(
    runtimeTarget,
    blockInputSearch
  );
  const activeTabIdRef = useRef<string | undefined>(undefined);
  const tabReference = blockId
    ? (runtimeTarget?.tab_id ??
      activeTabIdRef.current ??
      (blockRuntimeAssemblyQuery.isError ? defaultTab?.id : undefined))
    : (tabRef ?? defaultTab?.id);
  const queryPageId = effectivePageId ?? selectedPageId ?? undefined;
  const shouldLoadPageContent = Boolean(
    queryPageId && selectedPageId && tabReference
  );
  const pageContentQuery = useQuery({
    queryKey:
      selectedPageId && tabReference
        ? frontstagePageContentQueryKey(
            workspaceId,
            selectedPageId,
            tabReference
          )
        : ['frontstage', workspaceId, 'pages', 'unselected', 'content'],
    queryFn: () => {
      if (!selectedPageId) {
        throw new Error('FrontStage page content query requires selected page');
      }

      if (!tabReference) {
        throw new Error('FrontStage page content query requires selected tab');
      }

      return fetchFrontstagePageContent(
        workspaceId,
        selectedPageId,
        tabReference
      );
    },
    staleTime: structureFreshness,
    enabled: active && shouldLoadPageContent,
    retry: false
  });
  const resolvedTabId = pageContentQuery.data?.tab.id;
  useEffect(() => {
    if (resolvedTabId) activeTabIdRef.current = resolvedTabId;
  }, [resolvedTabId]);
  const matchedTabFromList = tabRef
    ? pageTabsQuery.data?.find(
        (tab) => tab.id === tabRef || tab.route_segment === tabRef
      )
    : defaultTab;
  const earlyResolvedTabId = blockId
    ? (runtimeTarget?.tab_id ??
      activeTabIdRef.current ??
      (blockRuntimeAssemblyQuery.isError ? defaultTab?.id : undefined))
    : matchedTabFromList?.id;
  const effectiveRootsTabId = resolvedTabId ?? earlyResolvedTabId;
  const blockRootsQuery = useQuery({
    queryKey:
      selectedPageId && effectiveRootsTabId
        ? frontstageBlockTreeQueryKeys.roots(workspaceId, selectedPageId, {
            tab_id: effectiveRootsTabId
          })
        : ['frontstage', workspaceId, 'pages', 'unselected', 'block-roots'],
    queryFn: () => {
      if (!selectedPageId || !effectiveRootsTabId) {
        throw new Error('Frontstage block roots query requires page and tab');
      }
      return fetchFrontstageBlockRoots(workspaceId, selectedPageId, {
        tab_id: effectiveRootsTabId
      });
    },
    staleTime: structureFreshness,
    enabled: active && Boolean(selectedPageId && effectiveRootsTabId),
    retry: false
  });
  const resolvedTab = pageContentQuery.data?.tab;
  const canonicalTabRedirect = useMemo(() => {
    if (
      !selectedPageId ||
      !tabRef ||
      !resolvedTab ||
      !rootNode?.slug ||
      blockId
    ) {
      return null;
    }

    if (resolvedTab.isDefault) {
      return (
        <Navigate
          to={FRONTSTAGE_SLUG_PAGE_PATH}
          params={{ slug: rootNode.slug, pageId: selectedPageId }}
          replace
        />
      );
    }

    if (resolvedTab.routeSegment && tabRef !== resolvedTab.routeSegment) {
      return (
        <Navigate
          to={FRONTSTAGE_SLUG_PAGE_TAB_PATH}
          params={{
            slug: rootNode.slug,
            pageId: selectedPageId,
            tabRef: resolvedTab.routeSegment
          }}
          replace
        />
      );
    }

    return null;
  }, [blockId, resolvedTab, rootNode?.slug, selectedPageId, tabRef]);

  const protection = useRef(() => false);
  const [notice, setNotice] = useState<{ key: string; denied: boolean }>();
  const slug = rootNode?.slug;
  const key = JSON.stringify([
    navigationScope,
    sessionIdentity,
    selectedPageId,
    tabRef
  ]);
  const { refetch: refetchPageTree } = pageTreeQuery;
  const { refetch: refetchPageTabs } = pageTabsQuery;
  const { refetch: refetchPageContent } = pageContentQuery;
  const { refetch: refetchBlockRoots } = blockRootsQuery;
  useEffect(() => {
    if (
      !active ||
      !slug ||
      blockId ||
      !selectedPageId ||
      !resolvedTabId ||
      !managed
    )
      return;
    // Each activation emits mutually exclusive transitions, not a sequence of state writes.
    function transition(next: 'changed' | 'applied' | 'denied') {
      setNotice(next === 'applied' ? undefined : { key, denied: next === 'denied' });
    }
    return managed.activate({
      slug,
      pageId: selectedPageId,
      tabRef,
      tabId: resolvedTabId,
      isProtected: () => protection.current(),
      changed: () => transition('changed'),
      applied: () => transition('applied'),
      denied: () => {
        transition('denied');
        queryClient.removeQueries({
          queryKey: ['frontstage', workspaceId, 'pages', selectedPageId]
        });
      },
      fallback: async () => {
        await Promise.all([
          refetchPageTree(),
          refetchPageTabs(),
          refetchPageContent(),
          refetchBlockRoots()
        ]);
      }
    });
  }, [
    managed,
    active,
    slug,
    blockId,
    selectedPageId,
    tabRef,
    resolvedTabId,
    key,
    workspaceId,
    queryClient,
    refetchPageTree,
    refetchPageTabs,
    refetchPageContent,
    refetchBlockRoots
  ]);
  if (notice?.key === key && notice.denied)
    return (
      <LazyRouteResult
        status="403"
        title={i18nText('frontstage', 'auto.access_changed')}
      />
    );

  if (rootNode?.kind === 'page' && !pageId && rootNode.slug && !blockId) {
    return (
      <Navigate
        to={FRONTSTAGE_SLUG_PAGE_PATH}
        params={{ slug: rootNode.slug, pageId: rootNode.id }}
        replace
      />
    );
  }

  if (
    rootNode?.kind === 'group' &&
    !pageId &&
    selectedPageId &&
    rootNode.slug &&
    !blockId
  ) {
    return (
      <Navigate
        to={FRONTSTAGE_SLUG_PAGE_PATH}
        params={{ slug: rootNode.slug, pageId: selectedPageId }}
        replace
      />
    );
  }

  if (
    selectedPageId &&
    !tabRef &&
    !blockId &&
    pageTabsQuery.data &&
    defaultTabs.length !== 1
  ) {
    return (
      <LazyRouteResult
        status="error"
        title={i18nText('frontstage', 'auto.page_tabs_invalid_default_title')}
        subTitle={i18nText(
          'frontstage',
          'auto.page_tabs_invalid_default_detail'
        )}
      />
    );
  }

  if (blockId && isNotFoundResponseError(blockRuntimeAssemblyQuery.error)) {
    return (
      <LazyRouteResult
        status="404"
        title={i18nText('app', 'auto.page_not_found')}
      />
    );
  }

  const canonicalTabId =
    resolvedTab?.id ?? earlyResolvedTabId ?? runtimeTarget?.tab_id;
  const workspacePageProps: FrontStagePageProps = {
    workspaceId,
    pageId: effectivePageId,
    tabId: canonicalTabId,
    blockRuntimeAssembly: blockRuntimeAssemblyQuery.data,
    blockRuntimeInputs,
    isBlockRuntimeRoute: Boolean(blockId),
    isBlockRuntimeLoading: Boolean(
      blockId && blockRuntimeAssemblyQuery.isLoading
    ),
    hasBlockRuntimeLoadError: Boolean(
      blockId && blockRuntimeAssemblyQuery.isError
    ),
    isBlockRuntimePermissionDenied: Boolean(
      blockId && isForbiddenResponseError(blockRuntimeAssemblyQuery.error)
    ),
    onRetryLoadBlockRuntime: () => {
      void blockRuntimeAssemblyQuery.refetch();
    },
    onNavigateBlock: (nextBlockId, options) => {
      if (!rootNode?.slug || !selectedPageId) return;
      void navigate(
        nextBlockId
          ? {
              to: FRONTSTAGE_SLUG_PAGE_BLOCK_PATH,
              params: {
                slug: rootNode.slug,
                pageId: selectedPageId,
                blockId: nextBlockId
              },
              search: { ...(options?.inputs ?? {}) },
              replace: options?.replace ?? false
            }
          : {
              to: FRONTSTAGE_SLUG_PAGE_PATH,
              params: { slug: rootNode.slug, pageId: selectedPageId },
              replace: options?.replace ?? false
            }
      );
    },
    showSidebar: rootNode?.kind !== 'page',
    autoSelectFirstPage: rootNode?.kind !== 'group' || Boolean(pageId),
    initialPageTree: pageTreeFromApi,
    navigationPageTree: pageTreeQuery.data,
    pageTreeRootId: scopedPageTreeRootId,
    isPageTreeLoading: pageTreeQuery.isLoading,
    hasPageTreeLoadError:
      pageTreeQuery.isError &&
      (pageTreeQuery.data === undefined ||
        !isTemporaryReadFailure(pageTreeQuery.error)),
    pageContent: pageContentQuery.data,
    blockRoots: blockRootsQuery.data,
    isBlockRootsLoading: blockRootsQuery.isLoading,
    hasBlockRootsLoadError:
      blockRootsQuery.isError &&
      (blockRootsQuery.data === undefined ||
        !isTemporaryReadFailure(blockRootsQuery.error)),
    isPageContentLoading: Boolean(
      (!selectedPageId && pageTreeQuery.isLoading) ||
      (selectedPageId && pageTabsQuery.isLoading) ||
      pageContentQuery.isLoading
    ),
    hasPageContentLoadError:
      pageContentQuery.isError &&
      (pageContentQuery.data === undefined ||
        !isTemporaryReadFailure(pageContentQuery.error)),
    isPageContentPermissionDenied: isForbiddenResponseError(
      pageContentQuery.error
    ),
    isPageTreeMutating: pageTreeMutations.isPending,
    pageTreeMutationError: pageTreeMutations.error,
    onCreateGroupNode: (input) =>
      pageTreeMutations.createGroup({
        ...input,
        parentId: resolvePageTreeParentId(input.parentId)
      }),
    onCreatePageNode: (input) =>
      pageTreeMutations.createPage({
        ...input,
        parentId: resolvePageTreeParentId(input.parentId)
      }),
    onRenamePageNode: pageTreeMutations.renameNode,
    onUpdatePageNodeMetadata: pageTreeMutations.updateNodeMetadata,
    onMovePageNode: pageTreeMutations.moveNode,
    onDeletePageNode: pageTreeMutations.deleteNode,
    onRetryLoadPageTree: () => {
      void pageTreeMutations;
      void pageTreeQuery.refetch();
    },
    onRetryLoadPageContent: () => {
      void pageContentQuery.refetch();
    },
    onRefreshPage: async () => {
      if (!blockId && managed?.refresh()) return 'conditional' as const;
      await refreshCurrentFrontstagePage({
        refreshPageContent: () =>
          pageContentQuery.refetch({
            cancelRefetch: true,
            throwOnError: true
          }),
        refreshBlockRoots: () =>
          blockRootsQuery.refetch({
            cancelRefetch: true,
            throwOnError: true
          }),
        refreshBlockRuntimeAssembly: blockId
          ? () =>
              blockRuntimeAssemblyQuery.refetch({
                cancelRefetch: true,
                throwOnError: true
              })
          : undefined
      });
    },
    onNavigatePage: (nextPageId) => {
      if (!rootNode?.slug) return;
      void navigate(
        nextPageId
          ? {
              to: FRONTSTAGE_SLUG_PAGE_PATH,
              params: { slug: rootNode.slug, pageId: nextPageId }
            }
          : {
              to: FRONTSTAGE_SLUG_PATH,
              params: { slug: rootNode.slug }
            }
      );
    },
    onNavigateTab: (nextTab: FrontstagePageTab) => {
      if (!selectedPageId) return;
      if (!rootNode?.slug) return;
      if (nextTab.is_default) {
        void navigate({
          to: FRONTSTAGE_SLUG_PAGE_PATH,
          params: { slug: rootNode.slug, pageId: selectedPageId }
        });
        return;
      }
      if (!nextTab.route_segment) return;
      void navigate({
        to: FRONTSTAGE_SLUG_PAGE_TAB_PATH,
        params: {
          slug: rootNode.slug,
          pageId: selectedPageId,
          tabRef: nextTab.route_segment
        }
      });
    }
  };

  const page = <LazyFrontStagePage {...workspacePageProps} />;

  return (
    <>
      {active && canonicalTabRedirect}
      {notice?.key === key && !notice.denied && (
        <output>{i18nText('frontstage', 'auto.update_pending')}</output>
      )}
      <FrontstageWorkspaceShell
        key={JSON.stringify([navigationScope, sessionIdentity, workspaceId])}
        {...workspacePageProps}
      >
        <Suspense fallback={<LoadingState compact />}>
          <RetainedFrontstagePages
            protection={protection}
            statisticsScope={
              actorId ? JSON.stringify([actorId, workspaceId]) : undefined
            }
            activeKey={JSON.stringify([
              selectedPageId,
              canonicalTabId ?? tabReference
            ])}
            pageTree={pageTreeQuery.data ?? pageTreeFromApi}
          >
            {page}
          </RetainedFrontstagePages>
        </Suspense>
      </FrontstageWorkspaceShell>
    </>
  );
}
