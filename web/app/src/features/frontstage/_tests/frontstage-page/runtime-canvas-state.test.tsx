import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { i18nText } from '../../../../shared/i18n/text';
import type { FrontstageNativePreparedRuntime } from '../../lib/page-canvas/native-runtime-preparation';
import { createNativePreparationSource } from '../page-canvas/fixtures/native-preparation-source';
import type { ConsoleFrontstageBlockNode } from '@1flowbase/api-client';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, expect, vi } from 'vitest';

import { appI18n } from '../../../../shared/i18n/app-i18n';
import { AppProviders } from '../../../../app/AppProviders';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import {
  resetFrontstageDesignModeStore,
  useFrontstageDesignModeStore
} from '../../../../state/frontstage-design-mode-store';
import type {
  FrontstagePageContent,
  SaveFrontstageTabDocumentInput
} from '../../api/page-content';
import {
  createFrontstagePageContentFixture,
  type FrontstagePageContentFixtureOverrides
} from '../frontstage-page-content-fixtures';
import type { NormalizedFrontstageBlockCatalogEntry } from '../../lib/block-catalog';
import {
  insertPageIntoGroup,
  moveNodeInTree,
  removeNodeFromTree,
  renameNodeInTree
} from '../../lib/page-tree';
import { FrontStagePage } from '../../pages/FrontStagePage';

const runtimeI18nApi = vi.hoisted(() => ({
  fetchFrontstageRuntimeI18nCatalog: vi.fn()
}));
vi.mock('../../api/runtime-i18n', () => runtimeI18nApi);

const pageContentSaveHook = vi.hoisted(() => ({
  useFrontstagePageContentSave: vi.fn()
}));
const blockCatalogHook = vi.hoisted(() => ({
  useFrontstageBlockCatalog: vi.fn()
}));
const runtimeSessionsHook = vi.hoisted(() => ({
  useFrontstagePageCanvasNativePreparations: vi.fn((_input?: unknown) => ({
    preparations: createNativePreparationSource([]),
    retryBlock: vi.fn()
  }))
}));
const runtimeAssemblyHook = vi.hoisted(() => ({
  useFrontstageRuntimeAssembly: vi.fn(
    (_input?: { assembly?: { layers: Array<{ block_id: string }> } }) => ({
      preparations: createNativePreparationSource([]),
      retryBlock: vi.fn(),
      refreshBlock: vi.fn(),
      isValidating: false,
      validationError: null as Error | null,
      retryValidation: vi.fn()
    })
  )
}));
const blockTreeMutationsHook = vi.hoisted(() => ({
  useFrontstageBlockTreeMutations: vi.fn(() => ({
    create: { mutateAsync: vi.fn(), isPending: false },
    update: { mutateAsync: vi.fn(), isPending: false },
    updateDescriptors: { mutateAsync: vi.fn(), isPending: false },
    move: { mutateAsync: vi.fn(), isPending: false },
    deleteLeaf: { mutateAsync: vi.fn(), isPending: false },
    deleteSubtree: { mutateAsync: vi.fn(), isPending: false },
    saveCode: { mutateAsync: vi.fn(), isPending: false }
  }))
}));
const blockTreeApi = vi.hoisted(() => ({
  fetchFrontstageBlockNode: vi.fn(),
  fetchFrontstageBlockNodeCode: vi.fn()
}));
vi.mock(
  '../../hooks/use-frontstage-page-content-save',
  () => pageContentSaveHook
);
vi.mock('../../hooks/use-frontstage-block-catalog', () => blockCatalogHook);
vi.mock(
  '../../hooks/use-frontstage-page-canvas-native-preparations',
  () => runtimeSessionsHook
);
vi.mock(
  '../../hooks/use-frontstage-runtime-assembly',
  () => runtimeAssemblyHook
);
vi.mock(
  '../../hooks/use-frontstage-block-tree-mutations',
  () => blockTreeMutationsHook
);
vi.mock('../../api/block-tree', () => blockTreeApi);
vi.mock('../../components/jsx-studio/FrontstageJsxStudioDrawer', () => ({
  FrontstageJsxStudioDrawer: ({
    block,
    open
  }: {
    block: { id: string };
    open: boolean;
  }) =>
    open ? <div data-testid="jsx-studio-drawer">studio:{block.id}</div> : null
}));

