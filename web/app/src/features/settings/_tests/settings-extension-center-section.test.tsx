import {
  setupExtensionCenterFixture,
  extensionsApi,
  routerApi,
  installedEntry,
  catalogEntry,
  installableCatalogEntry,
  renderSection,
  deferred,
  click,
  change,
  keyDown
} from './settings-extension-center/fixture';
import { act, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, test, vi } from 'vitest';
import { settingsConsoleNavigationQueryKey } from '../api/console-navigation';
import { SettingsExtensionCenterSection } from '../pages/settings-page/SettingsExtensionCenterSection';

// Discover also loads the template shelf. Keep its real query and refresh lifecycle
// but do not leave an unmocked network request in the shared QueryClient.
const fetchTemplateShelf = vi.hoisted(() =>
  vi.fn(async () => ({ application_templates: [], next_cursor: null, total: 0 }))
);
vi.mock('@1flowbase/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@1flowbase/api-client')>()),
  getApplicationTemplateCatalog: fetchTemplateShelf
}));

describe('SettingsExtensionCenterSection', () => {
  setupExtensionCenterFixture();

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  test('AC-001 keeps the local category inventory visible when the remote catalog is unavailable', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockRejectedValueOnce(
      new Error('catalog snapshot temporarily inconsistent')
    );
    extensionsApi.checkSettingsExtensionUpdates.mockRejectedValueOnce(
      new Error('catalog unavailable')
    );

    await renderSection('runtime-extensions');

    expect(
      await screen.findByText('在线扩展目录暂时无法加载')
    ).toBeInTheDocument();
    expect(
      await screen.findByRole('article', { name: /openai/ })
    ).toBeInTheDocument();
    expect(extensionsApi.fetchSettingsInstalledExtensions).toHaveBeenCalledWith(
      undefined,
      'runtime-extensions',
      expect.objectContaining({ locale: 'zh_Hans' })
    );
    await waitFor(() => {
      expect(
        screen
          .getByRole('button', { name: '同步最新版本' })
          .closest('[data-update-state]')
      ).toHaveAttribute('data-update-state', 'unknown_error');
    });

    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValueOnce({
      category: 'runtime-extensions',
      catalog_page: 'page-1',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:page-1',
      catalog_page_locator: 'runtime-extensions/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 1,
      entries: [catalogEntry]
    });
    await click(screen.getByRole('button', { name: '重新加载目录' }));

    expect(
      await screen.findByRole('article', { name: /OpenAI Provider/ })
    ).toBeInTheDocument();
    expect(extensionsApi.fetchSettingsExtensionCatalog).toHaveBeenCalledTimes(
      2
    );
  });

  test('AC-005 loads installed plugin store without a remote update check and switches cleanly to Discover', async () => {
    await renderSection();

    const card = await screen.findByRole('article', { name: /openai/ });
    expect(
      screen.getByRole('button', { name: '已安装', pressed: true })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '发现', pressed: false })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '全部插件', pressed: true })
    ).toBeInTheDocument();
    const topToolbar = document.querySelector('.ext-center__topbar-right');
    expect(topToolbar).not.toBeNull();
    expect(
      within(topToolbar as HTMLElement).getByRole('button', {
        name: '上传插件'
      })
    ).toBeEnabled();
    expect(document.querySelector('.ext-quick-bar')).toBeNull();
    expect(within(card).getByText('可配置')).toBeInTheDocument();
    expect(
      within(card).getByRole('button', { name: '配置供应商' })
    ).toBeInTheDocument();
    expect(extensionsApi.fetchSettingsInstalledExtensions).toHaveBeenCalledWith(
      undefined,
      'plugins',
      expect.objectContaining({ locale: 'zh_Hans' })
    );
    expect(extensionsApi.fetchSettingsExtensionCatalog).not.toHaveBeenCalled();
    expect(extensionsApi.checkSettingsExtensionUpdates).not.toHaveBeenCalled();

    await click(screen.getByRole('button', { name: '检查更新' }));
    await waitFor(() => {
      expect(extensionsApi.checkSettingsExtensionUpdates).toHaveBeenCalledWith(
        {
          category: 'runtime-extensions',
          items: [
            {
              catalog_id: 'runtime-extensions:taichuy/openai',
              current_version: '1.0.0',
              installed_versions: ['1.0.0', '0.9.0']
            }
          ]
        },
        'csrf-123'
      );
    });
    expect(
      screen
        .getByRole('button', { name: '同步最新版本' })
        .closest('[data-update-state]')
    ).toHaveAttribute('data-update-state', 'update_available');

    await click(screen.getByRole('button', { name: '发现' }));
    expect(routerApi.navigate).toHaveBeenCalledWith({
      to: '/settings/extension-center/$category',
      params: { category: 'discover' },
      search: { q: undefined, cursor: undefined }
    });
  });

  test('catalog tabs automatically check only installed rows and open details with latest version label', async () => {
    const pendingCheck = deferred<{
      category: 'runtime-extensions';
      items: Array<{
        catalog_id: string;
        current_version: string;
        latest_version: string;
        status: 'update_available';
      }>;
    }>();
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'runtime-extensions',
      catalog_page: 'page-1',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:page-1',
      catalog_page_locator: 'runtime-extensions/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 2,
      entries: [
        catalogEntry,
        {
          ...installableCatalogEntry,
          id: 'runtime-extensions:taichuy/anthropic',
          name: 'Anthropic Provider',
          artifact: 'anthropic'
        }
      ]
    });
    extensionsApi.checkSettingsExtensionUpdates.mockReturnValue(
      pendingCheck.promise
    );
    await renderSection('plugins');

    const card = await screen.findByRole(
      'article',
      { name: /OpenAI Provider/ },
      { timeout: 5000 }
    );
    const chips = document.querySelector('.ext-center__chips');
    expect(chips).not.toBeNull();
    expect(within(chips as HTMLElement).getAllByRole('button')).toHaveLength(8);
    expect(
      within(chips as HTMLElement).getByRole('button', {
        name: '插件',
        pressed: true
      })
    ).toBeInTheDocument();
    expect(within(card).getByText('v1.1.0')).toBeInTheDocument();
    expect(
      within(card)
        .getByRole('button', { name: '更新' })
        .closest('[data-update-state]')
    ).toHaveAttribute('data-update-state', 'checking');
    expect(extensionsApi.checkSettingsExtensionUpdates).toHaveBeenCalledWith(
      {
        category: 'runtime-extensions',
        items: [
          {
            catalog_id: 'runtime-extensions:taichuy/openai',
            current_version: '1.0.0',
            installed_versions: ['1.0.0', '0.9.0']
          }
        ]
      },
      'csrf-123'
    );

    await pendingCheck.resolve({
      category: 'runtime-extensions',
      items: [
        {
          catalog_id: 'runtime-extensions:taichuy/openai',
          current_version: '1.0.0',
          latest_version: '1.1.0',
          status: 'update_available'
        }
      ]
    });
    await waitFor(() => {
      expect(
        within(card)
          .getByRole('button', { name: '更新' })
          .closest('[data-update-state]')
      ).toHaveAttribute('data-update-state', 'update_available');
    });

    await click(within(card).getByRole('button', { name: '查看' }));
    const drawer = await screen.findByRole('dialog');
    expect(within(drawer).getByText('最新版本')).toBeInTheDocument();
  });

  test('catalog tabs show a failed automatic update check as unknown_error', async () => {
    extensionsApi.checkSettingsExtensionUpdates.mockRejectedValue(
      new Error('catalog unavailable')
    );

    await renderSection('runtime-extensions');
    const card = await screen.findByRole(
      'article',
      { name: /OpenAI Provider/ },
      { timeout: 5000 }
    );

    await waitFor(() => {
      expect(
        within(card)
          .getByRole('button', { name: '更新' })
          .closest('[data-update-state]')
      ).toHaveAttribute('data-update-state', 'unknown_error');
    });
  });

  test('auto-dropdown infinite scroll appends next page entries without resetting loaded cards or navigating URL cursor', async () => {
    let intersectCallback:
      | ((entries: Array<{ isIntersecting: boolean }>) => void)
      | null = null;
    class MockIntersectionObserver {
      constructor(
        callback: (entries: Array<{ isIntersecting: boolean }>) => void
      ) {
        intersectCallback = callback;
      }
      observe() {}
      disconnect() {}
      unobserve() {}
    }
    vi.stubGlobal('IntersectionObserver', MockIntersectionObserver);

    extensionsApi.fetchSettingsExtensionCatalog
      .mockResolvedValueOnce({
        category: 'runtime-extensions',
        catalog_page: 'page-1',
        catalog_page_number: 1,
        catalog_page_checksum: 'sha256:page-1',
        catalog_page_locator: 'runtime-extensions/catalog/v1/pages/1.json',
        limit: 1,
        next_cursor: 'cursor-page-2',
        total_entries: 2,
        entries: [catalogEntry]
      })
      .mockResolvedValueOnce({
        category: 'runtime-extensions',
        catalog_page: 'page-2',
        catalog_page_number: 2,
        catalog_page_checksum: 'sha256:page-2',
        catalog_page_locator: 'runtime-extensions/catalog/v1/pages/2.json',
        limit: 1,
        next_cursor: null,
        total_entries: 2,
        entries: [
          {
            ...installableCatalogEntry,
            id: 'runtime-extensions:taichuy/anthropic',
            name: 'Anthropic Provider',
            artifact: 'anthropic'
          }
        ]
      });

    await renderSection('plugins');
    expect(
      await screen.findByRole('article', { name: /OpenAI Provider/ })
    ).toBeInTheDocument();
    expect(extensionsApi.checkSettingsExtensionUpdates).toHaveBeenCalledTimes(
      1
    );

    await act(async () => {
      intersectCallback?.([{ isIntersecting: true }]);
    });

    expect(
      await screen.findByRole('article', { name: /Anthropic Provider/ })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('article', { name: /OpenAI Provider/ })
    ).toBeInTheDocument();
    expect(
      extensionsApi.fetchSettingsExtensionCatalog
    ).toHaveBeenLastCalledWith('runtime-extensions', {
      q: undefined,
      slot_code: undefined,
      cursor: 'cursor-page-2'
    });
    expect(routerApi.navigate).not.toHaveBeenCalled();
    expect(extensionsApi.checkSettingsExtensionUpdates).toHaveBeenCalledTimes(
      1
    );
  });

  test('filters installed plugins by protocol chip, resource scope, and opens authorized plugin settings route', async () => {
    const sshPlugin = {
      ...installedEntry,
      id: 'ssh-installation-1',
      catalog_id: 'runtime-extensions:taichuy/ssh',
      artifact_id: 'ssh',
      display_name: 'SSH 远程管理',
      description: '提供远程主机 SSH 连接与命令管理能力',
      plugin_type: 'managed_service',
      slot_group: 'managed_service' as const,
      slot_codes: ['console_route', 'managed_service'],
      application_action: 'none' as const,
      application_status: 'not_required' as const,
      settings_path: '/settings/ssh'
    };
    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValue({
      limit: 24,
      total_entries: 1,
      next_cursor: null,
      entries: [sshPlugin]
    });

    const { queryClient } = await renderSection('installed');
    act(() => {
      queryClient.setQueryData([...settingsConsoleNavigationQueryKey, 'root'], {
        route_definitions: [{ route_id: 'plugin.ssh', path: '/settings/ssh' }],
        navigation_items: []
      });
    });

    const card = await screen.findByRole('article', { name: 'SSH 远程管理' });
    expect(
      within(card).getByText('提供远程主机 SSH 连接与命令管理能力')
    ).toBeInTheDocument();
    await click(within(card).getByRole('button', { name: '打开设置' }));
    expect(routerApi.navigate).toHaveBeenCalledWith({ to: '/settings/ssh' });

    await click(screen.getByRole('button', { name: '网关与网络' }));
    await waitFor(() => {
      expect(
        extensionsApi.fetchSettingsInstalledExtensions
      ).toHaveBeenLastCalledWith(undefined, 'plugins', {
        locale: 'zh_Hans',
        q: undefined,
        slot_code: 'gateway_network',
        source_kind: undefined
      });
    });

    expect(screen.getByText('来源：')).toBeInTheDocument();
    await click(screen.getByRole('button', { name: '来源' }));
    await click(await screen.findByRole('button', { name: '本地上传' }));
    await waitFor(() => {
      expect(
        extensionsApi.fetchSettingsInstalledExtensions
      ).toHaveBeenLastCalledWith(undefined, 'plugins', {
        locale: 'zh_Hans',
        q: undefined,
        slot_code: 'gateway_network',
        source_kind: 'uploaded'
      });
    });

    await click(screen.getByRole('button', { name: '本地资源包' }));
    await waitFor(() => {
      expect(
        extensionsApi.fetchSettingsInstalledExtensions
      ).toHaveBeenLastCalledWith(undefined, 'resources', {
        locale: 'zh_Hans',
        q: undefined,
        slot_code: undefined,
        source_kind: 'uploaded'
      });
    });

    await click(screen.getByRole('button', { name: '其他' }));
    await waitFor(() => {
      expect(
        extensionsApi.fetchSettingsInstalledExtensions
      ).toHaveBeenLastCalledWith(undefined, undefined, {
        locale: 'zh_Hans',
        q: undefined,
        slot_code: 'other',
        source_kind: 'uploaded'
      });
    });
  });

  test('Discover All view renders grouped domain shelves and supports forced catalog snapshot refresh', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockImplementation(
      async (category: string) => ({
        category,
        catalog_page: 'page-1',
        catalog_page_number: 1,
        catalog_page_checksum: `sha256:${category}`,
        catalog_page_locator: `${category}/catalog/v1/pages/1.json`,
        limit: 6,
        next_cursor: null,
        total_entries: category === 'runtime-extensions' ? 1 : 0,
        entries:
          category === 'runtime-extensions' ? [installableCatalogEntry] : []
      })
    );

    await renderSection('discover');
    expect(
      await screen.findByRole('region', { name: '插件' })
    ).toBeInTheDocument();
    expect(
      await screen.findByRole('article', { name: /OpenAI Provider/ })
    ).toBeInTheDocument();

    await waitFor(() => expect(fetchTemplateShelf).toHaveBeenCalled());
    const initialCalls = fetchTemplateShelf.mock.calls.length;
    await click(screen.getByRole('button', { name: '刷新目录' }));
    await waitFor(() => {
      expect(fetchTemplateShelf.mock.calls.length).toBeGreaterThan(initialCalls);
      expect(extensionsApi.fetchSettingsExtensionCatalog).toHaveBeenCalledWith(
        'runtime-extensions',
        { q: undefined, limit: 6, refresh: true }
      );
    });
  });

  test('AC-006 exposes contextual links to the MCP and language management owners', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockImplementation(
      async (category: string) => ({
        category,
        catalog_page: 'page-1',
        catalog_page_number: 1,
        catalog_page_checksum: `sha256:${category}`,
        catalog_page_locator: `${category}/catalog/v1/pages/1.json`,
        limit: 20,
        next_cursor: null,
        total_entries: 0,
        entries: []
      })
    );
    const view = await renderSection('mcp');

    expect(
      await screen.findByRole('link', { name: '前往 MCP 管理' })
    ).toHaveAttribute('href', '/settings/mcp-management?tab=instances');
    await waitFor(() => {
      expect(extensionsApi.fetchSettingsExtensionCatalog).toHaveBeenCalledWith(
        'mcp',
        { q: undefined, slot_code: undefined, cursor: undefined }
      );
    });

    view.rerender(<SettingsExtensionCenterSection category="i18n" />);
    expect(
      await screen.findByRole('link', { name: '前往多语言管理' })
    ).toHaveAttribute('href', '/settings/i18n');
  });

  test('AC-005 routes Agent Flow through the generic catalog and links to local template management', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'agent-flow',
      catalog_page: 'page-1',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:agent-flow',
      catalog_page_locator: 'agent-flow/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 1,
      entries: [
        {
          ...catalogEntry,
          category: 'agent-flow',
          id: 'agent-flow:taichuy/fusion',
          name: 'Fusion',
          current_version: null,
          installation_status: 'not_installed'
        }
      ]
    });
    await renderSection('agent-flow');
    const card = await screen.findByRole('article', { name: /Fusion/ });
    expect(within(card).getByRole('button', { name: '安装' })).toBeEnabled();
    expect(
      screen.getByRole('link', { name: '前往 Agent Flow 模板管理' })
    ).toHaveAttribute('href', '/templates');
  });

  test('Root-AC-004 keeps generic install across plugin and catalog categories', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockImplementation(
      async (category: string) => ({
        category,
        catalog_page: 'page-1',
        catalog_page_number: 1,
        catalog_page_checksum: `sha256:${category}`,
        catalog_page_locator: `${category}/catalog/v1/pages/1.json`,
        limit: 20,
        next_cursor: null,
        total_entries: 1,
        entries: [
          {
            ...catalogEntry,
            category,
            id: `${category}:taichuy/sample`,
            name: `${category} Extension`,
            artifact_kind: null,
            current_version: null,
            installation_status: 'not_installed'
          }
        ]
      })
    );
    const view = await renderSection('capability-plugins');

    for (const category of [
      'capability-plugins',
      'host-extensions',
      'i18n',
      'runtime-extensions'
    ] as const) {
      view.rerender(<SettingsExtensionCenterSection category={category} />);
      const card = await screen.findByRole(
        'article',
        { name: new RegExp(`${category} Extension`) },
        { timeout: 5000 }
      );
      expect(
        within(card).getByRole('button', { name: '安装' })
      ).toBeInTheDocument();
    }

    view.rerender(<SettingsExtensionCenterSection category="mcp" />);
    expect(await screen.findByText('mcp Extension')).toBeInTheDocument();
  });

  test('AC-003/AC-007 submits remote search, clears its cursor, and isolates the query key without a model-provider slot', async () => {
    await renderSection('runtime-extensions', 'cursor-2', 'postgres');

    const search = await screen.findByRole('searchbox');
    expect(
      await screen.findByRole('article', { name: /OpenAI Provider/ })
    ).toBeInTheDocument();
    await change(search, { target: { value: '  analytics  ' } });
    await keyDown(search, { key: 'Enter', code: 'Enter' });

    expect(routerApi.navigate).toHaveBeenCalledWith({
      to: '/settings/extension-center/$category',
      params: { category: 'runtime-extensions' },
      search: { q: 'analytics', cursor: undefined }
    });
    expect(extensionsApi.settingsExtensionCatalogQueryKey).toHaveBeenCalledWith(
      'runtime-extensions',
      { q: 'postgres', slot_code: undefined, cursor: 'cursor-2' }
    );
    expect(extensionsApi.fetchSettingsExtensionCatalog).toHaveBeenCalledWith(
      'runtime-extensions',
      { q: 'postgres', slot_code: undefined, cursor: 'cursor-2' }
    );
  });
});
