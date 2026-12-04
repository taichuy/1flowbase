import { useAuthStore } from '../../../../../../state/auth-store';
import { i18nText } from '../../../../../../shared/i18n/text';
import { seedAccessFixture } from '../../../../../../test/fixtures/console-access';
import { App } from 'antd';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConsoleMcpCatalog, ConsoleMcpTool } from '@1flowbase/api-client';
import { McpToolsTab } from '../../McpToolsTab';
import { installProgressiveMcpApi } from '../../_tests/mcp-management-panel/fixtures/progressive-api';

const api = vi.hoisted(() => ({
  updateSettingsMcpTool: vi.fn(),
  fetchSettingsMcpToolsPage: vi.fn(),
  fetchSettingsMcpTool: vi.fn(),
  fetchSettingsMcpInterfaceCapabilitiesPage: vi.fn(),
  fetchSettingsMcpInterfaceCapability: vi.fn()
}));
vi.mock('../../../../api/mcp-management', async (original) => ({
  ...(await original<typeof import('../../../../api/mcp-management')>()),
  ...api
}));
vi.mock('@1flowbase/api-client/auth', async (original) => ({
  ...(await original<typeof import('@1flowbase/api-client/auth')>()),
  // Operations not seeded for this scenario remain denied without a network call.
  evaluateConsoleAccess: async () => ({ allowed: {}, policy_fingerprint: '' })
}));
vi.mock(
  '../../../../../../shared/ui/markdown-ir-editor/MarkdownIrEditor',
  () => ({
    MarkdownIrEditor: ({
      ariaLabel,
      value
    }: {
      ariaLabel: string;
      value: string;
    }) => <textarea aria-label={ariaLabel} value={value ?? ''} readOnly />
  })
);

const tool: ConsoleMcpTool = {
  id: 'tool',
  workspace_id: 'workspace',
  tool_id: 'read_tab',
  name: 'Read tab',
  short_description: 'Read tab content',
  full_description: '',
  execution_target: { kind: 'assistant_client', capability_code: 'read_tab' },
  operation: 'read_tab',
  parameter_schema: { type: 'object', properties: {} },
  result_schema: { type: 'object', properties: {} },
  input_mapping: {},
  output_mapping: {},
  max_inline_chars: 1200,
  response_fields: ['/title'],
  permission_code: null,
  risk_level: 'low',
  des_id: 'abcdefgh',
  des_id_required: false,
  status: 'enabled',
  availability_status: 'available',
  availability_reason: null,
  revision: 1,
  managed_by: null
};

async function openEditor(action: 'auto.edit' | 'auto.view' = 'auto.edit') {
  const catalog: ConsoleMcpCatalog = {
    instances: [],
    groups: [],
    tools: [tool],
    bindings: [],
    discovery_policies: []
  };
  installProgressiveMcpApi(api, catalog, []);
  render(
    <QueryClientProvider
      client={
        new QueryClient({
          defaultOptions: {
            queries: { retry: false },
            mutations: { retry: false }
          }
        })
      }
    >
      <App>
        <McpToolsTab />
      </App>
    </QueryClientProvider>
  );
  const row = await screen.findByRole('row', { name: /Read tab/ });
  fireEvent.click(
    within(row).getByRole('button', { name: i18nText('settings', action) })
  );
  const dialog = await screen.findByRole('dialog');
  await within(dialog).findByRole('spinbutton', {
    name: '默认返回长度（字符）'
  });
  return dialog;
}

describe('MCP return default editor', () => {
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
    seedAccessFixture(['mcp.tools.update']);
    api.updateSettingsMcpTool.mockReset();
    api.updateSettingsMcpTool.mockResolvedValue(tool);
    window.history.replaceState(null, '', '/settings/mcp-management');
  });

  it('opens an existing tool read-only without update access', async () => {
    seedAccessFixture([]);
    const dialog = await openEditor('auto.view');
    expect(within(dialog).getByLabelText('默认返回字段白名单')).toBeDisabled();
    const save = within(dialog).getByRole('button', { name: i18nText('settings', 'auto.save') });
    expect(save).toBeDisabled();
    fireEvent.click(save);
    expect(api.updateSettingsMcpTool).not.toHaveBeenCalled();
  });

  it('preserves configured defaults when saving from basic', async () => {
    const dialog = await openEditor();
    fireEvent.click(within(dialog).getByRole('button', { name: i18nText('settings', 'auto.save') }));
    await waitFor(() =>
      expect(api.updateSettingsMcpTool).toHaveBeenCalledWith(
        'read_tab',
        expect.objectContaining({
          max_inline_chars: 1200,
          response_fields: ['/title']
        }),
        'csrf-123'
      )
    );
  });

  it('renders both defaults as single-line inputs in basic and saves overrides', async () => {
    const dialog = await openEditor();
    const budget = within(dialog).getByRole('spinbutton', {
      name: '默认返回长度（字符）'
    });
    expect(budget).toHaveValue('1200');
    const fields = within(dialog).getByLabelText('默认返回字段白名单');
    expect(fields).toHaveValue('["/title"]');
    expect(fields.tagName).toBe('INPUT');
    fireEvent.change(budget, { target: { value: '80000' } });
    fireEvent.change(fields, { target: { value: '[]' } });
    fireEvent.click(within(dialog).getByRole('button', { name: i18nText('settings', 'auto.save') }));
    await waitFor(() =>
      expect(api.updateSettingsMcpTool).toHaveBeenCalledWith(
        'read_tab',
        expect.objectContaining({
          max_inline_chars: 80000,
          response_fields: []
        }),
        'csrf-123'
      )
    );
  });

  it('keeps optional defaults blank and rejects malformed JSON Pointer fields', async () => {
    const dialog = await openEditor();
    const budget = within(dialog).getByRole('spinbutton', {
      name: '默认返回长度（字符）'
    });
    const fields = within(dialog).getByLabelText('默认返回字段白名单');
    fireEvent.change(budget, { target: { value: '' } });
    fireEvent.change(fields, { target: { value: '["title"]' } });
    fireEvent.click(within(dialog).getByRole('button', { name: i18nText('settings', 'auto.save') }));
    expect(
      await within(dialog).findByText('请输入有效的 JSON Pointer 字符串数组。')
    ).toBeInTheDocument();
    expect(api.updateSettingsMcpTool).not.toHaveBeenCalled();
    fireEvent.change(fields, { target: { value: '' } });
    fireEvent.click(within(dialog).getByRole('button', { name: i18nText('settings', 'auto.save') }));
    await waitFor(() =>
      expect(api.updateSettingsMcpTool).toHaveBeenCalledWith(
        'read_tab',
        expect.objectContaining({
          max_inline_chars: null,
          response_fields: null
        }),
        'csrf-123'
      )
    );
  });
});
