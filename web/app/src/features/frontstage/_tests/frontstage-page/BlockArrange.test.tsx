import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { useEffect, useState } from 'react';
import { createNativePreparationSource } from '../page-canvas/fixtures/native-preparation-source';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import type { ConsoleFrontstageBlockNode } from '@1flowbase/api-client';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import type { BlockSourceEditorProps } from '../../../../shared/code-block/BlockSourceEditor';
import { AppProviders } from '../../../../app/AppProviders';
import { appI18n } from '../../../../shared/i18n/app-i18n';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import {
  resetFrontstageDesignModeStore,
  useFrontstageDesignModeStore
} from '../../../../state/frontstage-design-mode-store';
import type { FrontstagePageContent } from '../../api/page-content';
import {
  createFrontstagePageContentFixture,
  type FrontstagePageContentFixtureOverrides
} from '../frontstage-page-content-fixtures';
import { FrontStagePage } from '../../pages/FrontStagePage';

vi.setConfig({ testTimeout: 10_000 });

const pageContentSaveHook = vi.hoisted(() => ({
  useFrontstagePageContentSave: vi.fn()
}));
const blockCatalogHook = vi.hoisted(() => ({
  useFrontstageBlockCatalog: vi.fn()
}));
const blockCodeHook = vi.hoisted(() => ({
  useFrontstageBlockCode: vi.fn()
}));
const runtimeSessionsHook = vi.hoisted(() => ({
  useFrontstagePageCanvasNativePreparations: vi.fn(() => ({
    preparations: createNativePreparationSource([]),
    retryBlock: vi.fn()
  }))
}));
const blockTreeMutations = vi.hoisted(() => ({
  create: { mutateAsync: vi.fn(), isPending: false },
  update: { mutateAsync: vi.fn(), isPending: false },
  updateDescriptors: { mutateAsync: vi.fn(), isPending: false },
  move: { mutateAsync: vi.fn(), isPending: false },
  deleteLeaf: { mutateAsync: vi.fn(), isPending: false },
  deleteSubtree: { mutateAsync: vi.fn(), isPending: false },
  saveCode: { mutateAsync: vi.fn(), isPending: false }
}));
const blockTreeMutationsHook = vi.hoisted(() => ({
  useFrontstageBlockTreeMutations: vi.fn(() => blockTreeMutations)
}));
const blockTreeApi = vi.hoisted(() => ({
  fetchFrontstageBlockNode: vi.fn(),
  fetchFrontstageBlockNodeCode: vi.fn(),
  fetchFrontstageBlockDeleteImpact: vi.fn()
}));

vi.mock(
  '../../hooks/use-frontstage-page-content-save',
  () => pageContentSaveHook
);
vi.mock('../../hooks/use-frontstage-block-catalog', () => blockCatalogHook);
vi.mock('../../hooks/use-frontstage-block-code', () => blockCodeHook);
vi.mock(
  '../../hooks/use-frontstage-page-canvas-native-preparations',
  () => runtimeSessionsHook
);
vi.mock(
  '../../hooks/use-frontstage-block-tree-mutations',
  () => blockTreeMutationsHook
);
vi.mock('../../api/block-tree', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../api/block-tree')>()),
  ...blockTreeApi
}));
// The activation test uses the production drawer and tab controller, not Monaco.
vi.mock('../../../../shared/code-block/BlockSourceEditor', () => ({
  BlockSourceEditor: ({
    value,
    onChange,
    path,
    readOnly,
    ariaLabel
  }: BlockSourceEditorProps) => (
    <textarea
      aria-label={ariaLabel}
      readOnly={readOnly}
      value={value}
      onChange={(event) => onChange(event.target.value, path)}
    />
  )
}));
const studioLifecycle = vi.hoisted(() => ({ mounts: 0, unmounts: 0 }));
vi.mock('../../lib/jsx-studio/studio-demand', async (importOriginal) => {
  const demand =
    await importOriginal<typeof import('../../lib/jsx-studio/studio-demand')>();
  return {
    ...demand,
    loadFrontstageStudio: vi.fn(demand.loadFrontstageStudio),
    prepareFrontstageStudio: vi.fn(async () => undefined)
  };
});
vi.mock('../../components/jsx-studio/FrontstageJsxStudioDrawer', () => ({
  FrontstageJsxStudioDrawer: function StudioFixture({
    open,
    onClose,
    initialSection,
    workspaceId,
    pageId,
    block
  }: {
    open: boolean;
    onClose: () => void;
    initialSection: string;
    workspaceId: string | null | undefined;
    pageId: string | null | undefined;
    block?: { id?: string; codeRef?: string | null } | null;
  }) {
    const [draft, setDraft] = useState('');
    useEffect(() => {
      studioLifecycle.mounts += 1;
      return () => { studioLifecycle.unmounts += 1; };
    }, []);
    return open ? (
      <div data-testid="loaded-studio" data-initial-section={initialSection}>
        <input aria-label="Studio draft" value={draft} onChange={(event) => setDraft(event.target.value)} />
        <button onClick={onClose}>Close Studio</button>
        <span>workspace:{workspaceId ?? 'none'}</span>
        <span>page:{pageId ?? 'none'}</span>
        <span>block:{block?.id ?? 'none'}</span>
        <span>code:{block?.codeRef ?? 'none'}</span>
      </div>
    ) : null;
  }
}));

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

