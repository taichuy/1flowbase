import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from 'antd';
import { act, cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

const api = vi.hoisted(() => ({
  settingsMcpCatalogQueryKey: ['settings', 'mcp-management', 'catalog'],
  settingsMcpInstancesQueryKey: ['settings', 'mcp-management', 'instances'],
  settingsMcpToolsQueryKey: ['settings', 'mcp-management', 'tools'],
  settingsMcpTemplateLibraryQueryKey: [
    'settings',
    'mcp-management',
    'template-library'
  ],
  fetchSettingsMcpTemplateLibrary: vi.fn(),
  refreshSettingsMcpTemplateLibrary: vi.fn(),
  syncSettingsMcpTemplateLibraryBundle: vi.fn(),
  previewSettingsMcpTemplateLibraryBundle: vi.fn(),
  importSettingsMcpTemplateLibraryBundle: vi.fn(),
  setSettingsMcpTemplateLibraryCurrentVersion: vi.fn(),
  deleteSettingsMcpTemplateLibraryRelease: vi.fn(),
  repairSettingsMcpTemplateLibraryRelease: vi.fn()
}));

vi.mock('../../../../api/mcp-management', () => api);

import { AppI18nProvider } from '../../../../../../app/AppI18nProvider';
import {
  resetAuthStore,
  useAuthStore
} from '../../../../../../state/auth-store';
import { McpTemplateLibrary } from '../McpTemplateLibrary';

const version = {
  bundle_version: '1.1.1',
  locale: 'zh_Hans' as const,
  minimum_host_version: '0.3.2',
  exported_from_system_version: '0.3.2',
  checksum: 'sha256:bundle',
  algorithm: 'ed25519',
  key_id: 'official-key',
  signature: 'signed',
  signature_status: 'verified'
};

function authenticate() {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: {
      id: 'root-1',
      account: 'root',
      effective_display_role: 'root',
      current_workspace_id: 'workspace-1'
    },
    me: {
      id: 'root-1',
      account: 'root',
      email: 'root@example.com',
      phone: null,
      nickname: 'Root',
      name: 'Root',
      avatar_url: null,
      introduction: '',
      effective_display_role: 'root',
      policy_fingerprint: 'fixture-policy'
    }
  });
}

async function renderLibrary() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } }
  });
  mountedClients.add(client);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <AppI18nProvider>
      <App>
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      </App>
    </AppI18nProvider>
  );
  await renderSettled(<McpTemplateLibrary variant="compact" />, { wrapper });
  return { client };
}

