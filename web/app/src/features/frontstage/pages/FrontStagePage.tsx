import type { StudioShell } from '../components/BlockHoverToolbar';
import {
  openStudioSource,
  type StudioSource
} from '../lib/jsx-studio/open-source';
import { useConsoleOperationAccessStatus } from '../../../state/console-operation-access';
import { DataBlockPageProvider } from '../components/data-blocks/DataBlockPageProvider';
import {
  createTableBlockConfig,
  createFormBlockConfig,
  TABLE_BLOCK_CONTRIBUTION,
  FORM_BLOCK_CONTRIBUTION,
  readDataBlockConfig,
  type DataBlockBinding
} from '../lib/data-blocks/types';
import { dataBlockSurfaceWidth } from '../lib/data-blocks/ports';
import type { NormalizedFrontstageBlockCatalogEntry } from '../lib/block-catalog';
import { useFrontstageDesignPersistence } from './frontstage-page/controllers/use-frontstage-design-persistence';
import { useFrontstagePageRefresh } from './frontstage-page/controllers/use-frontstage-page-refresh';
import { Alert, Button, Divider, Drawer, Empty, Modal, Typography } from 'antd';
import type { CSSProperties, FC, ReactNode, SetStateAction } from 'react';
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useState
} from 'react';
import { createNativeBlockContextCapabilities } from '@1flowbase/page-runtime/browser';
import type { ConsoleFrontstageBlockRuntimeLayer } from '@1flowbase/api-client';

import { useAuthStore } from '../../../state/auth-store';
import { useFrontstageDesignModeStore } from '../../../state/frontstage-design-mode-store';
import type { FrontstagePageContent } from '../api/page-content';
import { fetchFrontstageBlockDeleteImpact } from '../api/block-tree';
import { FrontstagePageTabs } from '../components/FrontstagePageTabs';
import type { JsxStudioRunBlockContextInput } from '../components/jsx-studio/JsxStudioRunPanel';
import {
  PageCanvas,
  type FrontstagePageCanvasRuntimeContext
} from '../components/PageCanvas';
import {
  loadFrontstageStudio,
  prepareFrontstageStudio
} from '../lib/jsx-studio/studio-demand';
import { useBlockI18n } from '../hooks/runtime-i18n/use-block-i18n';
import { useFrontstageBlockCatalog } from '../hooks/use-frontstage-block-catalog';
import { useFrontstagePageCanvasNativePreparations } from '../hooks/use-frontstage-page-canvas-native-preparations';
import { useFrontstagePageCanvasIsolatedPreparations } from '../hooks/use-frontstage-page-canvas-isolated-preparations';
import { useFrontstageRuntimeAssembly } from '../hooks/use-frontstage-runtime-assembly';

import {
  createFrontstageBlockCompositionState,
  updateFrontstageBlockLayout,
  updateFrontstageBlockPresentation,
  updateFrontstagePageLayoutMode
} from '../lib/block-composition';
import { FrontstageRuntimeActivityContext } from '../lib/page-canvas/runtime-activity';
import { FRONTSTAGE_DESIGN_BLUE } from '../lib/design-mode-theme';
import { createFrontstageJsBlockCapabilityHandlers } from '../lib/js-block-capability-handlers';
import { createFrontstageUnavailableBlockContext } from '../lib/native-trusted-block/unavailable-context';
import {
  createFrontstagePageDocument,
  type FrontstageBlockPresentation,
  type FrontstagePageLayoutMode
} from '../lib/page-document';
import { createFrontstagePageRenderPlan } from '../lib/page-canvas/render-plan';
import { createFrontstagePageCanvasBlockCodeReadPlan } from '../lib/page-canvas/runtime-source';
import {
  createFrontstageRootNodeBlocks,
  createFrontstageRuntimeAssemblyBlocks
} from '../lib/page-canvas/runtime-assembly';
import type {
  FrontstageRuntimeDemandByBlockId,
  FrontstageRuntimeDemandPriority
} from '../lib/page-canvas/runtime-demand';
import type { FrontstageNativeBlockContextHost } from '../lib/page-canvas/native-block-context-host';
import { recordFrontstageRuntimeObservation } from '../lib/page-canvas/runtime-observation';
import { usePageSignals } from './frontstage-page/runtime-session/use-page-signals';
import {
  createFrontstagePersistedGridLayout,
  createFrontstageResponsiveLayouts,
  normalizeFrontstageAutomaticResponsiveLayouts,
  type FrontstagePersistedGridLayout
} from '../lib/responsive-grid-layout';
import { getPageDisplayTitle } from '../lib/page-tree';
import { i18nText } from '../../../shared/i18n/text';
import { findMatchingFrontstageBlockCatalogEntry } from './frontstage-page/block-catalog-helpers';
import { toDisplayErrorMessage } from './frontstage-page/page-action-helpers';
import { DESIGN_MODE_PERMISSION } from './frontstage-page/page-constants';
import type { FrontStagePageProps } from './frontstage-page/page-props';
import { FrontstageWorkspaceShell } from './frontstage-page/workspace-shell/FrontstageWorkspaceShell';
import {
  useFrontstageWorkspace,
  useOptionalFrontstageWorkspace
} from './frontstage-page/workspace-shell/workspace-context';
import { useFrontstageRetentionProtection } from './frontstage-page/runtime-session/retention-protection';
import './frontstage-page.css';

type StudioModule = Awaited<ReturnType<typeof loadFrontstageStudio>>;
const CreateDataBlockMenu = lazy(() =>
  import('../components/data-blocks/CreateDataBlockMenu').then((module) => ({
    default: module.CreateDataBlockMenu
  }))
);
const PageWorkspaceActionMenu = lazy(() =>
  import('./frontstage-page/PageWorkspaceActionMenu').then((module) => ({
    default: module.PageWorkspaceActionMenu
  }))
);