function createPageContent(
  overrides: FrontstagePageContentFixtureOverrides = {}
): FrontstagePageContent {
  return createFrontstagePageContentFixture(overrides);
}

function createBlockRoot(
  blockId: string,
  order: number
): ConsoleFrontstageBlockNode {
  return {
    block_id: blockId,
    workspace_id: 'workspace-1',
    page_id: 'page-1',
    tab_id: 'tab-1',
    parent_block_id: null,
    rank: `${order + 1}`.padStart(6, '0'),
    presentation: 'page',
    title: blockId,
    description: null,
    schema_version: 1,
    code_ref: `${blockId}-code`,
    input_mapping: {},
    output_mapping: {},
    runtime_descriptor: {
      id: blockId,
      rendererVersion: 'v1',
      codeRef: `${blockId}-code`,
      contributionCode: 'frontstage.js-ui-block',
      runtime: { kind: 'native_react', entry: 'index.js' },
      layout: { order, region: 'main' }
    },
    created_at: '2026-08-19T00:00:00Z',
    updated_at: '2026-08-19T00:00:00Z'
  };
}

function mockPageContentSaveState(
  overrides: Partial<FrontstagePageContentSaveState> = {}
): FrontstagePageContentSaveState {
  const state = {
    save: vi.fn(),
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

function mockFrontstageBlockCatalog() {
  blockCatalogHook.useFrontstageBlockCatalog.mockReturnValue({
    items: [],
    diagnostics: [],
    loading: false,
    error: null
  });
}

function mockFrontstageBlockCode() {
  blockCodeHook.useFrontstageBlockCode.mockReturnValue({
    code: '',
    draft: '',
    dirty: false,
    loading: false,
    saving: false,
    error: null,
    setDraft: vi.fn(),
    reset: vi.fn(),
    save: vi.fn()
  });
}

function renderFrontStagePage(blockIds: string[]) {
  const pageContent = createPageContent();
  const blockRoots = blockIds.map(createBlockRoot);
  const page = (runtimeActive: boolean) => (
    <AppProviders>
      <FrontStagePage
        runtimeActive={runtimeActive}
        workspaceId="workspace-1"
        pageId="page-1"
        initialPageTree={[
          {
            id: 'page-1',
            title: '页面 page-1',
            kind: 'page'
          }
        ]}
        pageContent={pageContent}
        blockRoots={blockRoots}
      />
    </AppProviders>
  );
  const view = render(page(true));
  return {
    ...view,
    setActive: (active: boolean) => view.rerender(page(active))
  };
}

function getBlockRow(blockId: string) {
  return screen.getByTestId(`block-slot-${blockId}`);
}

async function clickAndFlush(element: HTMLElement) {
  await act(async () => {
    element.click();
  });
}

async function clickBlockToolbar(blockId: string, buttonName: string) {
  await clickAndFlush(
    await within(getBlockRow(blockId)).findByRole('button', { name: buttonName })
  );
}

async function deferStudioImport() {
  const { loadFrontstageStudio } =
    await import('../../lib/jsx-studio/studio-demand');
  const drawer = await import('../../components/jsx-studio/FrontstageJsxStudioDrawer');
  let finish!: () => void;
  const pending = new Promise<typeof drawer>((resolve) => {
    finish = () => resolve(drawer);
  });
  vi.mocked(loadFrontstageStudio).mockReturnValueOnce(pending);
  return () => act(async () => {
    finish();
    await pending;
  });
}

async function confirmBlockDelete(blockId: string) {
  await clickBlockToolbar(blockId, '更多区块操作');
  const deleteAction = (await screen.findByText('删除')).closest('button');
  if (!deleteAction) {
    throw new Error('Missing block delete action');
  }
  await clickAndFlush(deleteAction);
  await clickAndFlush(await screen.findByRole('button', { name: /删\s*除/ }));
}

function activateDesignMode() {
  act(() => {
    useFrontstageDesignModeStore.getState().setDesignMode(true);
  });
}

function exitDesignMode() {
  act(() => {
    useFrontstageDesignModeStore.getState().setDesignMode(false);
  });
}

describe('FrontStagePage block arrange actions', () => {
  beforeEach(async () => {
    await appI18n.changeLanguage('zh_Hans');
    resetAuthStore();
    resetFrontstageDesignModeStore();
    vi.clearAllMocks();
    mockPageContentSaveState();
    mockFrontstageBlockCatalog();
    mockFrontstageBlockCode();
    blockTreeApi.fetchFrontstageBlockDeleteImpact.mockResolvedValue({
      affected_count: 1
    });
  });

  test('deletes a selected root through the current block-tree contract', async () => {
    authenticate(['frontstage.page.design']);
    renderFrontStagePage(['hero', 'feature', 'cta']);

    await activateDesignMode();
    await clickAndFlush(getBlockRow('feature'));
    await confirmBlockDelete('feature');

    await waitFor(() => {
      expect(blockTreeMutations.deleteLeaf.mutateAsync).toHaveBeenCalledWith({
        block_id: 'feature',
        parent_block_id: null,
        tab_id: 'tab-1'
      });
    });
  });

  test('disables selected block arrange actions while page content is saving', async () => {
    authenticate(['frontstage.page.design']);
    mockPageContentSaveState({ saving: true, isPending: true });
    renderFrontStagePage(['hero', 'feature', 'cta']);

    await activateDesignMode();
    await clickAndFlush(getBlockRow('feature'));

    expect(
      await within(getBlockRow('feature')).findByRole('button', {
        name: '移动或排序区块'
      })
    ).toBeDisabled();
    expect(
      await within(getBlockRow('feature')).findByRole('button', { name: '编辑区块' })
    ).toBeDisabled();
    expect(
      await within(getBlockRow('feature')).findByRole('button', {
        name: '更多区块操作'
      })
    ).toBeDisabled();
    expect(screen.getByText('区块保存中')).toBeInTheDocument();
  });

  test('keeps icons and slot, starts one source read, and discards a cancelled opening', async () => {
    const finishOpening = await deferStudioImport();
    authenticate(['frontstage.page.design']);
    renderFrontStagePage(['hero', 'feature']);
    await activateDesignMode();
    const hero = getBlockRow('hero');
    await clickAndFlush(hero);
    const edit = await within(hero).findByRole('button', { name: '编辑区块' });
    const icon = edit.querySelector('svg');
    const blockLoaders = () =>
      [hero, getBlockRow('feature')].map((row) =>
        within(row).queryAllByRole('status', { name: 'thinking' }).length
      );
    const before = blockLoaders();
    fireEvent.click(edit);
    fireEvent.click(edit);
    const dialog = screen.getByRole('dialog', { name: 'TSX 编辑器' });
    const loader = within(dialog).getByRole('status', { name: 'thinking' });
    expect(loader).toBeVisible();
    expect(blockLoaders()).toEqual(before);
    expect(edit.querySelector('svg')).toBe(icon);
    expect(blockTreeApi.fetchFrontstageBlockNodeCode).toHaveBeenCalledTimes(1);
    await clickAndFlush(within(dialog).getByRole('button', {name:'关闭'}));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    await finishOpening();
    expect(loader).not.toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(getBlockRow('hero')).toBe(hero);
  });

  test('retires a pending opening on deactivation and requires a fresh edit after return', async () => {
    const finishOpening = await deferStudioImport();
    authenticate(['frontstage.page.design']);
    const view = renderFrontStagePage(['hero']);
    activateDesignMode();
    const hero = getBlockRow('hero');
    await clickAndFlush(hero);
    await clickBlockToolbar('hero', '编辑区块');
    expect(screen.getByRole('dialog')).toBeVisible();
    view.setActive(false);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    await finishOpening();
    view.setActive(true);
    expect(getBlockRow('hero')).toBe(hero);
    expect(screen.queryByTestId('frontstage-jsx-studio-hero')).not.toBeInTheDocument();

    await clickBlockToolbar('hero', '编辑区块');
    expect(
      await screen.findByRole('textbox', { name: 'Studio draft' })
    ).toBeVisible();
    expect(blockTreeApi.fetchFrontstageBlockNodeCode).toHaveBeenCalledTimes(2);
  });

  test('restores an open Studio draft after the retained page deactivates and reopens', async () => {
    const { loadFrontstageStudio } =
      await import('../../lib/jsx-studio/studio-demand');
    const drawer = await vi.importActual<
      typeof import('../../components/jsx-studio/FrontstageJsxStudioDrawer')
    >('../../components/jsx-studio/FrontstageJsxStudioDrawer');
    vi.mocked(loadFrontstageStudio).mockResolvedValueOnce(drawer);
    const fresh = 'export default function Hero() { return null; }';
    const draft = fresh.replace('null', '<main />');
    blockTreeApi.fetchFrontstageBlockNode.mockResolvedValueOnce(
      createBlockRoot('hero', 0)
    );
    blockTreeApi.fetchFrontstageBlockNodeCode.mockResolvedValueOnce({
      source_code: fresh,
      source_sha256: 'hero-source'
    });
    authenticate(['frontstage.page.design']);
    const view = renderFrontStagePage(['hero']);
    activateDesignMode();
    await clickAndFlush(getBlockRow('hero'));
    await clickBlockToolbar('hero', '编辑区块');
    const editor = await screen.findByDisplayValue(fresh);
    fireEvent.change(editor, { target: { value: draft } });
    expect(editor).toHaveValue(draft);
    view.setActive(false);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    view.setActive(true);
    const reopened = within(screen.getByRole('dialog'));
    expect(await reopened.findByDisplayValue(draft)).toBeVisible();
  });

  test('keeps the window after a drawer import failure and lets the same block retry', async () => {
    const { loadFrontstageStudio } =
      await import('../../lib/jsx-studio/studio-demand');
    vi.mocked(loadFrontstageStudio).mockRejectedValueOnce(new Error('offline'));
    authenticate(['frontstage.page.design']);
    renderFrontStagePage(['hero']);
    await activateDesignMode();
    await clickAndFlush(getBlockRow('hero'));
    await clickAndFlush(
      await within(getBlockRow('hero')).findByRole('button', {
        name: '编辑区块'
      })
    );
    const retry = await within(screen.getByRole('dialog')).findByRole('button', {
      name: '重试'
    });
    expect(
      within(screen.getByRole('dialog')).queryByRole('status', { name: 'thinking' })
    ).not.toBeInTheDocument();
    await clickAndFlush(retry);
    expect(
      await screen.findByRole('textbox', { name: 'Studio draft' })
    ).toBeVisible();
    expect(screen.queryByText('重试')).not.toBeInTheDocument();
  });

  test('mounts the drawer only on edit and retains its component instance across close/reopen', async () => {
    studioLifecycle.mounts = 0;
    studioLifecycle.unmounts = 0;
    authenticate(['frontstage.page.design']);
    renderFrontStagePage(['hero']);
    await activateDesignMode();
    await clickAndFlush(getBlockRow('hero'));
    expect(studioLifecycle.mounts).toBe(0);
    await clickBlockToolbar('hero', '编辑区块');
    const draft = await screen.findByRole('textbox', { name: 'Studio draft' });
    fireEvent.change(draft, { target: { value: 'unsaved draft' } });
    fireEvent.click(screen.getByRole('button', { name: 'Close Studio' }));
    expect(screen.queryByRole('textbox', { name: 'Studio draft' })).not.toBeInTheDocument();
    expect(studioLifecycle.unmounts).toBe(0);
    await clickBlockToolbar('hero', '编辑区块');
    expect(await screen.findByRole('textbox', { name: 'Studio draft' })).toHaveValue('unsaved draft');
    expect(studioLifecycle.mounts).toBe(1);
  });

  test('opens JSX Studio on the code section for the selected block in design mode', async () => {
    authenticate(['frontstage.page.design']);
    renderFrontStagePage(['hero', 'cta']);

    await activateDesignMode();
    await clickAndFlush(getBlockRow('hero'));
    await clickBlockToolbar('hero', '编辑区块');

    await screen.findByRole('textbox', { name: 'Studio draft' });
    const dialog = screen.getByRole('dialog', { name: 'TSX 编辑器' });
    expect(within(dialog).getByTestId('loaded-studio')).toHaveAttribute('data-initial-section', 'code');
    expect(
      within(dialog).getByText('workspace:workspace-1')
    ).toBeInTheDocument();
    expect(within(dialog).getByText('page:page-1')).toBeInTheDocument();
    expect(within(dialog).getByText('block:hero')).toBeInTheDocument();
    expect(within(dialog).getByText('code:hero-code')).toBeInTheDocument();
  });

  test('#1300 exposes one JSX Studio edit action for a selected block', async () => {
    authenticate(['frontstage.page.design']);
    renderFrontStagePage(['hero']);

    await activateDesignMode();
    await clickAndFlush(getBlockRow('hero'));

    const block = within(getBlockRow('hero'));
    const editButton = block.getByRole('button', { name: '编辑区块' });
    expect(
      block.queryByRole('button', { name: '区块配置' })
    ).not.toBeInTheDocument();
    expect(
      block.queryByRole('button', { name: '区块代码' })
    ).not.toBeInTheDocument();

    fireEvent.click(editButton);
    await screen.findByRole('textbox', { name: 'Studio draft' });
    const studio = screen.getByRole('dialog', { name: 'TSX 编辑器' });
    expect(within(studio).getByTestId('loaded-studio')).toHaveAttribute('data-initial-section', 'code');
  });

  test('hides block editor entry outside design mode and without design permission', async () => {
    authenticate(['frontstage.page.design']);
    const view = renderFrontStagePage(['hero']);

    await clickAndFlush(getBlockRow('hero'));
    expect(
      screen.queryByRole('button', { name: '编辑区块' })
    ).not.toBeInTheDocument();

    await activateDesignMode();
    await clickAndFlush(getBlockRow('hero'));
    expect(
      within(getBlockRow('hero')).getByRole('button', { name: '编辑区块' })
    ).toBeVisible();

    await exitDesignMode();
    expect(
      screen.queryByRole('button', { name: '编辑区块' })
    ).not.toBeInTheDocument();

    await act(async () => {
      resetAuthStore();
      authenticate([]);
    });
    view.rerender(
      <AppProviders>
        <FrontStagePage
          workspaceId="workspace-1"
          pageId="page-1"
          initialPageTree={[
            {
              id: 'page-1',
              title: '页面 page-1',
              kind: 'page'
            }
          ]}
          pageContent={createPageContent()}
          blockRoots={[createBlockRoot('hero', 0)]}
        />
      </AppProviders>
    );

    expect(
      screen.queryByRole('button', { name: '编辑区块' })
    ).not.toBeInTheDocument();
  });

  test('shows a clear block save error in design mode', async () => {
    authenticate(['frontstage.page.design']);
    blockTreeApi.fetchFrontstageBlockDeleteImpact.mockRejectedValueOnce(
      new Error('arrange failed')
    );
    renderFrontStagePage(['hero', 'cta']);

    await activateDesignMode();
    await clickAndFlush(getBlockRow('cta'));
    await confirmBlockDelete('cta');

    expect(await screen.findByText('区块保存失败')).toBeInTheDocument();
    expect(screen.getByText('arrange failed')).toBeInTheDocument();
  });

  test('does not show block action toolbar in browsing mode or without design permission', async () => {
    authenticate(['frontstage.page.design']);
    const view = renderFrontStagePage(['hero', 'cta']);

    await clickAndFlush(getBlockRow('hero'));
    expect(
      screen.queryByRole('button', { name: '更多区块操作' })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: '删除' })
    ).not.toBeInTheDocument();

    await act(async () => {
      resetAuthStore();
      authenticate([]);
    });
    view.rerender(
      <AppProviders>
        <FrontStagePage
          workspaceId="workspace-1"
          pageId="page-1"
          initialPageTree={[
            {
              id: 'page-1',
              title: '页面 page-1',
              kind: 'page'
            }
          ]}
          pageContent={createPageContent()}
          blockRoots={[createBlockRoot('hero', 0), createBlockRoot('cta', 1)]}
        />
      </AppProviders>
    );

    expect(
      screen.queryByRole('button', { name: '进入设计模式' })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: '更多区块操作' })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: '删除' })
    ).not.toBeInTheDocument();
  });
});
