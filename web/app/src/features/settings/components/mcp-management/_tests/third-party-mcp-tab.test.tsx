import { useMcpTablePagination } from '../mcp-management-state';
import '../../../../../test/fixtures/rc-util-unique-ids';
import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { useAuthStore } from '../../../../../state/auth-store';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

const upstreamApi = vi.hoisted(() => ({
  settingsMcpCatalogQueryKey: ['settings', 'mcp-management', 'catalog'],
  settingsMcpInstancesQueryKey: ['settings', 'mcp-management', 'instances'],
  settingsMcpToolsQueryKey: ['settings', 'mcp-management', 'tools'],
  settingsMcpUpstreamConnectionsQueryKey: [
    'settings',
    'mcp-management',
    'upstream-connections'
  ],
  createSettingsMcpUpstreamConnection: vi.fn(),
  deleteSettingsMcpUpstreamConnection: vi.fn(),
  deleteSettingsMcpUpstreamConnectionCredentials: vi.fn(),
  discoverSettingsMcpUpstreamConnection: vi.fn(),
  fetchSettingsMcpUpstreamConnections: vi.fn(),
  fetchSettingsMcpInstanceDirectory: vi.fn(async () => ({
    instance_record_id: 'instance-record-1',
    groups: [],
    bindings: []
  })),
  replaceSettingsMcpInstanceDirectory: vi.fn(),
  importSettingsMcpUpstreamTools: vi.fn(),
  saveSettingsMcpUpstreamConnectionCredentials: vi.fn(),
  testSettingsMcpUpstreamConnection: vi.fn(),
  testSettingsMcpUpstreamConnectionDraft: vi.fn(),
  updateSettingsMcpUpstreamConnection: vi.fn()
}));

vi.mock('../../../api/mcp-management', () => upstreamApi);
vi.mock('@1flowbase/api-client/auth', async (original) => ({
  ...(await original<typeof import('@1flowbase/api-client/auth')>()),
  // Operations not seeded for this scenario remain denied without a network call.
  evaluateConsoleAccess: async () => ({ allowed: {}, policy_fingerprint: '' })
}));

import { AppProviders } from '../../../../../app/AppProviders';
import { ThirdPartyMcpTab } from '../upstream/ThirdPartyMcpTab';

const connection = {
  connection_id: '019b-connection',
  workspace_id: 'workspace-1',
  name: 'Acme MCP',
  endpoint: 'https://mcp.acme.example/mcp',
  transport: 'streamable_http' as const,
  auth_type: 'none' as const,
  status: 'enabled',
  credentials_status: 'not_required',
  custom_header_name: null,
  last_connected_at: null,
  last_discovered_at: null,
  last_error: null,
  created_at: '2026-07-14T08:00:00Z',
  updated_at: '2026-07-14T08:00:00Z'
};

function renderTab(permissions: readonly string[] = []) {
  seedAccessFixture(['mcp.upstream_connections.view', ...permissions]);
  const onImported = vi.fn();
  function Tab() {
    return <ThirdPartyMcpTab {...useMcpTablePagination()} onImported={onImported} />;
  }
  render(
    <AppProviders>
      <Tab />
    </AppProviders>
  );
  return { onImported };
}