const SLOW_FRONTSTAGE_TEST_TIMEOUT = 20_000;

vi.setConfig({ testTimeout: SLOW_FRONTSTAGE_TEST_TIMEOUT });

afterEach(() => vi.unstubAllGlobals());

type TestFrontStageTreeNode = {
  id: string;
  title: string | null;
  icon?: string | null;
  tooltip?: string | null;
  is_hidden?: boolean;
  show_title?: boolean;
  kind: 'group' | 'page';
  children?: TestFrontStageTreeNode[];
};

type FrontstagePageContentSaveState = {
  save: ReturnType<typeof vi.fn>;
  saving: boolean;
  isPending: boolean;
  error: Error | null;
  reset: ReturnType<typeof vi.fn>;
  clearError: ReturnType<typeof vi.fn>;
};

function authenticate(permissions: string[]) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: {
      id: 'actor-1',
      account: 'normal-user',
      effective_display_role: 'developer',
      current_workspace_id: 'workspace-1'
    },
    me: {
      id: 'user-1',
      account: 'normal-user',
      email: 'user@example.com',
      phone: null,
      nickname: 'Normal User',
      name: 'Normal User',
      avatar_url: null,
      introduction: '',
      effective_display_role: 'developer',
      policy_fingerprint: 'fixture-policy'
    }
  });
  seedAccessFixture(permissions);
}

function createBackendPage(pageId: string): TestFrontStageTreeNode {
  return {
    id: pageId,
    title: `页面 ${pageId}`,
    show_title: true,
    kind: 'page'
  };
}

function updateNodeMetadataInTree(
  nodes: TestFrontStageTreeNode[],
  nodeId: string,
  input: { icon?: string | null; tooltip?: string | null; isHidden?: boolean }
): TestFrontStageTreeNode[] {
  return nodes.map((node) => {
    const nextNode =
      node.id === nodeId
        ? {
            ...node,
            icon: Object.prototype.hasOwnProperty.call(input, 'icon')
              ? input.icon
              : node.icon,
            tooltip: Object.prototype.hasOwnProperty.call(input, 'tooltip')
              ? input.tooltip
              : node.tooltip,
            is_hidden: Object.prototype.hasOwnProperty.call(input, 'isHidden')
              ? input.isHidden
              : node.is_hidden
          }
        : node;

    return {
      ...nextNode,
      children: nextNode.children
        ? updateNodeMetadataInTree(nextNode.children, nodeId, input)
        : nextNode.children
    };
  });
}

function createPageContent(
  overrides: FrontstagePageContentFixtureOverrides = {}
): FrontstagePageContent {
  return createFrontstagePageContentFixture(overrides);
}

function createSavedPageContentFromInput(
  input: SaveFrontstageTabDocumentInput
): FrontstagePageContent {
  return createPageContent({
    schema: {
      rootUid: 'root-1',
      payload: input.payload
    },
    root: {
      uid: 'root-1',
      payload: input.payload
    }
  });
}

function createTestNodeId() {
  return crypto.randomUUID();
}

