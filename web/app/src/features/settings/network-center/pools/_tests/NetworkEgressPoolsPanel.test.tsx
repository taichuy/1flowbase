import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { App } from 'antd';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, beforeEach, describe, expect, test, vi } from 'vitest';

const networkCenterApi = vi.hoisted(() => ({
  settingsNetworkEgressPoolsQueryKey: ['settings', 'network-center', 'pools'] as const,
  fetchSettingsNetworkEgressPools: vi.fn(),
  fetchSettingsNetworkEgressProviderTypes: vi.fn(),
  fetchSettingsNetworkEgressProviders: vi.fn(),
  createSettingsNetworkEgressProxy: vi.fn(),
  fetchSettingsNetworkEgressProxy: vi.fn(),
  updateSettingsNetworkEgressProxy: vi.fn(),
  testSettingsNetworkEgressPoolMember: vi.fn(),
  updateSettingsNetworkEgressPoolMember: vi.fn(),
  deleteSettingsNetworkEgressPoolMember: vi.fn(),
  deleteSettingsNetworkEgressPoolMembers: vi.fn()
}));

vi.mock('../../../api/network-center', () => networkCenterApi);

import { AppI18nProvider } from '../../../../../app/AppI18nProvider';
import { loadApplicationI18nResources } from '../../../../../shared/i18n/app-i18n';
import { useAuthStore } from '../../../../../state/auth-store';
import { NetworkEgressPoolsPanel } from '../NetworkEgressPoolsPanel';

async function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
  });
  mountedClients.add(client);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <AppI18nProvider>
      <App>
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      </App>
    </AppI18nProvider>
  );
  return await renderSettled(<NetworkEgressPoolsPanel />, { wrapper });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((next) => {
    resolve = next;
  });
  return {
    promise,
    resolve: async (value: T) => {
      await act(async () => { resolve(value); });
    }
  };
}

function proxyPoolMember(index: number) {
  return {
    id: `member-${index}`,
    provider_id: `provider-${index}`,
    provider_egress_key: `egress-${index}`,
    provider_code: 'builtin_static_http',
    display_name: `Proxy ${index}`,
    address_summary: `203.0.113.${index}:3128`,
    region: null,
    enabled: index !== 20,
    sequence: index,
    health: 'healthy',
    probe_status: 'not_tested',
    probe_http_status: 'not_tested',
    probe_https_status: 'not_tested',
    probe_latency_ms: 0,
    probe_exit_ip: null,
    probe_exit_region: null,
    probe_error_code: null,
    last_probed_at: null
  };
}