describe('ThirdPartyMcpTab', () => {
  beforeEach(() => {
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf-123',
      actor: {
        id: 'member-1',
        account: 'member',
        effective_display_role: 'member',
        current_workspace_id: 'workspace-1'
      },
      me: null
    });
    vi.clearAllMocks();
    upstreamApi.fetchSettingsMcpUpstreamConnections.mockResolvedValue([
      connection
    ]);
    upstreamApi.createSettingsMcpUpstreamConnection.mockResolvedValue({
      ...connection,
      connection_id: '019b-created'
    });
    upstreamApi.updateSettingsMcpUpstreamConnection.mockResolvedValue(
      connection
    );
    upstreamApi.testSettingsMcpUpstreamConnection.mockResolvedValue({
      connection_id: connection.connection_id,
      ok: true,
      server_name: 'Acme Server',
      server_version: '1.2.3',
      protocol_version: '2025-03-26',
      tested_at: '2026-07-14T08:30:00Z',
      error: null
    });
    upstreamApi.testSettingsMcpUpstreamConnectionDraft.mockResolvedValue({
      ok: true,
      server_name: 'Draft Server',
      server_version: '2.0.0',
      protocol_version: '2025-03-26',
      tested_at: '2026-07-14T08:30:00Z',
      error: null
    });
    upstreamApi.discoverSettingsMcpUpstreamConnection.mockResolvedValue({
      connection_id: connection.connection_id,
      server_name: 'Acme Server',
      server_version: '1.2.3',
      protocol_version: '2025-03-26',
      discovered_at: '2026-07-14T08:30:00Z',
      items: [
        {
          remote_tool_name: 'search_documents',
          description: 'Search documents',
          input_schema: { type: 'object' },
          output_schema: { type: 'object' },
          source_status: 'not_imported',
          imported_tool_id: null,
          schema_hash: 'sha256:new'
        },
        {
          remote_tool_name: 'get_document',
          description: 'Get a document',
          input_schema: { type: 'object' },
          output_schema: { type: 'object' },
          source_status: 'definition_changed',
          imported_tool_id: 'get_document',
          schema_hash: 'sha256:changed'
        }
      ]
    });
    upstreamApi.importSettingsMcpUpstreamTools.mockResolvedValue([]);
  });

  test('pages connections and keeps row actions bound to the visible connection', async () => {
    upstreamApi.fetchSettingsMcpUpstreamConnections.mockResolvedValue(
      Array.from({ length: 41 }, (_, index) => ({
        ...connection,
        connection_id: `connection-${index + 1}`,
        name: `Connection ${index + 1}`
      }))
    );
    renderTab();
    await screen.findByText('Connection 1');
    expect(screen.queryByText('Connection 21')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /^(页|Page) 2$/i }));
    expect(screen.queryByText('Connection 1')).not.toBeInTheDocument();
    const row = screen.getByText('Connection 21').closest('tr')!;
    fireEvent.click(
      within(row).getByRole('button', { name: '编辑连接 Connection 21' })
    );
    const dialog = await screen.findByRole('dialog', {
      name: '编辑第三方 MCP 连接'
    });
    expect(
      within(dialog).getByDisplayValue('Connection 21')
    ).toBeInTheDocument();
  });

  test('AC-1993-004 uses the shared loading state for the initial connection request', async () => {
    let complete!: (connections: (typeof connection)[]) => void;
    upstreamApi.fetchSettingsMcpUpstreamConnections.mockImplementation(
      () => new Promise((resolve) => { complete = resolve; })
    );

    renderTab();

    expect(
      screen.getByRole('status', {
        name: 'thinking'
      })
    ).toBeVisible();
    await act(async () => complete([connection]));
    expect(await screen.findByText(connection.name)).toBeVisible();
  });

  test('AC-004 keeps the connection list as the tab view and creates in a modal', async () => {
    renderTab(['mcp.upstream_connections.create']);

    expect(await screen.findByText('Acme MCP')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '新增连接' }));

    const dialog = screen.getByRole('dialog', { name: '新增第三方 MCP 连接' });
    expect(
      within(dialog).getByText('HTTPS Streamable HTTP')
    ).toBeInTheDocument();
    fireEvent.mouseDown(
      within(dialog).getByRole('combobox', { name: 'Transport' })
    );
    expect(
      await screen.findByRole('option', { name: 'HTTPS Streamable HTTP' })
    ).toBeInTheDocument();
    expect(
      screen.queryByRole('option', { name: /SSE|stdio/i })
    ).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByRole('option', { name: 'HTTPS Streamable HTTP' })
    );
    fireEvent.mouseDown(
      within(dialog).getByRole('combobox', { name: '认证类型' })
    );
    expect(
      await screen.findByRole('option', { name: 'none' })
    ).toBeInTheDocument();
    expect(screen.getByRole('option', { name: 'bearer' })).toBeInTheDocument();
    expect(
      screen.getByRole('option', { name: 'custom_header' })
    ).toBeInTheDocument();
    expect(
      screen.queryByRole('option', { name: /oauth/i })
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('option', { name: 'none' }));
    fireEvent.change(within(dialog).getByLabelText('连接名称'), {
      target: { value: 'New MCP' }
    });
    fireEvent.change(within(dialog).getByLabelText('Endpoint'), {
      target: { value: 'https://new.example/mcp' }
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(
        upstreamApi.createSettingsMcpUpstreamConnection
      ).toHaveBeenCalledWith(
        {
          name: 'New MCP',
          endpoint: 'https://new.example/mcp',
          transport: 'streamable_http',
          auth_type: 'none',
          custom_header_name: null,
          status: 'enabled'
        },
        'csrf-123'
      );
    });
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: '新增第三方 MCP 连接' })
      ).not.toBeInTheDocument();
    });
  });

  test('AC-004 tests a connection in a modal with backend result fields', async () => {
    renderTab(['test_connection']);
    expect(await screen.findByText('Acme MCP')).toBeInTheDocument();

    expect(
      screen.getByRole('button', { name: '发现 Tool Acme MCP' })
    ).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: '测试连接 Acme MCP' }));

    const dialog = await screen.findByRole('dialog', { name: '连接测试' });
    expect(await within(dialog).findByText('Acme Server')).toBeInTheDocument();
    expect(within(dialog).getByText('2025-03-26')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: /关\s*闭/u }));
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: '连接测试' })
      ).not.toBeInTheDocument();
    });
  });

  test('tests the current form without saving and keeps cancel-test-save footer order', async () => {
    renderTab(['mcp.upstream_connections.create', 'test_draft_connection']);
    expect(await screen.findByText('Acme MCP')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '新增连接' }));

    const dialog = screen.getByRole('dialog', { name: '新增第三方 MCP 连接' });
    fireEvent.change(within(dialog).getByLabelText('连接名称'), {
      target: { value: 'Draft MCP' }
    });
    fireEvent.change(within(dialog).getByLabelText('Endpoint'), {
      target: { value: 'https://draft.example/mcp' }
    });
    const cancelButton = within(dialog).getByRole('button', { name: '取消' });
    const testButton = within(dialog).getByRole('button', { name: '测试' });
    const saveButton = within(dialog).getByRole('button', { name: '保存' });
    expect(
      cancelButton.compareDocumentPosition(testButton) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(
      testButton.compareDocumentPosition(saveButton) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);

    fireEvent.click(testButton);

    await waitFor(() => {
      expect(
        upstreamApi.testSettingsMcpUpstreamConnectionDraft
      ).toHaveBeenCalledWith(
        {
          connection_id: null,
          endpoint: 'https://draft.example/mcp',
          transport: 'streamable_http',
          auth_type: 'none',
          custom_header_name: null,
          credential: null
        },
        'csrf-123'
      );
    });
    expect(
      upstreamApi.createSettingsMcpUpstreamConnection
    ).not.toHaveBeenCalled();
    expect(await screen.findByText('Draft Server')).toBeInTheDocument();
  });

  test('tests an edited connection with its saved credential when the credential field is blank', async () => {
    upstreamApi.fetchSettingsMcpUpstreamConnections.mockResolvedValue([
      {
        ...connection,
        auth_type: 'bearer',
        credentials_status: 'configured'
      }
    ]);
    renderTab(['mcp.upstream_connections.update', 'test_draft_connection']);
    expect(await screen.findByText('Acme MCP')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '编辑连接 Acme MCP' }));

    const dialog = screen.getByRole('dialog', {
      name: '编辑第三方 MCP 连接'
    });
    fireEvent.change(within(dialog).getByLabelText('Endpoint'), {
      target: { value: 'https://edited.example/mcp' }
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '测试' }));

    await waitFor(() => {
      expect(
        upstreamApi.testSettingsMcpUpstreamConnectionDraft
      ).toHaveBeenCalledWith(
        {
          connection_id: connection.connection_id,
          endpoint: 'https://edited.example/mcp',
          transport: 'streamable_http',
          auth_type: 'bearer',
          custom_header_name: null,
          credential: null
        },
        'csrf-123'
      );
    });
    expect(
      upstreamApi.updateSettingsMcpUpstreamConnection
    ).not.toHaveBeenCalled();
    expect(
      upstreamApi.saveSettingsMcpUpstreamConnectionCredentials
    ).not.toHaveBeenCalled();
  });

  test('AC-007 AC-008 AC-015 discovers, searches, previews differences, and imports a selection', async () => {
    const { onImported } = renderTab([
      'mcp.upstream_connections.discover',
      'mcp.upstream_tools.import'
    ]);
    expect(await screen.findByText('Acme MCP')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '发现 Tool Acme MCP' }));

    const dialog = await screen.findByRole('dialog', {
      name: '发现与导入 Tool'
    });
    expect(
      await within(dialog).findByText('search_documents')
    ).toBeInTheDocument();
    expect(within(dialog).getByText('定义已变化')).toBeInTheDocument();
    fireEvent.change(within(dialog).getByPlaceholderText('搜索远端 Tool'), {
      target: { value: 'search' }
    });
    expect(within(dialog).queryByText('get_document')).not.toBeInTheDocument();
    fireEvent.click(
      within(dialog).getByRole('checkbox', { name: '选择 search_documents' })
    );
    fireEvent.click(
      within(dialog).getByRole('button', { name: '导入所选 Tool' })
    );

    await waitFor(() => {
      expect(upstreamApi.importSettingsMcpUpstreamTools).toHaveBeenCalledWith(
        connection.connection_id,
        { remote_tool_names: ['search_documents'] },
        'csrf-123'
      );
    });
    expect(onImported).toHaveBeenCalledTimes(1);
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: '发现与导入 Tool' })
      ).not.toBeInTheDocument();
    });
  });
});