function FrontStagePageHarness({
  workspaceId = 'workspace-1',
  pageId,
  onNavigatePage,
  initialPageTree,
  pageContent,
  isPageContentLoading,
  hasPageContentLoadError,
  blockRuntimeAssembly
}: {
  workspaceId?: string;
  pageId?: string;
  onNavigatePage?: (pageId?: string) => void;
  initialPageTree?: TestFrontStageTreeNode[];
  pageContent?: FrontstagePageContent;
  isPageContentLoading?: boolean;
  hasPageContentLoadError?: boolean;
  blockRuntimeAssembly?: React.ComponentProps<
    typeof FrontStagePage
  >['blockRuntimeAssembly'];
}) {
  const [pageTree, setPageTree] = useState<TestFrontStageTreeNode[]>(
    initialPageTree ?? []
  );
  const legacyFixtureBlocks =
    pageContent?.document.payload !== null &&
    typeof pageContent?.document.payload === 'object' &&
    !Array.isArray(pageContent.document.payload) &&
    Array.isArray(
      (pageContent.document.payload as Record<string, unknown>).blocks
    )
      ? ((pageContent.document.payload as Record<string, unknown>)
          .blocks as Array<Record<string, unknown>>)
      : [];
  const blockRoots = legacyFixtureBlocks.map(
    (block, index): ConsoleFrontstageBlockNode => ({
      block_id: String(block.id),
      workspace_id: workspaceId,
      page_id: pageId ?? pageContent?.page.id ?? 'page-1',
      tab_id: pageContent?.tab.id ?? 'tab-1',
      parent_block_id: null,
      rank: String(index + 1).padStart(6, '0'),
      presentation:
        block.presentation === 'drawer' ||
        block.presentation === 'modal' ||
        block.presentation === 'inline'
          ? block.presentation
          : 'page',
      title: typeof block.title === 'string' ? block.title : null,
      description:
        typeof block.description === 'string' ? block.description : null,
      schema_version: 1,
      code_ref:
        typeof block.codeRef === 'string'
          ? block.codeRef
          : `frontstage.block.${String(block.id)}`,
      input_mapping: {},
      output_mapping: {},
      runtime_descriptor: block,
      created_at: '2026-08-16T00:00:00Z',
      updated_at: '2026-08-16T00:00:00Z'
    })
  );

  return (
    <FrontStagePage
      workspaceId={workspaceId}
      pageId={pageId}
      onNavigatePage={onNavigatePage}
      initialPageTree={pageTree}
      pageContent={pageContent}
      blockRoots={blockRoots}
      isPageContentLoading={isPageContentLoading}
      hasPageContentLoadError={hasPageContentLoadError}
      blockRuntimeAssembly={blockRuntimeAssembly}
      isBlockRuntimeRoute={Boolean(blockRuntimeAssembly)}
      onCreateGroupNode={(input) => {
        const groupNode = {
          id: createTestNodeId(),
          title: input.title,
          icon: input.icon,
          tooltip: input.tooltip,
          kind: 'group' as const,
          children: []
        };
        setPageTree((currentTree) => [...currentTree, groupNode]);
        return Promise.resolve({ id: groupNode.id, kind: groupNode.kind });
      }}
      onCreatePageNode={(input) => {
        const pageNode = {
          id: createTestNodeId(),
          title: input.title,
          icon: input.icon,
          tooltip: input.tooltip,
          kind: 'page' as const
        };
        setPageTree((currentTree) =>
          input.parentId
            ? insertPageIntoGroup(currentTree, input.parentId, pageNode)
            : [...currentTree, pageNode]
        );
        return Promise.resolve({ id: pageNode.id, kind: pageNode.kind });
      }}
      onRenamePageNode={(nodeId, input) => {
        setPageTree((currentTree) =>
          updateNodeMetadataInTree(
            renameNodeInTree(currentTree, nodeId, input.title ?? ''),
            nodeId,
            {
              icon: input.icon,
              tooltip: input.tooltip
            }
          )
        );
        return Promise.resolve({ id: nodeId, kind: 'page' });
      }}
      onMovePageNode={(nodeId, input) => {
        setPageTree((currentTree) =>
          moveNodeInTree(currentTree, nodeId, input.rank === '000000' ? -1 : 1)
        );
        return Promise.resolve({ id: nodeId, kind: 'page' });
      }}
      onDeletePageNode={(nodeId) => {
        setPageTree((currentTree) => removeNodeFromTree(currentTree, nodeId));
        return Promise.resolve();
      }}
    />
  );
}

function renderPage(
  pageId?: string,
  onNavigatePage?: (pageId?: string) => void
) {
  return render(
    <AppProviders>
      <FrontStagePageHarness
        pageId={pageId}
        onNavigatePage={onNavigatePage}
        initialPageTree={pageId ? [createBackendPage(pageId)] : undefined}
      />
    </AppProviders>
  );
}

function renderPageWithInitialTree(
  pageTree: TestFrontStageTreeNode[],
  pageId?: string,
  onNavigatePage?: (pageId?: string) => void
) {
  return render(
    <AppProviders>
      <FrontStagePageHarness
        pageId={pageId}
        onNavigatePage={onNavigatePage}
        initialPageTree={pageTree}
      />
    </AppProviders>
  );
}

function mockPageContentSaveState(
  overrides: Partial<FrontstagePageContentSaveState> = {}
): FrontstagePageContentSaveState {
  const state = {
    save: vi.fn((input: SaveFrontstageTabDocumentInput) =>
      Promise.resolve(createSavedPageContentFromInput(input))
    ),
    saving: false,
    isPending: false,
    error: null,
    reset: vi.fn(),
    clearError: vi.fn(),
    ...overrides
  };

  pageContentSaveHook.useFrontstagePageContentSave.mockReturnValue(state);
  return state;
}