describe('NetworkEgressPoolsPanel', () => {
  beforeAll(async () => {
    await loadApplicationI18nResources();
  });

  beforeEach(() => {
    vi.clearAllMocks();
    setOperations([]);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: []
      }
    ]);
    networkCenterApi.fetchSettingsNetworkEgressProviders.mockResolvedValue([]);
    networkCenterApi.fetchSettingsNetworkEgressProxy.mockResolvedValue({
      provider_id: 'provider-1', provider_code: 'builtin_static_http', display_name: 'US proxy', description: 'Initial proxy',
      config: { host: '198.65.36.212', port: '37867', username: 'proxy-user' }, configured_secret_fields: ['password'],
      form_schema: { schema_version: '1flowbase.plugin.form/v1', fields: [{ key: 'host', label: 'Hostname or IP', type: 'string', required: true }, { key: 'port', label: 'Port', type: 'string', required: true }, { key: 'username', label: 'Username', type: 'string' }, { key: 'password', label: 'Password', type: 'string' }] }
    });
    networkCenterApi.updateSettingsNetworkEgressProxy.mockResolvedValue({ provider_id: 'provider-1' });
    networkCenterApi.fetchSettingsNetworkEgressProviderTypes.mockResolvedValue([
      {
        installation_id: null,
        provider_code: 'builtin_static_http',
        display_name: 'HTTP proxy',
        form_schema: {
          schema_version: '1flowbase.plugin.form/v1',
          fields: [
            {
              key: 'host',
              label: 'Hostname or IP',
              type: 'string',
              required: true
            },
            { key: 'port', label: 'Port', type: 'string', required: true },
            { key: 'username', label: 'Username', type: 'string' },
            { key: 'password', label: 'Password', type: 'string' }
          ]
        }
      },
      {
        installation_id: 'clash-installation',
        provider_code: 'clash-proxy',
        display_name: 'Clash / Mihomo Proxy',
        form_schema: {
          schema_version: '1flowbase.plugin.form/v1',
          fields: [
            {
              key: 'subscription_url',
              label: 'Subscription URL',
              type: 'string',
              required: true
            }
          ]
        }
      }
    ]);
  });

  test('AC-GP01 presents proxy creation in the shared fixed-height modal shell', async () => {
    setOperations(['network_egress_proxies.create']);
    await renderPanel();

    await domEvents.click(await screen.findByRole('button', { name: /添加代理|Add proxy/ }));

    expect(screen.getByTestId('fixed-height-modal-scroll-body')).toBeInTheDocument();
  });

  test('AC-OP02 uses the shared data-table layout and field configuration', async () => {
    await renderPanel();

    const shell = await screen.findByTestId('network-center-pools-shell');

    expect(shell).toHaveClass('network-center-pools-shell');
    expect(document.querySelector('.data-table-layout')).toBeInTheDocument();
    expect(document.querySelector('.data-table')).toBeInTheDocument();
    await domEvents.click(screen.getByRole('button', { name: '字段配置' }));
    expect(await screen.findByRole('dialog', { name: '自定义显示字段' })).toBeInTheDocument();
  });

  test('AC-006 tests every proxy on the current page without testing the next page', async () => {
    setOperations(['network_egress_pool_members.test_connection']);
    const pendingFirstProbe = deferred<{ probe_status: string }>();
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: Array.from({ length: 21 }, (_, index) =>
          proxyPoolMember(index + 1)
        )
      }
    ]);
    networkCenterApi.testSettingsNetworkEgressPoolMember.mockImplementation(
      (_, memberId) => {
        if (memberId === 'member-1') return pendingFirstProbe.promise;
        if (memberId === 'member-2') {
          return Promise.reject(new Error('probe request failed'));
        }
        return Promise.resolve({ probe_status: 'succeeded' });
      }
    );
    await renderPanel();

    await screen.findByText('Proxy 1');
    const toolbar = document.querySelector('.data-table__toolbar');
    expect(toolbar).not.toBeNull();
    const testCurrentPageButton = within(toolbar as HTMLElement).getByRole(
      'button',
      { name: /^(测\s*试|Test)$/ }
    );
    await domEvents.click(testCurrentPageButton);

    await waitFor(() =>
      expect(
        networkCenterApi.testSettingsNetworkEgressPoolMember
      ).toHaveBeenCalledTimes(20)
    );
    expect(testCurrentPageButton).toHaveClass('ant-btn-loading');
    expect(
      networkCenterApi.testSettingsNetworkEgressPoolMember
    ).toHaveBeenCalledWith('global-pool', 'member-20', 'csrf-123');
    expect(
      networkCenterApi.testSettingsNetworkEgressPoolMember
    ).not.toHaveBeenCalledWith('global-pool', 'member-21', 'csrf-123');

    await pendingFirstProbe.resolve({ probe_status: 'succeeded' });
    await waitFor(() =>
      expect(testCurrentPageButton).not.toHaveClass('ant-btn-loading')
    );
  });

  test('AC-GP01 creates a manual proxy from the global pool without creating a pool', async () => {
    setOperations(['network_egress_proxies.create']);
    networkCenterApi.createSettingsNetworkEgressProxy.mockResolvedValue({
      id: 'provider-1'
    });
    await renderPanel();
    await domEvents.click(await screen.findByRole('button', { name: /添加代理|Add proxy/ }));
    const createModal = screen.getByTestId('fixed-height-modal-scroll-body');
    await domEvents.mouseDown(within(createModal).getByLabelText(/代理类型|Proxy type/));
    await domEvents.click(await screen.findByText('HTTP proxy'));
    await domEvents.change(within(createModal).getByLabelText(/名称|Name/), {
      target: { value: 'US proxy' }
    });
    await domEvents.change(await within(createModal).findByLabelText('Hostname or IP'), {
      target: { value: '198.65.36.212' }
    });
    await domEvents.change(within(createModal).getByLabelText('Port'), {
      target: { value: '37867' }
    });
    await domEvents.click(screen.getByRole('button', { name: /保\s*存|Save/ }));
    await waitFor(() =>
      expect(networkCenterApi.createSettingsNetworkEgressProxy).toHaveBeenCalledWith(
        {
          provider_code: 'builtin_static_http',
          display_name: 'US proxy',
          description: '',
          config: { host: '198.65.36.212', port: '37867' }
        },
        'csrf-123'
      )
    );
    expect(networkCenterApi.testSettingsNetworkEgressPoolMember).not.toHaveBeenCalled();
    expect(screen.queryByText(/创建代理池|Create proxy pool/)).not.toBeInTheDocument();
  });

  test('AC-GP02 submits an extension parser form directly from proxy creation', async () => {
    setOperations(['network_egress_proxies.create']);
    networkCenterApi.createSettingsNetworkEgressProxy.mockResolvedValue({
      id: 'provider-2'
    });
    await renderPanel();
    await domEvents.click(await screen.findByRole('button', { name: /添加代理|Add proxy/ }));
    const createModal = screen.getByTestId('fixed-height-modal-scroll-body');
    await domEvents.mouseDown(within(createModal).getByLabelText(/代理类型|Proxy type/));
    await domEvents.click(await screen.findByText('Clash / Mihomo Proxy'));
    await domEvents.change(within(createModal).getByLabelText(/名称|Name/), {
      target: { value: 'Subscription' }
    });
    await domEvents.change(await within(createModal).findByLabelText('Subscription URL'), {
      target: { value: 'https://example.com/subscription' }
    });
    await domEvents.click(screen.getByRole('button', { name: /保\s*存|Save/ }));
    await waitFor(() =>
      expect(networkCenterApi.createSettingsNetworkEgressProxy).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_code: 'clash-proxy',
          config: { subscription_url: 'https://example.com/subscription' }
        }),
        'csrf-123'
      )
    );
  });

  test('AC-OP02 renders safe operating fields and tests one proxy through the backend', async () => {
    setOperations(['network_egress_pool_members.test_connection']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: [
          {
            id: 'member-1',
            provider_id: 'provider-1',
            provider_egress_key: 'static-http',
            provider_code: 'builtin_static_http',
            display_name: 'US proxy',
            address_summary: '198.65.36.212:37867',
            region: 'United States',
            enabled: true,
            sequence: 0,
            health: 'healthy',
            probe_status: 'succeeded',
            probe_latency_ms: 32,
            probe_exit_ip: '198.65.36.212',
            probe_error_code: null,
            last_probed_at: '2026-08-22T03:00:00Z'
          }
        ]
      }
    ]);
    networkCenterApi.testSettingsNetworkEgressPoolMember.mockResolvedValue({
      probe_status: 'succeeded'
    });
    await renderPanel();

    expect(await screen.findByRole('columnheader', { name: /名称|Name/ })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: /代理类型|Proxy types/ })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: /延迟|Latency/ })).toBeInTheDocument();
    expect(await screen.findByText('HTTP proxy')).toBeInTheDocument();
    expect(screen.queryByText('builtin_static_http')).not.toBeInTheDocument();
    expect(await screen.findByText('198.65.36.212:37867')).toBeInTheDocument();
    const address = screen.queryByText('198.65.36.212:37867');
    expect(address).toBeInTheDocument();
    expect(address?.closest('code')).not.toBeInTheDocument();
    expect(screen.getByText('32ms')).toBeInTheDocument();
    const tableBody = document.querySelector('.ant-table-tbody');
    expect(tableBody).not.toBeNull();
    await domEvents.click(within(tableBody as HTMLElement).getByRole('button', {
        name: /测试|Test/
      }));

    await waitFor(() => expect(networkCenterApi.testSettingsNetworkEgressPoolMember).toHaveBeenCalledWith('global-pool', 'member-1', 'csrf-123'));
  });

  test('AC-OP02 keeps testing feedback independent for each proxy member', async () => {
    setOperations(['network_egress_pool_members.test_connection']);
    const pendingFirstProbe = deferred<{ probe_status: string }>();
    const pendingSecondProbe = deferred<{ probe_status: string }>();
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: [
          {
            id: 'member-1',
            provider_id: 'provider-1',
            provider_egress_key: 'static-http',
            provider_code: 'builtin_static_http',
            display_name: 'US proxy',
            address_summary: '198.65.36.212:37867',
            region: null,
            enabled: true,
            sequence: 0,
            health: 'healthy',
            probe_status: 'not_tested',
            probe_http_status: 'not_tested',
            probe_https_status: 'not_tested',
            probe_latency_ms: 0,
            probe_exit_ip: null,
            probe_exit_region: null,
            probe_error_code: null,
            last_probed_at: null
          },
          {
            id: 'member-2',
            provider_id: 'provider-2',
            provider_egress_key: 'static-http',
            provider_code: 'builtin_static_http',
            display_name: 'EU proxy',
            address_summary: '203.0.113.2:3128',
            region: null,
            enabled: true,
            sequence: 1,
            health: 'healthy',
            probe_status: 'not_tested',
            probe_http_status: 'not_tested',
            probe_https_status: 'not_tested',
            probe_latency_ms: 0,
            probe_exit_ip: null,
            probe_exit_region: null,
            probe_error_code: null,
            last_probed_at: null
          }
        ]
      }
    ]);
    networkCenterApi.testSettingsNetworkEgressPoolMember.mockImplementation((_, memberId) => (memberId === 'member-1' ? pendingFirstProbe.promise : pendingSecondProbe.promise));
    await renderPanel();

    await screen.findByText('US proxy');
    const tableBody = document.querySelector('.ant-table-tbody');
    expect(tableBody).not.toBeNull();
    const testButtons = within(tableBody as HTMLElement).getAllByRole('button', {
      name: /测试|Test/
    });
    await domEvents.click(testButtons[0]);

    await waitFor(() => expect(networkCenterApi.testSettingsNetworkEgressPoolMember).toHaveBeenCalledWith('global-pool', 'member-1', 'csrf-123'));
    expect(testButtons[0]).toHaveClass('ant-btn-loading');
    expect(testButtons[1]).not.toHaveClass('ant-btn-loading');
    expect(testButtons[1]).toBeEnabled();

    await domEvents.click(testButtons[1]);
    await waitFor(() => expect(networkCenterApi.testSettingsNetworkEgressPoolMember).toHaveBeenCalledWith('global-pool', 'member-2', 'csrf-123'));
    expect(testButtons[0]).toHaveClass('ant-btn-loading');
    expect(testButtons[1]).toHaveClass('ant-btn-loading');

    await pendingFirstProbe.resolve({ probe_status: 'succeeded' });
    await pendingSecondProbe.resolve({ probe_status: 'succeeded' });
  });

  test('AC-OP05 shows a persisted latency column and defaults an untested proxy to 0ms', async () => {
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: [
          {
            id: 'member-1',
            provider_id: 'provider-1',
            provider_egress_key: 'static-http',
            provider_code: 'builtin_static_http',
            display_name: 'Untested proxy',
            address_summary: '198.65.36.212:37867',
            region: null,
            enabled: true,
            sequence: 0,
            health: 'healthy',
            probe_status: 'not_tested',
            probe_http_status: 'not_tested',
            probe_https_status: 'not_tested',
            probe_latency_ms: 0,
            probe_exit_ip: null,
            probe_exit_region: null,
            probe_error_code: null,
            last_probed_at: null
          }
        ]
      }
    ]);
    await renderPanel();

    expect(await screen.findByRole('columnheader', { name: /延迟|Latency/ })).toBeInTheDocument();
    expect(await screen.findByText('Untested proxy')).toBeInTheDocument();
    expect(screen.getByText('0ms')).toBeInTheDocument();
  });

  test('AC-001 edits proxy configuration in the creation form and preserves configured secrets', async () => {
    setOperations([
      'network_egress_proxies.update',
      'network_egress_pool_members.test_connection'
    ]);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: [
          {
            id: 'member-1',
            provider_id: 'provider-1',
            provider_egress_key: 'static-http',
            provider_code: 'builtin_static_http',
            display_name: 'US proxy',
            description: 'Initial proxy',
            address_summary: '198.65.36.212:37867',
            region: null,
            enabled: true,
            sequence: 0,
            health: 'healthy',
            probe_status: 'not_tested',
            probe_latency_ms: 0,
            probe_exit_ip: null,
            probe_error_code: null,
            last_probed_at: null
          }
        ]
      }
    ]);
    networkCenterApi.updateSettingsNetworkEgressPoolMember.mockResolvedValue({
      id: 'member-1'
    });
    await renderPanel();

    await screen.findByText('US proxy');
    const tableBody = document.querySelector('.ant-table-tbody');
    expect(tableBody).not.toBeNull();
    expect(
      within(tableBody as HTMLElement).getByRole('button', { name: '测试' })
    ).toBeInTheDocument();
    expect(screen.getByText('HTTP 未测试')).toBeInTheDocument();
    expect(screen.getByText('HTTPS 未测试')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '测试连接' })).not.toBeInTheDocument();
    await domEvents.click(screen.getByRole('button', { name: '编辑' }));
    const host = await screen.findByLabelText('Hostname or IP');
    expect(host).toHaveValue('198.65.36.212');
    expect(screen.getByLabelText('Port')).toHaveValue('37867');
    expect(screen.getByLabelText('Password')).toHaveValue('');
    expect(screen.queryByLabelText(/成员顺序|Member sequence/)).not.toBeInTheDocument();
    await domEvents.change(host, { target: { value: '203.0.113.25' } });
    await domEvents.change(screen.getByLabelText(/名称|Name/), { target: { value: 'Updated proxy' } });
    await domEvents.click(screen.getByRole('button', { name: /保\s*存|Save/ }));
    await waitFor(() => expect(networkCenterApi.updateSettingsNetworkEgressProxy).toHaveBeenCalledWith('provider-1', {
      provider_code: 'builtin_static_http', display_name: 'Updated proxy', description: 'Initial proxy',
      config: { host: '203.0.113.25', port: '37867', username: 'proxy-user' }
    }, 'csrf-123'));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(networkCenterApi.updateSettingsNetworkEgressPoolMember).not.toHaveBeenCalled();
    expect(
      screen.getAllByRole('button', { name: /^(删\s*除|Delete)$/ }).length
    ).toBeGreaterThan(0);
  });

  test('AC-003 preserves the draft after a save error and allows retry with a new password', async () => {
    setOperations(['network_egress_proxies.update']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([{ id: 'global-pool', members: [proxyPoolMember(1)] }]);
    networkCenterApi.updateSettingsNetworkEgressProxy.mockRejectedValueOnce(new Error('save failed'));
    await renderPanel();
    await domEvents.click(await screen.findByRole('button', { name: '编辑' }));
    const host = await screen.findByLabelText('Hostname or IP');
    await domEvents.change(host, { target: { value: '203.0.113.30' } });
    await domEvents.change(screen.getByLabelText('Password'), { target: { value: 'new-password' } });
    await domEvents.click(screen.getByRole('button', { name: /保\s*存|Save/ }));
    await screen.findByText(/代理更新失败|Failed to update proxy/);
    expect(host).toHaveValue('203.0.113.30');
    expect(screen.getByLabelText('Password')).toHaveValue('new-password');
    await waitFor(() => expect(screen.getByRole('button', { name: /保\s*存|Save/ })).not.toHaveClass('ant-btn-loading'));
    await domEvents.click(screen.getByRole('button', { name: /保\s*存|Save/ }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(networkCenterApi.updateSettingsNetworkEgressProxy).toHaveBeenLastCalledWith('provider-1', expect.objectContaining({ config: expect.objectContaining({ password: 'new-password', host: '203.0.113.30' }) }), 'csrf-123');
  });

  test('AC-003 disables saving while configuration is unavailable and reloads on retry', async () => {
    setOperations(['network_egress_proxies.update']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([{ id: 'global-pool', members: [proxyPoolMember(1)] }]);
    networkCenterApi.fetchSettingsNetworkEgressProxy.mockRejectedValueOnce(new Error('load failed'));
    await renderPanel();
    await domEvents.click(await screen.findByRole('button', { name: '编辑' }));
    await screen.findByText(/代理配置加载失败|Failed to load proxy configuration/);
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByRole('button', { name: /保\s*存|Save/ })).toBeDisabled();
    await domEvents.click(within(dialog).getByRole('button', { name: /刷\s*新|Refresh/ }));
    expect(await screen.findByLabelText('Hostname or IP')).toHaveValue('198.65.36.212');
    expect(within(dialog).getByRole('button', { name: /保\s*存|Save/ })).toBeEnabled();
  });

  test('AC-003 discards cancelled edits before opening a different proxy', async () => {
    setOperations(['network_egress_proxies.update']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([{ id: 'global-pool', members: [proxyPoolMember(1), proxyPoolMember(2)] }]);
    await renderPanel();
    await domEvents.click((await screen.findAllByRole('button', { name: '编辑' }))[0]);
    await domEvents.change(await screen.findByLabelText('Hostname or IP'), { target: { value: 'unsaved-host' } });
    await domEvents.click(screen.getByRole('button', { name: /取\s*消|Cancel/ }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    networkCenterApi.fetchSettingsNetworkEgressProxy.mockResolvedValueOnce({
      provider_id: 'provider-2', provider_code: 'builtin_static_http', display_name: 'Proxy 2', description: '',
      config: { host: '203.0.113.2', port: '3128' }, configured_secret_fields: [],
      form_schema: { fields: [{ key: 'host', label: 'Hostname or IP', type: 'string', required: true }, { key: 'port', label: 'Port', type: 'string', required: true }] }
    });
    await domEvents.click(screen.getAllByRole('button', { name: '编辑' })[1]);
    expect(await screen.findByLabelText('Hostname or IP')).toHaveValue('203.0.113.2');
    expect(networkCenterApi.updateSettingsNetworkEgressProxy).not.toHaveBeenCalled();
  });

  test('AC-OP04 exposes a successful HTTP egress and failed HTTPS CONNECT separately', async () => {
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: [
          {
            id: 'member-1',
            provider_id: 'provider-1',
            provider_egress_key: 'static-http',
            provider_code: 'builtin_static_http',
            display_name: 'US proxy',
            address_summary: '198.65.36.212:37867',
            region: 'California',
            enabled: true,
            sequence: 0,
            health: 'healthy',
            probe_status: 'failed',
            probe_http_status: 'succeeded',
            probe_https_status: 'failed',
            probe_latency_ms: 42,
            probe_exit_ip: '198.65.36.212',
            probe_exit_region: 'California',
            probe_error_code: 'https_connect_failed',
            last_probed_at: '2026-08-22T03:00:00Z'
          }
        ]
      }
    ]);
    await renderPanel();

    expect(await screen.findByText('HTTP 可用')).toBeInTheDocument();
    expect(screen.getByText('HTTPS 不可用')).toBeInTheDocument();
    expect(screen.getByText('HTTPS CONNECT 被拒绝')).toBeInTheDocument();
    expect(screen.getByText('California')).toBeInTheDocument();
  });

  test('AC-001 deletes selected members with a concise toolbar label and count in confirmation', async () => {
    setOperations(['network_egress_pool_members.batch_delete']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: Array.from({ length: 21 }, (_, index) =>
          proxyPoolMember(index + 1)
        )
      }
    ]);
    networkCenterApi.deleteSettingsNetworkEgressPoolMembers.mockResolvedValue(undefined);
    await renderPanel();

    await screen.findByText('Proxy 1');
    const toolbar = document.querySelector('.data-table__toolbar');
    expect(toolbar).not.toBeNull();
    const deleteButton = within(toolbar as HTMLElement).getByRole('button', {
      name: /^(删\s*除|Delete)$/
    });
    expect(deleteButton).toBeDisabled();

    await domEvents.click(screen.getAllByRole('checkbox')[1]);
    await domEvents.click(screen.getByRole('button', { name: /^(下一页|Next Page)$/i }));
    await screen.findByText('Proxy 21');
    await domEvents.click(screen.getAllByRole('checkbox')[1]);
    expect(deleteButton).toBeEnabled();
    await domEvents.click(deleteButton);

    expect(await screen.findByText(/删除选中的 2 个代理|Delete 2 selected proxies/)).toBeInTheDocument();
    await domEvents.click(screen.getByRole('button', { name: /确\s*定|OK|Confirm/ }));
    await waitFor(() =>
      expect(networkCenterApi.deleteSettingsNetworkEgressPoolMembers).toHaveBeenCalledWith(
        'global-pool',
        { selection: 'selected', member_ids: ['member-1', 'member-21'] },
        'csrf-123'
      )
    );
  });

  test('AC-002 deletes every pool member regardless of the current filter', async () => {
    setOperations(['network_egress_pool_members.batch_delete']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([
      {
        id: 'global-pool',
        display_name: 'Global proxy pool',
        selection_strategy: 'healthy_first',
        members: [proxyPoolMember(1), proxyPoolMember(2), proxyPoolMember(3)]
      }
    ]);
    networkCenterApi.deleteSettingsNetworkEgressPoolMembers.mockResolvedValue(undefined);
    await renderPanel();

    await screen.findByText('Proxy 1');
    await domEvents.change(screen.getByRole('searchbox'), { target: { value: 'Proxy 1' } });
    const filterForm = screen.getByRole('form', { name: /搜索代理|Search proxies/ });
    await domEvents.submit(filterForm);
    await waitFor(() => expect(screen.queryByText('Proxy 2')).not.toBeInTheDocument());

    const toolbar = document.querySelector('.data-table__toolbar');
    expect(toolbar).not.toBeNull();
    await domEvents.click(within(toolbar as HTMLElement).getByRole('button', {
        name: /全部删除|Delete all/
      }));
    expect(await screen.findByText(/删除代理池中的全部 3 个代理|Delete all 3 proxies in the pool/)).toBeInTheDocument();
    await domEvents.click(screen.getByRole('button', { name: /确\s*定|OK|Confirm/ }));
    await waitFor(() =>
      expect(networkCenterApi.deleteSettingsNetworkEgressPoolMembers).toHaveBeenCalledWith(
        'global-pool',
        { selection: 'all' },
        'csrf-123'
      )
    );
  });
  test('read grants retain proxy details and filters without create, edit, delete or connection tests', async () => {
    setOperations(['network_egress_pools.list', 'network_egress_proxies.get']);
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([{ id: 'global-pool', members: [proxyPoolMember(1)] }]);
    await renderPanel();
    const row = await screen.findByRole('row', { name: /Proxy 1/ });
    expect(within(row).getByRole('switch')).toBeDisabled();
    expect(within(row).getByRole('button', { name: /测试|Test/ })).toBeDisabled();
    expect(within(row).getByRole('button', { name: /删除|Delete/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /添加代理|Add proxy/ })).toBeDisabled();
    await domEvents.click(within(row).getByRole('button', { name: /编辑|Edit/ }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByDisplayValue('US proxy')).toBeDisabled();
    expect(within(dialog).getByRole('button', { name: /^保\s*存$|^Save$/ })).toBeDisabled();
    expect(within(dialog).getByRole('button', { name: /取\s*消|Cancel/ })).toBeEnabled();
    expect(networkCenterApi.updateSettingsNetworkEgressProxy).not.toHaveBeenCalled();
    expect(networkCenterApi.testSettingsNetworkEgressPoolMember).not.toHaveBeenCalled();
  });

  test('connection-test permission does not enable proxy or member mutation', async () => {
    setOperations(['network_egress_pools.list', 'network_egress_pool_members.test_connection']);
    networkCenterApi.testSettingsNetworkEgressPoolMember.mockResolvedValue({ probe_status: 'succeeded' });
    networkCenterApi.fetchSettingsNetworkEgressPools.mockResolvedValue([{ id: 'global-pool', members: [proxyPoolMember(1)] }]);
    await renderPanel();
    const row = await screen.findByRole('row', { name: /Proxy 1/ });
    expect(within(row).getByRole('switch')).toBeDisabled();
    expect(within(row).getByRole('button', { name: /删除|Delete/ })).toBeDisabled();
    await domEvents.click(within(row).getByRole('button', { name: /测试|Test/ }));
    await waitFor(() => expect(networkCenterApi.testSettingsNetworkEgressPoolMember).toHaveBeenCalledWith('global-pool', 'member-1', 'csrf-123'));
    expect(networkCenterApi.updateSettingsNetworkEgressPoolMember).not.toHaveBeenCalled();
    expect(networkCenterApi.deleteSettingsNetworkEgressPoolMember).not.toHaveBeenCalled();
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
  click: (...args: Parameters<typeof fireEvent.click>) => dispatch(() => fireEvent.click(...args)),
  mouseDown: (...args: Parameters<typeof fireEvent.mouseDown>) => dispatch(() => fireEvent.mouseDown(...args)),
  change: (...args: Parameters<typeof fireEvent.change>) => dispatch(() => fireEvent.change(...args)),
  submit: (...args: Parameters<typeof fireEvent.submit>) => dispatch(() => fireEvent.submit(...args))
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

function setOperations(permissions: readonly string[]) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: { id: 'member', account: 'member', effective_display_role: 'member', current_workspace_id: 'workspace-1' },
    me: { id: 'member', account: 'member', email: '', phone: null, nickname: '', name: '', avatar_url: null, introduction: '', effective_display_role: 'member', policy_fingerprint: 'fixture-policy' }
  });
  seedAccessFixture(permissions);
}