describe('McpTemplateLibrary', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetAuthStore();
    authenticate();
    api.fetchSettingsMcpTemplateLibrary.mockResolvedValue({
      remote_available: true,
      bundles: [
        {
          organization: 'taichuy',
          bundle_id: 'zh',
          current_bundle_version: null,
          remote_versions: [version],
          local_versions: []
        },
        {
          organization: 'taichuy',
          bundle_id: 'en',
          current_bundle_version: null,
          remote_versions: [{ ...version, locale: 'en_US' }],
          local_versions: []
        }
      ]
    });
    api.syncSettingsMcpTemplateLibraryBundle.mockResolvedValue(undefined);
    api.refreshSettingsMcpTemplateLibrary.mockResolvedValue({
      remote_available: true,
      bundles: []
    });
  });

  test('AC-003 and AC-004 load the local index without remote access until explicit refresh', async () => {
    api.fetchSettingsMcpTemplateLibrary.mockResolvedValue({
      remote_available: false,
      remote_error: null,
      bundles: []
    });
    api.refreshSettingsMcpTemplateLibrary.mockResolvedValue({
      remote_available: true,
      remote_error: null,
      bundles: [
        {
          organization: 'taichuy',
          bundle_id: 'zh',
          current_bundle_version: null,
          remote_versions: [version],
          local_versions: []
        }
      ]
    });
    await renderLibrary();

    expect(api.refreshSettingsMcpTemplateLibrary).not.toHaveBeenCalled();
    await domEvents.click(await screen.findByRole('button', { name: '刷新模板库' }));
    await waitFor(() =>
      expect(api.refreshSettingsMcpTemplateLibrary).toHaveBeenCalledWith()
    );
    expect(
      await screen.findByText('taichuy/zh', {}, { timeout: 3000 })
    ).toBeInTheDocument();
  });

  test('a bundle removed by a catalog refetch stays unselected when republished', async () => {
    const { client } = await renderLibrary();
    const catalogKey = api.settingsMcpTemplateLibraryQueryKey;
    const catalog = client.getQueryData(catalogKey);
    const row = await screen.findByRole('row', { name: /taichuy\/zh/ });
    await domEvents.click(within(row).getByRole('button', { name: '查看' }));
    expect(await screen.findByRole('dialog', { name: 'taichuy/zh' })).toBeVisible();

    api.fetchSettingsMcpTemplateLibrary.mockResolvedValueOnce({
      remote_available: true,
      bundles: []
    });
    await act(async () => { await client.invalidateQueries({ queryKey: catalogKey }); });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'taichuy/zh' })).not.toBeInTheDocument();
      expect(screen.queryByRole('row', { name: /taichuy\/zh/ })).not.toBeInTheDocument();
    });

    await act(async () => { client.setQueryData(catalogKey, catalog); });
    const republished = await screen.findByRole('row', { name: /taichuy\/zh/ });
    expect(screen.queryByRole('dialog', { name: 'taichuy/zh' })).not.toBeInTheDocument();
    await domEvents.click(within(republished).getByRole('button', { name: '查看' }));
    expect(await screen.findByRole('dialog', { name: 'taichuy/zh' })).toBeVisible();
    expect(api.refreshSettingsMcpTemplateLibrary).not.toHaveBeenCalled();
  });

  test('AC-004 keeps sync pending state scoped to each catalog row', async () => {
    let finishFirst!: () => void;
    api.syncSettingsMcpTemplateLibraryBundle.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          finishFirst = resolve;
        })
    );
    await renderLibrary();

    const syncButtons = await screen.findAllByRole('button', { name: '同步' });
    await domEvents.click(syncButtons[0]);
    await waitFor(() => expect(syncButtons[0]).toHaveClass('ant-btn-loading'));
    expect(syncButtons[1]).not.toHaveClass('ant-btn-loading');
    await domEvents.click(syncButtons[1]);
    expect(api.syncSettingsMcpTemplateLibraryBundle).toHaveBeenCalledTimes(2);
    await act(async () => { finishFirst(); });
    await waitFor(() => expect(syncButtons[0]).not.toHaveClass('ant-btn-loading'));
  });

  test('AC-005 imports current local content and shows update/shared Tool impact', async () => {
    api.fetchSettingsMcpTemplateLibrary.mockResolvedValue({
      remote_available: true,
      bundles: [
        {
          organization: 'taichuy',
          bundle_id: '1flowbase_zh_hans',
          current_bundle_version: '1.1.1',
          remote_versions: [version],
          local_versions: [
            { ...version, downloaded_at: '2026-08-02T10:00:00Z' }
          ]
        }
      ]
    });
    const review = {
      manifest: {
        schema_version: '1flowbase.mcp.bundle/v2',
        organization: 'taichuy',
        bundle_id: '1flowbase_zh_hans',
        bundle_version: '1.1.1',
        locale: 'zh_Hans',
        minimum_host_version: '0.3.2',
        exported_from_system_version: '0.3.2',
        exported_at: '2026-08-02T10:00:00Z',
        files: []
      },
      current_system_version: '0.3.2',
      version_status: 'same_system_version',
      effect_summary: {
        changes: 1,
        already_present: 0,
        conflicts: 0,
        unavailable: 0,
        failed: 0
      },
      tools: [],
      instances: [
        {
          id: '1flowbase',
          effect: 'update',
          result: 'imported',
          reason: null
        }
      ],
      connections: [],
      shared_tool_impacts: [
        { tool_id: 'system.get_runtime', instance_ids: ['other-instance'] }
      ]
    };
    api.previewSettingsMcpTemplateLibraryBundle.mockResolvedValue(review);
    api.importSettingsMcpTemplateLibraryBundle.mockResolvedValue({
      ...review,
      status: 'completed'
    });
    await renderLibrary();

    const row = await screen.findByRole('row', {
      name: /taichuy\/1flowbase_zh_hans/
    });
    await domEvents.click(within(row).getByRole('button', { name: '导入' }));
    expect(await screen.findByText('覆盖更新')).toBeInTheDocument();
    expect(screen.getByText(/system.get_runtime/)).toBeInTheDocument();
    expect(api.syncSettingsMcpTemplateLibraryBundle).not.toHaveBeenCalled();

    await domEvents.click(screen.getByRole('button', { name: '确认导入并覆盖' }));
    await waitFor(() =>
      expect(api.importSettingsMcpTemplateLibraryBundle).toHaveBeenCalledWith(
        'taichuy',
        '1flowbase_zh_hans',
        {},
        'csrf-123'
      )
    );
  });
});

async function dispatch<T>(event: () => T) {
  let result!: T;
  await act(async () => { result = event(); });
  return result;
}

async function renderSettled(...args: Parameters<typeof render>) {
  let view!: ReturnType<typeof render>;
  await act(async () => { view = render(...args); });
  return view;
}

const domEvents = {
  click: (...args: Parameters<typeof fireEvent.click>) => dispatch(() => fireEvent.click(...args))
};

const mountedClients = new Set<QueryClient>();
afterEach(async () => {
  try {
    await waitFor(() => {
      for (const client of mountedClients) {
        expect(client.isFetching()).toBe(0);
        expect(client.isMutating()).toBe(0);
      }
    });
  } finally {
    cleanup();
    for (const client of mountedClients) client.clear();
    mountedClients.clear();
  }
});