function createCatalogEntry(
  overrides: Partial<NormalizedFrontstageBlockCatalogEntry> = {}
): NormalizedFrontstageBlockCatalogEntry {
  return {
    id: '1flowbase:frontstage.js-ui-block',
    runtimeKind: 'native_react',
    installationId: 'builtin-installation',
    providerCode: '1flowbase',
    pluginId: 'builtin-frontstage',
    pluginVersion: '1.0.0',
    contributionCode: 'frontstage.js-ui-block',
    title: '空白 JS Block',
    entry: 'index.js',
    permissions: {
      network: 'none',
      storage: 'none',
      secrets: 'none'
    },
    contextContract: {
      primitives: [],
      inputSchema: {}
    },
    uiCapabilities: [],
    raw: {} as NormalizedFrontstageBlockCatalogEntry['raw'],
    ...overrides
  };
}

function createCatalogMatchedBlockPayload(
  overrides: Record<string, unknown> = {}
): Record<string, unknown> {
  return {
    id: 'frontstage-js-block-1',
    renderer_version: 'v1',
    codeRef: 'frontstage-js-block-1-code',
    catalog: {
      providerCode: '1flowbase',
      installationId: 'builtin-installation'
    },
    contribution: {
      pluginId: 'builtin-frontstage',
      pluginVersion: '1.0.0',
      code: 'frontstage.js-ui-block'
    },
    props: {
      title: 'Landing hero'
    },
    'x-layout': {
      order: 0,
      region: 'main'
    },
    runtime: {
      kind: 'native_react',
      entry: 'index.js',
      hint: 'native_react'
    },
    ...overrides
  };
}

function mockFrontstageBlockCatalog(
  items: NormalizedFrontstageBlockCatalogEntry[] = []
) {
  blockCatalogHook.useFrontstageBlockCatalog.mockReturnValue({
    items,
    diagnostics: [],
    loading: false,
    error: null
  });
}