const EMPTY_RUNTIME_DEMANDS: FrontstageRuntimeDemandByBlockId = Object.freeze(
  {}
);
const EMPTY_BLOCK_ROOTS: NonNullable<FrontStagePageProps['blockRoots']> = [];

export const FrontStagePage: FC<FrontStagePageProps> = (props) => {
  const workspace = useOptionalFrontstageWorkspace();
  const body = <FrontStagePageBody {...props} />;
  return workspace ? (
    body
  ) : (
    <FrontstageWorkspaceShell {...props}>{body}</FrontstageWorkspaceShell>
  );
};

const FrontStagePageBody: FC<FrontStagePageProps> = ({
  workspaceId,
  pageId,
  tabId,
  runtimeActive = true,
  blockRuntimeAssembly,
  blockRuntimeInputs,
  blockRoots = EMPTY_BLOCK_ROOTS,
  isBlockRootsLoading = false,
  hasBlockRootsLoadError = false,
  isBlockRuntimeRoute = false,
  hasBlockRuntimeLoadError = false,
  onRetryLoadBlockRuntime,
  onNavigateBlock,
  onNavigateTab,
  initialPageTree,
  isPageTreeLoading,
  hasPageTreeLoadError,
  onRetryLoadPageTree,
  pageContent,
  isPageContentLoading,
  hasPageContentLoadError,
  isPageContentPermissionDenied,
  onRetryLoadPageContent,
  onRefreshPage,
  pageTreeMutationError
}) => {
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const actor = useAuthStore((state) => state.actor);
  const me = useAuthStore((state) => state.me);
  const isDesignMode = useFrontstageDesignModeStore(
    (state) => state.isDesignMode
  );
  const setDesignMode = useFrontstageDesignModeStore(
    (state) => state.setDesignMode
  );
  const {
    pageTree,
    selectedPageId,
    selectedPageNode,
    operationStatus,
    isOperationPending,
    handleRenameNode,
    handlePageTabsEnabledChange,
    handlePageTitleChange
  } = useFrontstageWorkspace(pageId);
  const [{ selectedBlockId, source }, setStudioSelection] = useState<{
    selectedBlockId: string | null;
    source: StudioSource | 'failed' | null;
  }>({ selectedBlockId: null, source: null });
  const [shell, setShell] = useState<StudioShell | null>(null);
  const isJsxStudioOpen = source !== null;
  const setSelectedBlockId = useCallback(
    (update: SetStateAction<string | null>) => {
      setStudioSelection((current) => {
        const nextId =
          typeof update === 'function'
            ? update(current.selectedBlockId)
            : update;
        return nextId === current.selectedBlockId
          ? current
          : { selectedBlockId: nextId, source: null };
      });
    },
    []
  );
  const closeStudio = useCallback(() => {
    setStudioSelection((current) =>
      current.source ? { ...current, source: null } : current
    );
  }, []);
  const [studioModule, setStudioModule] = useState<StudioModule | null>(null);
  const FrontstageJsxStudioDrawer = studioModule?.FrontstageJsxStudioDrawer;
  const [draggingBlockIds, setDraggingBlockIds] = useState<ReadonlySet<string>>(
    () => new Set()
  );
  const handleBlockDragActivityChange = useCallback(
    (blockId: string, active: boolean) => {
      setDraggingBlockIds((current) => {
        if (current.has(blockId) === active) return current;
        const next = new Set(current);
        if (active) next.add(blockId);
        else next.delete(blockId);
        return next;
      });
    },
    []
  );
  const {
    savedPageContent,
    setSavedPageContent,
    isBlockSavePending,
    blockSaveError,
    setBlockSaveError,
    pageContentSave,
    blockTreeMutations,
    saveBlockComposition,
    saveStudioBlock,
    saveStudioBlockTitle,
    addBlock
  } = useFrontstageDesignPersistence({
    workspaceId,
    selectedPageId,
    tabId,
    setSelectedBlockId
  });
  const blockCatalog = useFrontstageBlockCatalog({ workspaceId });
  const creatableBlockCatalog = useFrontstageBlockCatalog({
    workspaceId: isDesignMode ? workspaceId : null,
    registrationTarget: 'block'
  });
  const displayedPageContent = savedPageContent ?? pageContent;
  const hasLoadedSelectedPageContent = Boolean(
    selectedPageId && displayedPageContent?.page.id === selectedPageId
  );
  const activePageContent = hasLoadedSelectedPageContent
    ? displayedPageContent
    : undefined;
  const rootBlocks = useMemo(
    () => createFrontstageRootNodeBlocks(blockRoots),
    [blockRoots]
  );
  const displayedPageDocument = useMemo(() => {
    if (!activePageContent) return null;
    const metadata = createFrontstagePageDocument(activePageContent);
    return {
      ...metadata,
      blocks: rootBlocks,
      isEmpty: rootBlocks.length === 0,
      diagnostics: []
    };
  }, [activePageContent, rootBlocks]);
  const assemblyBlocks = useMemo(
    () =>
      createFrontstageRuntimeAssemblyBlocks(blockRuntimeAssembly?.layers ?? []),
    [blockRuntimeAssembly]
  );
  const assemblyTargetId = blockRuntimeAssembly?.layers.at(-1)?.block_id;
  const runtimeInputsByBlockId = useMemo(
    () =>
      assemblyTargetId && blockRuntimeInputs
        ? { [assemblyTargetId]: blockRuntimeInputs }
        : undefined,
    [assemblyTargetId, blockRuntimeInputs]
  );
  const assemblyCanvasContent = useMemo<
    FrontstagePageContent | undefined
  >(() => {
    const target = blockRuntimeAssembly?.layers.at(-1);
    if (!isBlockRuntimeRoute || !selectedPageId || !target) return undefined;
    return {
      page: {
        id: selectedPageId,
        title: selectedPageNode?.title ?? null,
        kind: 'page',
        parentId: null,
        rank: '',
        contentPresentation: 'single'
      },
      tab: {
        id: target.tab_id,
        pageId: selectedPageId,
        title: null,
        rank: '',
        isDefault: true,
        routeSegment: null,
        documentRootUid: target.block_id
      },
      document: { rootUid: target.block_id, payload: {} }
    };
  }, [
    blockRuntimeAssembly,
    isBlockRuntimeRoute,
    selectedPageId,
    selectedPageNode?.title
  ]);
  const rootPageBlockIds = useMemo(
    () => (displayedPageDocument?.blocks ?? []).map((block) => block.id),
    [displayedPageDocument?.blocks]
  );
  const pageSignalCoordinator = usePageSignals({
    pageId: activePageContent?.page.id,
    tabId: activePageContent?.tab.id,
    rootUid: displayedPageDocument?.rootUid,
    blocks: useMemo(() => {
      const blocks = new Map(
        (displayedPageDocument?.blocks ?? []).map((block) => [block.id, block])
      );
      for (const block of assemblyBlocks) blocks.set(block.id, block);
      return [...blocks.values()];
    }, [displayedPageDocument?.blocks, assemblyBlocks])
  });

  const jsBlockCapabilityHandlers = useMemo(
    () =>
      selectedPageId && tabId
        ? createFrontstageJsBlockCapabilityHandlers({
            workspaceId,
            pageId: selectedPageId,
            tabId,
            csrfToken,
            resolveBlockId: (requestId) => {
              const blockId = requestId.split(':')[1];
              return (
                displayedPageDocument?.blocks.find(
                  (candidate) => candidate.id === blockId
                )?.id ??
                assemblyBlocks.find((candidate) => candidate.id === blockId)
                  ?.id ??
                null
              );
            }
          })
        : undefined,
    [
      csrfToken,
      assemblyBlocks,
      displayedPageDocument,
      selectedPageId,
      tabId,
      workspaceId
    ]
  );
  const nativeContextHost = useMemo<
    FrontstageNativeBlockContextHost | undefined
  >(
    () =>
      jsBlockCapabilityHandlers && selectedPageId && tabId
        ? {
            interface: jsBlockCapabilityHandlers.interface,
            openBlock: ({ blockId, inputs }) => {
              if (!onNavigateBlock) {
                throw new Error(
                  'Native Block navigation is not registered by the Frontstage Host.'
                );
              }
              onNavigateBlock(blockId, { inputs });
            },
            observeApiCall: (observation) =>
              recordFrontstageRuntimeObservation({
                actorId: actor?.id ?? 'anonymous',
                workspaceId,
                pageId: selectedPageId,
                tabId,
                blockId: observation.requestId.split(':')[1] ?? '',
                runtimeKind: 'native',
                stage: 'api_wait',
                instanceEpoch: observation.instanceEpoch,
                callId: observation.callId,
                apiCallStatus: observation.status,
                method: observation.method,
                path: observation.path,
                durationMs: observation.durationMs,
                error: observation.error
              })
          }
        : undefined,
    [
      actor?.id,
      jsBlockCapabilityHandlers,
      onNavigateBlock,
      selectedPageId,
      tabId,
      workspaceId
    ]
  );
  const activePageRenderPlan = useMemo(
    () =>
      displayedPageDocument
        ? createFrontstagePageRenderPlan(displayedPageDocument)
        : null,
    [displayedPageDocument]
  );
  const runtimeDemandScope = activePageContent?.page.id ?? '';
  const [runtimeDemandState, setRuntimeDemandState] = useState<{
    scope: string;
    demands: FrontstageRuntimeDemandByBlockId;
  }>(() => ({ scope: runtimeDemandScope, demands: {} }));
  const runtimeDemandsByBlockId =
    runtimeDemandState.scope === runtimeDemandScope
      ? runtimeDemandState.demands
      : EMPTY_RUNTIME_DEMANDS;
  const handleRuntimeDemandChange = useCallback(
    (blockId: string, priority: FrontstageRuntimeDemandPriority) => {
      setRuntimeDemandState((current) => {
        const demands =
          current.scope === runtimeDemandScope ? current.demands : {};
        return demands[blockId] === priority &&
          current.scope === runtimeDemandScope
          ? current
          : {
              scope: runtimeDemandScope,
              demands: { ...demands, [blockId]: priority }
            };
      });
    },
    [runtimeDemandScope]
  );
  const pageCanvasCodeReadPlan = useMemo(
    () =>
      activePageRenderPlan
        ? createFrontstagePageCanvasBlockCodeReadPlan({
            workspaceId,
            renderPlan: activePageRenderPlan
          })
        : null,
    [activePageRenderPlan, workspaceId]
  );
  const runtimeBlocks = useMemo(
    () => [...(displayedPageDocument?.blocks ?? []), ...assemblyBlocks],
    [assemblyBlocks, displayedPageDocument?.blocks]
  );
  const pageCanvasNativePreparations =
    useFrontstagePageCanvasNativePreparations({
      active: runtimeActive,
      actorId: actor?.id,
      actorWorkspaceId: actor?.current_workspace_id,
      readPlan: pageCanvasCodeReadPlan,
      catalogEntries: blockCatalog.isSuccess ? blockCatalog.items : null,
      demandsByBlockId: runtimeDemandsByBlockId
    });
  const pageCanvasIsolatedPreparations =
    useFrontstagePageCanvasIsolatedPreparations({
      actorId: actor?.id,
      actorWorkspaceId: actor?.current_workspace_id,
      workspaceId,
      renderPlan: activePageRenderPlan,
      catalogEntries: blockCatalog.isSuccess ? blockCatalog.items : null
    });
  const assemblyRuntime = useFrontstageRuntimeAssembly({
    active: runtimeActive,
    workspaceId,
    pageId: selectedPageId,
    assembly: blockRuntimeAssembly
  });
  const blockI18n = useBlockI18n(workspaceId, runtimeActive);
  const nativeBlockRuntimeContext = useMemo<FrontstagePageCanvasRuntimeContext>(
    () => ({
      currentUser: actor
        ? Object.freeze({
            id: actor.id,
            displayName:
              me?.nickname?.trim() || me?.name?.trim() || actor.account,
            policy_fingerprint: me?.policy_fingerprint,
            isRoot: actor.effective_display_role === 'root'
          })
        : null,
      workspace: { id: workspaceId },
      application: null,
      theme: { mode: 'light', tokens: {} },
      ui: { locale: blockI18n.locale },
      i18n: blockI18n
    }),
    [actor, me?.name, me?.nickname, me?.policy_fingerprint, blockI18n, workspaceId]
  );
  const createTrialBlockContext = useMemo(() => {
    if (!jsBlockCapabilityHandlers || !selectedPageId || !tabId) {
      return undefined;
    }
    return (input: JsxStudioRunBlockContextInput) => {
      const unavailable = createFrontstageUnavailableBlockContext(input.plan);
      const capabilities = createNativeBlockContextCapabilities({
        requestId: input.requestId,
        instanceEpoch: input.instanceEpoch,
        isCurrentInstance: input.isCurrentInstance,
        interfaceHandler: jsBlockCapabilityHandlers.interface,
        outputs: unavailable.outputs,
        openBlock: ({ blockId, inputs }) => {
          if (!onNavigateBlock) {
            throw new Error(
              'Native Block navigation is not registered by the Frontstage Host.'
            );
          }
          onNavigateBlock(blockId, { inputs });
        },
        observeApiCall: input.observeApiCall
      });
      return {
        ...unavailable,
        ...nativeBlockRuntimeContext,
        page: {
          id: selectedPageId,
          route: activePageContent?.tab.routeSegment ?? selectedPageId,
          ...(activePageContent?.page.title
            ? { title: activePageContent.page.title }
            : {})
        },
        ...capabilities,
        props: { ...input.plan.props }
      };
    };
  }, [
    activePageContent?.page.title,
    activePageContent?.tab.routeSegment,
    jsBlockCapabilityHandlers,
    nativeBlockRuntimeContext,
    onNavigateBlock,
    selectedPageId,
    tabId
  ]);
  const blockCompositionState = useMemo(
    () =>
      displayedPageDocument
        ? createFrontstageBlockCompositionState(
            displayedPageDocument,
            selectedBlockId
          )
        : null,
    [displayedPageDocument, selectedBlockId]
  );
  const hasOperationError =
    operationStatus === 'error' || Boolean(pageTreeMutationError);
  const isPageContentSavePending =
    isBlockSavePending || pageContentSave.saving || pageContentSave.isPending;
  const pageContentSaveError =
    blockSaveError ??
    (pageContentSave.error
      ? toDisplayErrorMessage(pageContentSave.error)
      : null);
  useFrontstageRetentionProtection(
    isJsxStudioOpen ||
      isPageContentSavePending ||
      isOperationPending ||
      Boolean(pageContentSaveError)
  );
  const { handlePageRefresh, isPageRefreshPending, pageRefreshError } =
    useFrontstagePageRefresh({
      selectedPageId,
      tabId,
      onRefreshPage,
      isOperationPending,
      isPageContentSavePending,
      setSavedPageContent,
      rootBlocks,
      assemblyBlocks,
      pageCanvasNativePreparations,
      assemblyRuntime
    });
  const canAddBlock =
    Boolean(activePageContent) &&
    !isPageContentLoading &&
    !hasPageContentLoadError &&
    !isBlockRootsLoading &&
    !hasBlockRootsLoadError &&
    !isPageContentSavePending;
  const operationStatusText = isOperationPending
    ? i18nText('frontstage', 'auto.saving')
    : pageTreeMutationError
      ? toDisplayErrorMessage(pageTreeMutationError)
      : i18nText('frontstage', 'auto.operation_failed');

  const designAccess = useConsoleOperationAccessStatus(DESIGN_MODE_PERMISSION);
  const canEnterDesignMode = designAccess === 'allowed';
  const hasResolvedDesignModePermission = designAccess !== 'loading';
  const selectedBlockIndex =
    blockCompositionState?.selectedBlockId === selectedBlockId
      ? blockCompositionState.document.blocks.findIndex(
          (block) => block.id === selectedBlockId
        )
      : -1;
  const selectedBlock = blockRuntimeAssembly
    ? (assemblyBlocks.find((block) => block.id === selectedBlockId) ?? null)
    : selectedBlockIndex >= 0
      ? blockCompositionState?.document.blocks[selectedBlockIndex]
      : null;
  const canShowSelectedBlockActions = Boolean(
    canEnterDesignMode &&
    isDesignMode &&
    (blockRuntimeAssembly || activePageContent) &&
    (blockRuntimeAssembly || blockCompositionState) &&
    selectedBlock
  );
  const matchingJsBlockCatalogEntry = useMemo(
    () =>
      findMatchingFrontstageBlockCatalogEntry(
        selectedBlock,
        blockCatalog.items
      ),
    [blockCatalog.items, selectedBlock]
  );
  useEffect(() => {
    setSavedPageContent(null);
    setSelectedBlockId(null);
    setBlockSaveError(null);
  }, [
    workspaceId,
    selectedPageId,
    tabId,
    setSavedPageContent,
    setBlockSaveError,
    setSelectedBlockId
  ]);

  useEffect(() => {
    setSavedPageContent(null);
    setStudioSelection((current) => {
      if (assemblyTargetId || rootBlocks.some((block) => block.id === current.selectedBlockId)) {
        return current;
      }
      return current.selectedBlockId === null && !current.source
        ? current
        : { selectedBlockId: null, source: null };
    });
  }, [assemblyTargetId, rootBlocks, setSavedPageContent]);

  useEffect(() => {
    if (!canShowSelectedBlockActions || (!runtimeActive && !studioModule)) {
      closeStudio();
    }
  }, [canShowSelectedBlockActions, closeStudio, runtimeActive, studioModule]);

  useEffect(() => {
    if (
      hasResolvedDesignModePermission &&
      !canEnterDesignMode &&
      isDesignMode
    ) {
      setDesignMode(false);
    }
  }, [
    canEnterDesignMode,
    hasResolvedDesignModePermission,
    isDesignMode,
    setDesignMode
  ]);

  useEffect(() => {
    if (designAccess === 'denied' || !isDesignMode) {
      setSelectedBlockId(null);
    }
  }, [designAccess, isDesignMode, setSelectedBlockId]);

  const selectedPageDisplayTitle = getPageDisplayTitle(
    pageTree,
    selectedPageId
  );
  const selectedPageLabel = selectedPageDisplayTitle
    ? blockI18n.t(selectedPageDisplayTitle)
    : selectedPageId
      ? i18nText('frontstage', 'auto.page_with_id', { value1: selectedPageId })
      : null;
  const designActions = useMemo(() => {
    if (!canEnterDesignMode || !isDesignMode) {
      return undefined;
    }

    return {
      onEditCode: (blockId: string, windowShell: StudioShell) => {
        if (
          !selectedPageId ||
          (selectedBlockId === blockId && source && source !== 'failed')
        ) return;
        setShell(windowShell);
        const snapshot = openStudioSource(workspaceId, selectedPageId, blockId);
        setStudioSelection({ selectedBlockId: blockId, source: snapshot });
        if (!studioModule) {
          // The module is common to all blocks. Only the current request can
          // fail this selection; resolving a module never reopens a closed one.
          void loadFrontstageStudio().then(setStudioModule, () => {
            setStudioSelection((current) =>
              current.source === snapshot
                ? { ...current, source: 'failed' }
                : current
            );
          });
        }
        void prepareFrontstageStudio().catch(() => undefined);
      },
      onDelete: (blockId: string) => {
        const node = blockRoots.find(
          (candidate) => candidate.block_id === blockId
        );
        if (!selectedPageId || !node) return;
        void fetchFrontstageBlockDeleteImpact(
          workspaceId,
          selectedPageId,
          blockId
        )
          .then(async (impact) => {
            if (impact.affected_count === 1) {
              await blockTreeMutations.deleteLeaf.mutateAsync({
                block_id: blockId,
                parent_block_id: null,
                tab_id: node.tab_id
              });
            } else {
              await blockTreeMutations.deleteSubtree.mutateAsync({
                block_id: blockId,
                parent_block_id: null,
                tab_id: node.tab_id,
                input: { expected_affected_count: impact.affected_count }
              });
            }
          })
          .catch((error) => setBlockSaveError(toDisplayErrorMessage(error)));
      }
    };
  }, [
    canEnterDesignMode,
    isDesignMode,
    blockRoots,
    blockTreeMutations.deleteLeaf,
    blockTreeMutations.deleteSubtree,
    selectedPageId,
    workspaceId,
    selectedBlockId,
    source,
    studioModule,
    setBlockSaveError
  ]);

  if (initialPageTree === undefined && isPageTreeLoading) {
    return (
      <>
        <section className="frontstage-page-workspace">
          <header className="frontstage-page-workspace__header">
            <Typography.Title
              className="frontstage-page-workspace__title"
              level={4}
            >
              {i18nText('frontstage', 'auto.page_tree_loading_ellipsis')}
            </Typography.Title>
          </header>
          <Divider style={{ margin: 0 }} />
          <div className="frontstage-page-workspace__body">
            <Empty
              description={
                <Typography.Text>
                  {i18nText('frontstage', 'auto.page_tree_loading_wait')}
                </Typography.Text>
              }
            />
          </div>
        </section>
      </>
    );
  }

  if (initialPageTree === undefined && hasPageTreeLoadError) {
    return (
      <>
        <section className="frontstage-page-workspace">
          <header className="frontstage-page-workspace__header">
            <Typography.Title
              className="frontstage-page-workspace__title"
              level={4}
            >
              {i18nText('frontstage', 'auto.page_tree_load_failed')}
            </Typography.Title>
          </header>
          <Divider style={{ margin: 0 }} />
          <div className="frontstage-page-workspace__body">
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={
                <Typography.Text>
                  {i18nText('frontstage', 'auto.page_tree_load_failed_retry')}
                </Typography.Text>
              }
            >
              <Button type="primary" onClick={onRetryLoadPageTree}>
                {i18nText('frontstage', 'auto.retry')}
              </Button>
            </Empty>
          </div>
        </section>
      </>
    );
  }

  const renderPageTreeErrorBanner = hasPageTreeLoadError ? (
    <Alert
      style={{ marginBottom: 12 }}
      title={i18nText('frontstage', 'auto.page_tree_load_failed')}
      description={i18nText('frontstage', 'auto.page_tree_load_failed_recover')}
      type="error"
      showIcon
      action={
        onRetryLoadPageTree ? (
          <Button size="small" onClick={() => onRetryLoadPageTree()}>
            {i18nText('frontstage', 'auto.retry')}
          </Button>
        ) : null
      }
    />
  ) : null;

  const handlePageLayoutModeChange = (layoutMode: FrontstagePageLayoutMode) => {
    if (
      !blockCompositionState ||
      !activePageContent ||
      blockCompositionState.document.layoutMode === layoutMode
    ) {
      return;
    }

    let next = updateFrontstagePageLayoutMode(
      blockCompositionState,
      layoutMode
    );
    if (layoutMode === 'auto') {
      const responsiveLayouts = createFrontstageResponsiveLayouts(
        next.document.blocks.map((block) => ({
          blockId: block.id,
          layout: block.layout,
          presentation: block.presentation
        }))
      );
      const normalizedLayouts = createFrontstagePersistedGridLayout(
        normalizeFrontstageAutomaticResponsiveLayouts(responsiveLayouts)
      );
      for (const [blockId, blockLayouts] of Object.entries(normalizedLayouts)) {
        next = updateFrontstageBlockLayout(next, blockId, blockLayouts);
      }
    }

    void saveBlockComposition(activePageContent, next);
  };

  const handleAddBlock = (
    entry: NormalizedFrontstageBlockCatalogEntry,
    binding?: DataBlockBinding
  ) =>
    addBlock({
      canAddBlock,
      blockCatalog,
      activePageContent,
      blockCompositionState,
      entry,
      dataBlockConfig: binding
        ? entry.contributionCode === TABLE_BLOCK_CONTRIBUTION
          ? createTableBlockConfig(binding)
          : entry.contributionCode === FORM_BLOCK_CONTRIBUTION
            ? createFormBlockConfig(binding)
            : undefined
        : undefined
    });

  const canEditPageTree = canEnterDesignMode && isDesignMode;
  const handleCanvasResponsiveLayoutSave = (
    layouts: FrontstagePersistedGridLayout,
    presentationPatch?: {
      blockId: string;
      presentation: FrontstageBlockPresentation;
    }
  ) => {
    if (!blockCompositionState || !activePageContent) return;
    let next = blockCompositionState;
    for (const [blockId, blockLayouts] of Object.entries(layouts)) {
      next = updateFrontstageBlockLayout(next, blockId, blockLayouts);
    }
    if (presentationPatch) {
      next = updateFrontstageBlockPresentation(
        next,
        presentationPatch.blockId,
        presentationPatch.presentation
      );
    }
    void saveBlockComposition(activePageContent, next);
  };
  const runtimeValidationError =
    pageCanvasNativePreparations.validationError ??
    assemblyRuntime.validationError;
  const runtimeVisible =
    runtimeActive &&
    !pageCanvasNativePreparations.isValidating &&
    !assemblyRuntime.isValidating &&
    !runtimeValidationError;
  const assemblyLayers = blockRuntimeAssembly?.layers ?? [];
  let assemblyPageIndex = -1;
  assemblyLayers.forEach((layer, index) => {
    if (layer.presentation === 'page') assemblyPageIndex = index;
  });
  const assemblyPageLayer =
    assemblyPageIndex >= 0 ? assemblyLayers[assemblyPageIndex] : undefined;
  const nestedAssemblyPageLayer = assemblyPageLayer?.parent_block_id
    ? assemblyPageLayer
    : undefined;
  const assemblyOverlays = assemblyLayers.slice(assemblyPageIndex + 1);
  const renderAssemblyLayerCanvas = (
    layer: ConsoleFrontstageBlockRuntimeLayer
  ) => (
    <PageCanvas
      content={assemblyCanvasContent}
      runtimeBlocks={assemblyBlocks}
      runtimeInputsByBlockId={runtimeInputsByBlockId}
      selectedBlockId={
        canEnterDesignMode && isDesignMode ? selectedBlockId : null
      }
      onSelectBlock={
        canEnterDesignMode && isDesignMode
          ? (blockId) => {
              setSelectedBlockId((currentBlockId) =>
                currentBlockId === blockId ? null : blockId
              );
            }
          : undefined
      }
      runtimePreparations={assemblyRuntime.preparations}
      runtimeContext={nativeBlockRuntimeContext}
      nativeContextHost={nativeContextHost}
      renderBlockIds={[layer.block_id]}
      sharedSignalCoordinator={pageSignalCoordinator}
      onRuntimeRefresh={assemblyRuntime.refreshBlock}
      isDesignMode={canEnterDesignMode && isDesignMode}
      designActions={designActions}
      toolbarDisabled={isPageContentSavePending}
      onResponsiveLayoutSave={
        canEnterDesignMode && isDesignMode
          ? handleCanvasResponsiveLayoutSave
          : undefined
      }
      showTitle={false}
    />
  );
  const renderAssemblyOverlays = (index = 0): ReactNode => {
    const layer = assemblyOverlays[index];
    if (!layer) return null;
    const title = layer.title ? blockI18n.t(layer.title) : layer.title;
    const surfaceBlock = assemblyBlocks.find(
      (block) => block.id === layer.block_id
    );
    const surfaceWidth = dataBlockSurfaceWidth(
      surfaceBlock ? readDataBlockConfig(surfaceBlock.props) : null
    );
    const parentLayer = assemblyLayers.find(
      (candidate) => candidate.block_id === layer.parent_block_id
    );
    const closeBlock = () =>
      onNavigateBlock?.(
        parentLayer?.presentation === 'page'
          ? null
          : (parentLayer?.block_id ?? null)
      );
    // A nested drag also suspends its ancestors' Escape-close handlers.
    const keyboard = !assemblyOverlays
      .slice(index)
      .some((candidate) => draggingBlockIds.has(candidate.block_id));
    const content = (
      <>
        {renderAssemblyLayerCanvas(layer)}
        {renderAssemblyOverlays(index + 1)}
      </>
    );

    if (layer.presentation === 'drawer') {
      return (
        <Drawer
          open={runtimeVisible}
          keyboard={keyboard}
          forceRender
          title={title}
          size={
            typeof surfaceWidth === 'number'
              ? `min(${surfaceWidth}px, 92vw)`
              : surfaceWidth
          }
          onClose={closeBlock}
        >
          {content}
        </Drawer>
      );
    }
    if (layer.presentation === 'modal') {
      return (
        <Modal
          open={runtimeVisible}
          keyboard={keyboard}
          forceRender
          footer={null}
          title={title}
          width={surfaceWidth}
          onCancel={closeBlock}
        >
          {content}
        </Modal>
      );
    }
    return (
      <section
        aria-label={title ?? layer.block_id}
        style={{ border: '1px solid #f0f0f0', borderRadius: 8, padding: 12 }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 8,
            marginBottom: 8
          }}
        >
          <Typography.Text strong>{title}</Typography.Text>
          <Button size="small" onClick={closeBlock}>
            {i18nText('frontstage', 'auto.close')}
          </Button>
        </div>
        {content}
      </section>
    );
  };
  const effectiveContentPresentation =
    activePageContent?.page.contentPresentation ??
    selectedPageNode?.content_presentation;
  const frontstageTabContent = (
    <FrontstageRuntimeActivityContext value={Boolean(runtimeVisible)}>
      {runtimeValidationError ? (
        <Alert
          style={{ margin: 16 }}
          type="error"
          showIcon
          title={i18nText('frontstage', 'auto.block_tree_load_failed')}
          action={
            <Button
              size="small"
              onClick={() => {
                if (pageCanvasNativePreparations.validationError)
                  pageCanvasNativePreparations.retryValidation();
                if (assemblyRuntime.validationError)
                  assemblyRuntime.retryValidation();
              }}
            >
              {i18nText('frontstage', 'auto.retry')}
            </Button>
          }
        />
      ) : null}
      {canEnterDesignMode && isDesignMode && isPageContentSavePending ? (
        <Typography.Text
          type="secondary"
          style={{ marginBottom: 12, display: 'block' }}
        >
          {i18nText('frontstage', 'auto.block_saving')}
        </Typography.Text>
      ) : null}
      {canEnterDesignMode && isDesignMode && pageContentSaveError ? (
        <Alert
          style={{ marginBottom: 12 }}
          title={i18nText('frontstage', 'auto.block_save_failed')}
          description={pageContentSaveError}
          type="error"
          showIcon
        />
      ) : null}
      <div
        style={{
          visibility:
            (activePageContent || nestedAssemblyPageLayer) && !runtimeVisible
              ? 'hidden'
              : undefined
        }}
      >
        {nestedAssemblyPageLayer ? (
          renderAssemblyLayerCanvas(nestedAssemblyPageLayer)
        ) : (
          <PageCanvas
            content={
              selectedPageNode && hasLoadedSelectedPageContent
                ? displayedPageContent
                : undefined
            }
            isLoading={Boolean(
              selectedPageNode && (isPageContentLoading || isBlockRootsLoading)
            )}
            hasError={Boolean(
              selectedPageNode &&
              (hasPageContentLoadError || hasBlockRootsLoadError)
            )}
            isPermissionDenied={Boolean(
              selectedPageNode && isPageContentPermissionDenied
            )}
            selectedBlockId={
              canEnterDesignMode && isDesignMode ? selectedBlockId : null
            }
            onSelectBlock={
              canEnterDesignMode && isDesignMode
                ? (blockId) => {
                    setSelectedBlockId((currentBlockId) =>
                      currentBlockId === blockId ? null : blockId
                    );
                  }
                : undefined
            }
            onRetry={onRetryLoadPageContent}
            runtimePreparations={pageCanvasNativePreparations.preparations}
            isolatedRuntimePreparations={
              pageCanvasIsolatedPreparations.preparations
            }
            isolatedRuntimePreparationErrorsByBlockId={
              pageCanvasIsolatedPreparations.errorsByBlockId
            }
            runtimeContext={nativeBlockRuntimeContext}
            nativeContextHost={nativeContextHost}
            renderBlockIds={rootPageBlockIds}
            runtimeBlocks={rootBlocks}
            runtimeInputsByBlockId={runtimeInputsByBlockId}
            sharedSignalCoordinator={pageSignalCoordinator}
            onRuntimeDemandChange={handleRuntimeDemandChange}
            onRuntimeInteraction={pageCanvasNativePreparations.noteInteraction}
            onRuntimeRetry={pageCanvasNativePreparations.retryBlock}
            onRuntimeRefresh={pageCanvasNativePreparations.refreshBlock}
            isDesignMode={canEnterDesignMode && isDesignMode}
            designActions={designActions}
            toolbarDisabled={isPageContentSavePending}
            onResponsiveLayoutSave={
              canEnterDesignMode && isDesignMode
                ? handleCanvasResponsiveLayoutSave
                : undefined
            }
            showTitle={false}
          />
        )}
      </div>
      {isBlockRuntimeRoute && hasBlockRuntimeLoadError ? (
        <Alert
          style={{ margin: '8px 16px' }}
          type="error"
          showIcon
          title={i18nText('frontstage', 'auto.block_tree_load_failed')}
          action={
            onRetryLoadBlockRuntime ? (
              <Button size="small" onClick={onRetryLoadBlockRuntime}>
                {i18nText('frontstage', 'auto.retry')}
              </Button>
            ) : undefined
          }
        />
      ) : null}
      {renderAssemblyOverlays()}
      {canEnterDesignMode && isDesignMode && selectedPageNode ? (
        <Suspense fallback={null}>
          <CreateDataBlockMenu
            workspaceId={workspaceId}
            entries={creatableBlockCatalog.items}
            error={creatableBlockCatalog.error}
            onRetry={() => {
              void creatableBlockCatalog.refetch();
            }}
            disabled={!canAddBlock || creatableBlockCatalog.loading}
            loading={isBlockSavePending || creatableBlockCatalog.loading}
            onCreate={handleAddBlock}
          />
        </Suspense>
      ) : null}
    </FrontstageRuntimeActivityContext>
  );

  return (
    <DataBlockPageProvider
      workspaceId={workspaceId}
      pageId={selectedPageId ?? null}
      tabId={activePageContent?.tab.id ?? tabId}
      navigate={onNavigateBlock}
      onDragActivityChange={handleBlockDragActivityChange}
    >
      <>
        <section
          className={[
            'frontstage-page-workspace',
            canEditPageTree && selectedPageNode
              ? 'frontstage-page-workspace--design-selected'
              : null
          ]
            .filter(Boolean)
            .join(' ')}
          data-testid="frontstage-page-workspace"
          data-design-selected={
            canEditPageTree && selectedPageNode ? 'true' : 'false'
          }
          style={
            canEditPageTree && selectedPageNode
              ? ({
                  '--frontstage-design-page-border':
                    FRONTSTAGE_DESIGN_BLUE.borderSelected,
                  '--frontstage-design-page-halo': FRONTSTAGE_DESIGN_BLUE.halo
                } as CSSProperties)
              : undefined
          }
        >
          {selectedPageNode &&
          (selectedPageNode.show_title || canEditPageTree) ? (
            <>
              <header
                className={[
                  'frontstage-page-workspace__header',
                  !selectedPageNode.show_title &&
                    'frontstage-page-workspace__header--compact'
                ]
                  .filter(Boolean)
                  .join(' ')}
              >
                {selectedPageNode.show_title ? (
                  <Typography.Title
                    className="frontstage-page-workspace__title"
                    level={4}
                  >
                    {selectedPageLabel}
                  </Typography.Title>
                ) : null}
                {canEditPageTree ? (
                  <div className="frontstage-page-workspace__page-action">
                    <Suspense fallback={null}>
                      <PageWorkspaceActionMenu
                        show_title={selectedPageNode.show_title}
                        onTitleChange={handlePageTitleChange}
                        disabled={isOperationPending || isPageContentSavePending}
                        refreshing={isPageRefreshPending}
                        tabsEnabled={
                          selectedPageNode.content_presentation === 'tabs'
                        }
                        layoutMode={
                          blockCompositionState?.document.layoutMode ?? 'auto'
                        }
                        onEdit={() => handleRenameNode(selectedPageNode)}
                        onRefresh={() => void handlePageRefresh()}
                        onTabsEnabledChange={handlePageTabsEnabledChange}
                        onLayoutModeChange={handlePageLayoutModeChange}
                      />
                    </Suspense>
                  </div>
                ) : null}
              </header>
              {selectedPageNode.show_title ? (
                <Divider style={{ margin: 0 }} />
              ) : null}
            </>
          ) : null}
          <div
            className="frontstage-page-workspace__body"
            data-flowbase-frontstage-scroll-owner=""
          >
            {renderPageTreeErrorBanner}
            {isPageRefreshPending ? (
              <Typography.Text
                type="secondary"
                style={{ marginBottom: 12, display: 'block' }}
              >
                {i18nText('frontstage', 'design.refreshing_current_page')}
              </Typography.Text>
            ) : null}
            {pageRefreshError ? (
              <Alert
                style={{ marginBottom: 12 }}
                title={i18nText(
                  'frontstage',
                  'design.refresh_current_page_failed'
                )}
                description={pageRefreshError}
                type="error"
                showIcon
              />
            ) : null}
            {canEnterDesignMode &&
            isDesignMode &&
            (isOperationPending || hasOperationError) ? (
              <Typography.Text
                type={hasOperationError ? 'danger' : 'secondary'}
                style={{ marginBottom: 12, display: 'block' }}
              >
                {operationStatusText}
              </Typography.Text>
            ) : null}
            {selectedPageId &&
            tabId &&
            onNavigateTab &&
            effectiveContentPresentation ? (
              <FrontstagePageTabs
                workspaceId={workspaceId}
                pageId={selectedPageId}
                tabId={tabId}
                presentation={effectiveContentPresentation}
                isDesignMode={canEnterDesignMode && isDesignMode}
                onNavigateTab={onNavigateTab}
              >
                {frontstageTabContent}
              </FrontstagePageTabs>
            ) : (
              frontstageTabContent
            )}
          </div>
        </section>
        {shell && selectedBlock && selectedPageId && (source || studioModule) ? (
          <shell.StudioWindow
            open={runtimeActive && isJsxStudioOpen && canShowSelectedBlockActions}
            owner={`frontstage:${selectedPageId}:${tabId ?? 'tab'}`}
            windowId={`frontstage-jsx-studio:${selectedBlock.id}`}
            testId={`frontstage-jsx-studio-${selectedBlock.id}`}
            onClose={closeStudio}
          >
            {FrontstageJsxStudioDrawer ? (
              <FrontstageJsxStudioDrawer
                initialSource={source === 'failed' ? null : source}
                open={
                  runtimeActive && isJsxStudioOpen && canShowSelectedBlockActions
                }
                initialSection="code"
                workspaceId={workspaceId}
                pageId={selectedPageId}
                tabId={tabId}
                block={selectedBlock}
                pageBlocks={runtimeBlocks}
                catalogEntry={matchingJsBlockCatalogEntry}
                catalogEntries={blockCatalog.items}
                onClose={closeStudio}
                onSaveBlock={saveStudioBlock}
                onSaveBlockTitle={saveStudioBlockTitle}
                runOptions={{
                  createBlockContext: createTrialBlockContext,
                  onPrepareDraftRun: jsBlockCapabilityHandlers?.prepareDraftRun,
                  onRevokeDraftRun: jsBlockCapabilityHandlers?.revokeDraftRun
                }}
              />
            ) : (
              <shell.StudioPending
                retry={source === 'failed'
                  ? () => designActions?.onEditCode(selectedBlock.id, shell)
                  : undefined}
              />
            )}
          </shell.StudioWindow>
        ) : null}
      </>
    </DataBlockPageProvider>
  );
};