describe('FrontStagePage - runtime canvas state', () => {
  beforeEach(async () => {
    await appI18n.changeLanguage('zh_Hans');
    resetAuthStore();
    resetFrontstageDesignModeStore();
    vi.clearAllMocks();
    runtimeI18nApi.fetchFrontstageRuntimeI18nCatalog.mockImplementation(
      async (locale: string) => ({ locale, messages: {}, catalog_revision: 1, digest: locale })
    );
    mockPageContentSaveState();
    mockFrontstageBlockCatalog();
    runtimeSessionsHook.useFrontstagePageCanvasNativePreparations.mockImplementation(
      () => ({
        preparations: createNativePreparationSource([]),
        retryBlock: vi.fn()
      })
    );
    runtimeAssemblyHook.useFrontstageRuntimeAssembly.mockImplementation(
      ({
        assembly
      }: { assembly?: { layers: Array<{ block_id: string }> } } = {}) => ({
        preparations: createNativePreparationSource(
          (assembly?.layers ?? []).map((layer, slotIndex) => {
            const identityInput = {
              sourceSha256: `digest:${layer.block_id}`,
              compilerAbi: 'test-compiler',
              runtimeAbi: 'test-runtime'
            };
            return {
              blockId: layer.block_id,
              slotIndex,
              priority: 0,
              generation: 1,
              status: 'ready' as const,
              prepared: {
                artifact: {} as FrontstageNativePreparedRuntime['artifact'],
                component: () => <h1>{`source:${layer.block_id}`}</h1>,
                artifactCacheTier: 'miss' as const,
                moduleAssets: [],
                moduleSources: [],
                identityInput
              },
              mountIntent: { blockId: layer.block_id, slotIndex, identityInput }
            };
          })
        ),
        retryBlock: vi.fn(),
        refreshBlock: vi.fn(),
        isValidating: false,
        validationError: null as Error | null,
        retryValidation: vi.fn()
      })
    );
  });

  test.each(['drawer', 'modal', 'inline'] as const)(
    'translates the page and %s descriptor titles on locale changes',
    async (presentation) => {
      authenticate([]);
      runtimeI18nApi.fetchFrontstageRuntimeI18nCatalog.mockImplementation(
        async (locale: string) => ({
          locale,
          messages:
            locale === 'zh_Hans'
              ? { Reports: '报表', 'Account details': '账号详情' }
              : {},
          catalog_revision: 1,
          digest: locale
        })
      );
      const layer = (
        blockId: string,
        kind: 'page' | typeof presentation,
        parent: string | null
      ) => ({
        block_id: blockId,
        tab_id: 'tab-1',
        parent_block_id: parent,
        title: 'Account details',
        presentation: kind,
        schema_version: 1,
        input_mapping: {},
        output_mapping: {},
        runtime_descriptor: {
          renderer_version: 'v1',
          runtime: { kind: 'native_react', entry: 'index.js' }
        },
        code_ref: `frontstage.block.${blockId}`,
        source_revision: 'a'.repeat(64)
      });
      const assembly = {
        layers: [
          layer('base', 'page', null),
          layer('account', presentation, 'base')
        ]
      };
      render(
        <AppProviders>
          <FrontStagePageHarness
            pageId="page-1"
            initialPageTree={[
              { id: 'page-1', title: 'Reports', kind: 'page', show_title: true }
            ]}
            pageContent={createPageContent()}
            blockRuntimeAssembly={assembly}
          />
        </AppProviders>
      );
      expect(
        await screen.findByRole('heading', { name: '报表' })
      ).toBeInTheDocument();
      const role = presentation === 'inline' ? 'region' : 'dialog';
      expect(
        await screen.findByRole(role, { name: '账号详情' })
      ).toBeInTheDocument();
      await act(() => appI18n.changeLanguage('en_US'));
      expect(
        await screen.findByRole('heading', { name: 'Reports' })
      ).toBeInTheDocument();
      expect(
        await screen.findByRole(role, { name: 'Account details' })
      ).toBeInTheDocument();
      expect(assembly.layers[1].title).toBe('Account details');
    }
  );

  test('AC-003 keeps the base PageCanvas mounted while assembly layers render only as overlays', async () => {
    authenticate(['frontstage.page.design']);
    useFrontstageDesignModeStore.getState().setDesignMode(true);
    vi.stubGlobal('IntersectionObserver', undefined);
    const layer = (
      blockId: string,
      presentation: 'page' | 'drawer' | 'modal' | 'inline',
      parentBlockId: string | null
    ) => ({
      block_id: blockId,
      tab_id: 'tab-1',
      parent_block_id: parentBlockId,
      title: `${blockId} shell`,
      presentation,
      schema_version: 1,
      input_mapping: {},
      output_mapping: {},
      runtime_descriptor: {
        renderer_version: 'v1',
        runtime: { kind: 'native_react', entry: 'index.js' }
      },
      code_ref: `frontstage.block.${blockId}`,
      source_revision: 'a'.repeat(64)
    });
    const assembly = {
      layers: [
        layer('assembly-root', 'page', null),
        layer('assembly-chapter', 'drawer', 'assembly-root'),
        layer('assembly-content', 'inline', 'assembly-chapter')
      ]
    };

    render(
      <AppProviders>
        <FrontStagePageHarness
          pageId="page-1"
          initialPageTree={[createBackendPage('page-1')]}
          pageContent={createPageContent({
            root: {
              uid: 'root-1',
              payload: {
                blocks: [createCatalogMatchedBlockPayload({ id: 'base-root' })]
              }
            }
          })}
          blockRuntimeAssembly={assembly}
        />
      </AppProviders>
    );

    expect(
      await screen.findByTestId('block-slot-base-root')
    ).toBeInTheDocument();
    expect(
      screen.queryByTestId('block-slot-assembly-root')
    ).not.toBeInTheDocument();
    for (const current of assembly.layers.slice(1)) {
      const host = await screen.findByTestId(
        `frontstage-native-block-root-${current.block_id}`
      );
      await vi.waitFor(() => {
        expect(host.shadowRoot?.textContent).toContain(
          `source:${current.block_id}`
        );
      });
    }
    expect(screen.getAllByText('assembly-chapter shell')).not.toHaveLength(0);
    expect(screen.getAllByText('assembly-content shell')).not.toHaveLength(0);
    expect(blockTreeApi.fetchFrontstageBlockNode).not.toHaveBeenCalled();
    expect(blockTreeApi.fetchFrontstageBlockNodeCode).not.toHaveBeenCalled();
    expect(
      runtimeSessionsHook.useFrontstagePageCanvasNativePreparations
    ).toHaveBeenCalledWith(
      expect.objectContaining({ readPlan: expect.any(Object) })
    );
    expect(
      runtimeAssemblyHook.useFrontstageRuntimeAssembly
    ).toHaveBeenCalledWith(expect.objectContaining({ assembly }));
    const assemblyContentSlot = screen.getByTestId(
      'block-slot-assembly-content'
    );
    await act(async () => {
      fireEvent.click(assemblyContentSlot);
      await vi.dynamicImportSettled();
    });
    fireEvent.click(
      await within(assemblyContentSlot).findByRole('button', {
        name: i18nText('frontstage', 'auto.edit_block')
      })
    );
    expect(await screen.findByTestId('jsx-studio-drawer')).toHaveTextContent(
      'studio:assembly-content'
    );
    fireEvent.click(
      within(assemblyContentSlot).getByRole('button', {
        name: i18nText('frontstage', 'auto.more_block_operations')
      })
    );
    expect(
      await screen.findByRole('menuitem', {
        name: (name) => name.includes(i18nText('frontstage', 'auto.refresh'))
      })
    ).toBeInTheDocument();
  });

  test('AC-001 renders the last nested page layer as the primary canvas', async () => {
    authenticate([]);
    vi.stubGlobal('IntersectionObserver', undefined);
    const layer = (
      blockId: string,
      parentBlockId: string | null,
      presentation: 'page' | 'drawer' | 'modal' | 'inline' = 'page'
    ) => ({
      block_id: blockId,
      tab_id: 'tab-1',
      parent_block_id: parentBlockId,
      title: `${blockId} shell`,
      presentation,
      schema_version: 1,
      input_mapping: {},
      output_mapping: {},
      runtime_descriptor: {
        renderer_version: 'v1',
        runtime: { kind: 'native_react', entry: 'index.js' }
      },
      code_ref: `frontstage.block.${blockId}`,
      source_revision: 'a'.repeat(64)
    });

    render(
      <AppProviders>
        <FrontStagePageHarness
          pageId="page-1"
          initialPageTree={[createBackendPage('page-1')]}
          pageContent={createPageContent({
            root: {
              uid: 'root-1',
              payload: {
                blocks: [createCatalogMatchedBlockPayload({ id: 'base-root' })]
              }
            }
          })}
          blockRuntimeAssembly={{
            layers: [
              layer('assembly-root', null),
              layer('assembly-nested-page', 'assembly-root'),
              layer('assembly-nested-drawer', 'assembly-nested-page', 'drawer')
            ]
          }}
        />
      </AppProviders>
    );

    const host = await screen.findByTestId(
      'frontstage-native-block-root-assembly-nested-page'
    );
    await vi.waitFor(() => {
      expect(host.shadowRoot?.textContent).toContain(
        'source:assembly-nested-page'
      );
    });
    expect(
      screen.queryByTestId('block-slot-base-root')
    ).not.toBeInTheDocument();
    expect(
      screen.queryByTestId('block-slot-assembly-root')
    ).not.toBeInTheDocument();
    const drawerHost = await screen.findByTestId(
      'frontstage-native-block-root-assembly-nested-drawer'
    );
    await vi.waitFor(() => {
      expect(drawerHost.shadowRoot?.textContent).toContain(
        'source:assembly-nested-drawer'
      );
    });
    expect(
      screen.getByText('assembly-nested-drawer shell')
    ).toBeInTheDocument();
  });

  test('gates a retained nested assembly on its own validation and retries without losing DOM', async () => {
    authenticate([]);
    vi.stubGlobal('IntersectionObserver', undefined);
    const assembly = {
      layers: [
        {
          block_id: 'nested',
          tab_id: 'tab-1',
          parent_block_id: 'parent',
          title: 'Nested',
          presentation: 'page' as const,
          schema_version: 1,
          input_mapping: {},
          output_mapping: {},
          runtime_descriptor: {
            renderer_version: 'v1',
            runtime: { kind: 'native_react', entry: 'index.js' }
          },
          code_ref: 'nested-code',
          source_revision: 'a'.repeat(64)
        }
      ]
    };
    const runtime =
      runtimeAssemblyHook.useFrontstageRuntimeAssembly.getMockImplementation()!(
        { assembly }
      );
    runtimeAssemblyHook.useFrontstageRuntimeAssembly.mockReturnValue(runtime);
    const tree = [createBackendPage('page-1')];
    const content = createPageContent();
    const view = (active: boolean) => (
      <AppProviders>
        <FrontStagePage
          workspaceId="workspace-1"
          pageId="page-1"
          initialPageTree={tree}
          pageContent={content}
          blockRuntimeAssembly={assembly}
          isBlockRuntimeRoute
          runtimeActive={active}
        />
      </AppProviders>
    );
    const utils = render(view(true));
    const host = await screen.findByTestId(
      'frontstage-native-block-root-nested'
    );
    await vi.waitFor(() =>
      expect(host.shadowRoot?.textContent).toContain('source:nested')
    );
    const node = host.shadowRoot?.querySelector('h1');
    utils.rerender(view(false));
    expect(
      runtimeAssemblyHook.useFrontstageRuntimeAssembly
    ).toHaveBeenLastCalledWith(expect.objectContaining({ active: false }));
    runtime.isValidating = true;
    utils.rerender(view(true));
    expect(host).not.toBeVisible();
    expect(
      runtimeAssemblyHook.useFrontstageRuntimeAssembly
    ).toHaveBeenLastCalledWith(expect.objectContaining({ active: true }));
    runtime.isValidating = false;
    runtime.validationError = new Error('offline');
    utils.rerender(view(true));
    expect(host).not.toBeVisible();
    fireEvent.click(
      screen.getByRole('button', {
        name: (name) => name.replace(/\s/gu, '') === i18nText('frontstage', 'auto.retry')
      })
    );
    expect(runtime.retryValidation).toHaveBeenCalledOnce();
    runtime.validationError = null;
    utils.rerender(view(true));
    expect(host).toBeVisible();
    expect(host.shadowRoot?.querySelector('h1')).toBe(node);
  });

  test('shows manager shell and canvas placeholders', () => {
    authenticate(['frontstage.page.design']);
    renderPage('page-1');

    expect(screen.getByTestId('section-page-layout')).toBeInTheDocument();
    expect(
      screen.queryByRole('heading', { name: '前台' })
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole('heading', { name: '页面 page-1' })
    ).toBeInTheDocument();
    expect(screen.queryByText('当前页面：页面 page-1')).not.toBeInTheDocument();
    expect(
      screen
        .getByTestId('frontstage-page-workspace')
        .querySelector('.ant-empty')
    ).toBeInTheDocument();
    expect(screen.getAllByText('页面 page-1').length).toBeGreaterThan(0);
  });

  test('connects the page read plan into Native preparation', async () => {
    authenticate([]);
    mockFrontstageBlockCatalog([createCatalogEntry()]);

    render(
      <AppProviders>
        <FrontStagePageHarness
          pageId="page-1"
          initialPageTree={[createBackendPage('page-1')]}
          pageContent={createPageContent({
            root: {
              uid: 'root-1',
              payload: {
                blocks: [createCatalogMatchedBlockPayload()]
              }
            }
          })}
        />
      </AppProviders>
    );

    expect(
      await screen.findByTestId('block-slot-frontstage-js-block-1')
    ).toBeInTheDocument();
    expect(screen.queryByText('区块加载中...')).not.toBeInTheDocument();
    expect(
      runtimeSessionsHook.useFrontstagePageCanvasNativePreparations
    ).toHaveBeenCalledWith(
      expect.objectContaining({
        readPlan: expect.objectContaining({
          requests: [
            expect.objectContaining({
              blockId: 'frontstage-js-block-1',
              codeRef: 'frontstage-js-block-1-code'
            })
          ]
        })
      })
    );
  });

  test('keeps a catalog-missing block locally loading without Restricted fallback execution', async () => {
    authenticate([]);
    mockFrontstageBlockCatalog([]);

    render(
      <AppProviders>
        <FrontStagePageHarness
          pageId="page-1"
          initialPageTree={[createBackendPage('page-1')]}
          pageContent={createPageContent({
            root: {
              uid: 'root-1',
              payload: {
                blocks: [createCatalogMatchedBlockPayload()]
              }
            }
          })}
        />
      </AppProviders>
    );

    expect(
      await screen.findByTestId('block-slot-frontstage-js-block-1')
    ).toBeInTheDocument();
    expect(screen.queryByText('区块加载中...')).not.toBeInTheDocument();
  });

  test('keeps the empty page tree free of placeholder content', () => {
    authenticate(['frontstage.page.design']);
    renderPage();

    expect(
      screen
        .getByTestId('frontstage-page-workspace')
        .querySelector('.ant-empty')
    ).toBeInTheDocument();
    expect(
      screen
        .queryByTestId('frontstage-page-workspace')
        ?.querySelector('.frontstage-page-workspace__header')
    ).not.toBeInTheDocument();
    expect(
      document
        .querySelector('.frontstage-page-tree-sidebar')
        ?.querySelector('.ant-empty')
    ).not.toBeInTheDocument();
  });

  test('supports nullable page title from initial tree', () => {
    authenticate(['frontstage.page.design']);

    renderPageWithInitialTree([
      {
        id: 'page-null-title',
        title: null,
        kind: 'page'
      }
    ]);

    expect(
      screen.getAllByText(i18nText('frontstage', 'auto.unnamed_page')).length
    ).toBeGreaterThan(0);
  });

  test('uses tree page title as current page label and page header title', () => {
    authenticate(['frontstage.page.design']);

    renderPageWithInitialTree([
      {
        id: 'page-custom-title',
        title: '我的自定义主页',
        show_title: true,
        kind: 'page'
      }
    ]);

    expect(
      screen.getByRole('tree', { name: i18nText('frontstage', 'auto.page_node') })
    ).toContainElement(screen.getByRole('treeitem', { name: '我的自定义主页' }));
    expect(
      screen.getByRole('heading', { name: '我的自定义主页' })
    ).toBeInTheDocument();
    expect(screen.getAllByText('我的自定义主页').length).toBeGreaterThan(0);
  });

  test('shows loading state when page tree is being loaded for the first time', () => {
    authenticate(['frontstage.page.design']);

    render(
      <AppProviders>
        <FrontStagePage workspaceId="workspace-1" isPageTreeLoading />
      </AppProviders>
    );

    expect(
      screen.getByText(
        i18nText('frontstage', 'auto.page_tree_loading_ellipsis')
      )
    ).toBeInTheDocument();
    expect(
      screen.getByText(i18nText('frontstage', 'auto.page_tree_loading_wait'))
    ).toBeInTheDocument();
  });

  test('shows error state with retry when page tree load fails before any cached tree is available', () => {
    authenticate(['frontstage.page.design']);

    const onRetryLoadPageTree = vi.fn();

    render(
      <AppProviders>
        <FrontStagePage
          workspaceId="workspace-1"
          hasPageTreeLoadError
          onRetryLoadPageTree={onRetryLoadPageTree}
        />
      </AppProviders>
    );

    expect(
      screen.getByText(i18nText('frontstage', 'auto.page_tree_load_failed'))
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        i18nText('frontstage', 'auto.page_tree_load_failed_retry')
      )
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole('button', {
        name: (name) =>
          name.replace(/\s/gu, '') === i18nText('frontstage', 'auto.retry')
      })
    );
    expect(onRetryLoadPageTree).toHaveBeenCalledTimes(1);
  });

  test('shows partial error banner when page tree load fails but cached tree exists', () => {
    authenticate(['frontstage.page.design']);

    const onRetryLoadPageTree = vi.fn();

    render(
      <AppProviders>
        <FrontStagePage
          workspaceId="workspace-1"
          pageId="page-1"
          initialPageTree={[
            {
              id: 'page-1',
              title: '页面 内页',
              show_title: true,
              kind: 'page'
            }
          ]}
          hasPageTreeLoadError
          onRetryLoadPageTree={onRetryLoadPageTree}
        />
      </AppProviders>
    );

    expect(
      screen.getByText(i18nText('frontstage', 'auto.page_tree_load_failed'))
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        i18nText('frontstage', 'auto.page_tree_load_failed_recover')
      )
    ).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { name: '页面 内页' })
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole('button', {
        name: (name) =>
          name.replace(/\s/gu, '') === i18nText('frontstage', 'auto.retry')
      })
    );
    expect(onRetryLoadPageTree).toHaveBeenCalledTimes(1);
  });
});
