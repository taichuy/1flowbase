import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App as AntdApp } from 'antd';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import { useAuthStore } from '../../../../../state/auth-store';
import type {
  SettingsRoleApplicationScope,
  SettingsRoleApplicationScopeItem,
  SettingsRoleApplicationScopeKind
} from '../../../api/identity-access/roles';
import { RoleApplicationScopeSection } from '../RoleApplicationScopeSection';

const rolesApi = vi.hoisted(() => ({
  settingsRoleApplicationScopeQueryKey: (roleCode: string, locale?: string) =>
    locale
      ? (['settings', 'roles', roleCode, 'application-scope', locale] as const)
      : (['settings', 'roles', roleCode, 'application-scope'] as const),
  fetchSettingsRoleApplicationScope: vi.fn(),
  replaceSettingsRoleApplicationScope: vi.fn()
}));

vi.mock('../../../api/identity-access/roles', () => rolesApi);

const REGISTERED_KINDS: SettingsRoleApplicationScopeKind[] = [
  {
    kind: 'agent_flow',
    application_type: 'agent_flow',
    workflow_trigger_type: null,
    label: 'Agent 应用'
  },
  {
    kind: 'workflow_extension',
    application_type: 'workflow',
    workflow_trigger_type: 'extension',
    label: '工作流 · 扩展接口'
  },
  {
    kind: 'workflow_schedule',
    application_type: 'workflow',
    workflow_trigger_type: 'schedule',
    label: '工作流 · 定时任务'
  }
];

const WORKSPACE_APPS: SettingsRoleApplicationScopeItem[] = [
  {
    id: 'app-claude',
    kind: 'agent_flow',
    api_enabled: true,
    extension_method: null,
    extension_slug: null,
    name: 'claude',
    description: 'Claude gateway app',
    application_type: 'agent_flow',
    workflow_trigger_type: null
  },
  {
    id: 'app-codex',
    kind: 'agent_flow',
    api_enabled: false,
    extension_method: null,
    extension_slug: null,
    name: 'codex',
    description: 'Codex gateway app',
    application_type: 'agent_flow',
    workflow_trigger_type: null
  },
  {
    id: 'app-ext-invoice',
    kind: 'workflow_extension',
    api_enabled: true,
    extension_method: 'POST',
    extension_slug: 'invoice-sync',
    name: '发票同步 API',
    description: 'Exposed workflow endpoint',
    application_type: 'workflow',
    workflow_trigger_type: 'extension'
  },
  {
    id: 'app-schedule-daily',
    kind: 'workflow_schedule',
    api_enabled: false,
    extension_method: null,
    extension_slug: null,
    name: '每日汇总任务',
    description: 'Daily summary cron',
    application_type: 'workflow',
    workflow_trigger_type: 'schedule'
  }
];

function makeScope(
  overrides?: Partial<SettingsRoleApplicationScope>
): SettingsRoleApplicationScope {
  return {
    role_code: 'gateway_user',
    kinds: REGISTERED_KINDS,
    rules: [
      { kind: 'agent_flow', mode: 'unrestricted', application_ids: [] },
      { kind: 'workflow_extension', mode: 'unrestricted', application_ids: [] },
      { kind: 'workflow_schedule', mode: 'unrestricted', application_ids: [] }
    ],
    applications: WORKSPACE_APPS,
    ...overrides
  };
}

function renderSection(props?: { roleCode?: string; canEdit?: boolean }) {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false }
    }
  });
  return render(
    <QueryClientProvider client={queryClient}>
      <AntdApp>
        <RoleApplicationScopeSection
          roleCode={props?.roleCode ?? 'gateway_user'}
          canEdit={props?.canEdit ?? true}
        />
      </AntdApp>
    </QueryClientProvider>
  );
}

describe('RoleApplicationScopeSection', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAuthStore.setState({ csrfToken: 'csrf-token-1' });
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue(makeScope());
    rolesApi.replaceSettingsRoleApplicationScope.mockImplementation(
      async (role_code, input) =>
        makeScope({
          role_code,
          rules: input.rules
        })
    );
  });

  test('switches registered kinds, configures own_plus_allowlist and allowlist via add modal, and saves per-kind rules', async () => {
    renderSection();

    expect(
      await screen.findByText(/当前类型不限制应用范围/)
    ).toBeInTheDocument();

    const saveButton = screen.getByRole('button', { name: /保存/ });
    expect(saveButton).toBeDisabled();

    // 1. Configure agent_flow as own_plus_allowlist and add claude via modal
    fireEvent.click(screen.getByText('本人 + 白名单'));
    expect(saveButton).toBeEnabled();

    fireEvent.click(screen.getByRole('button', { name: /添加应用/ }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('claude')).toBeInTheDocument();
    expect(within(dialog).getByText('codex')).toBeInTheDocument();
    expect(within(dialog).queryByText('发票同步 API')).not.toBeInTheDocument();

    fireEvent.click(within(dialog).getByText('claude'));
    fireEvent.click(within(dialog).getByRole('button', { name: /添加 \(1\)/ }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Claude gateway app')).toBeInTheDocument();
    expect(screen.getByText('API 已启用')).toBeInTheDocument();

    // 2. Switch to workflow_extension kind, select allowlist mode, add extension app
    fireEvent.click(screen.getByRole('tab', { name: /工作流 · 扩展接口/ }));
    fireEvent.click(screen.getByText('仅白名单'));

    fireEvent.click(screen.getByRole('button', { name: /添加应用/ }));
    const extDialog = await screen.findByRole('dialog');
    expect(within(extDialog).getByText('发票同步 API')).toBeInTheDocument();
    expect(within(extDialog).getByText('POST /api/ex/invoice-sync')).toBeInTheDocument();
    expect(within(extDialog).queryByText('claude')).not.toBeInTheDocument();

    fireEvent.click(within(extDialog).getByText('发票同步 API'));
    fireEvent.click(within(extDialog).getByRole('button', { name: /添加 \(1\)/ }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(screen.getByText('POST /api/ex/invoice-sync')).toBeInTheDocument();

    // 3. Save and verify per-kind rules payload
    fireEvent.click(saveButton);

    await waitFor(() => {
      expect(rolesApi.replaceSettingsRoleApplicationScope).toHaveBeenCalledWith(
        'gateway_user',
        {
          rules: [
            {
              kind: 'agent_flow',
              mode: 'own_plus_allowlist',
              application_ids: ['app-claude']
            },
            {
              kind: 'workflow_extension',
              mode: 'allowlist',
              application_ids: ['app-ext-invoice']
            },
            {
              kind: 'workflow_schedule',
              mode: 'unrestricted',
              application_ids: []
            }
          ]
        },
        'csrf-token-1',
        expect.stringMatching(/^(zh_Hans|en_US)$/)
      );
    });
  });

  test('removes an allowlisted app and keeps fail-closed allowlist mode when saving empty', async () => {
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue(
      makeScope({
        rules: [
          {
            kind: 'agent_flow',
            mode: 'allowlist',
            application_ids: ['app-claude']
          },
          {
            kind: 'workflow_extension',
            mode: 'unrestricted',
            application_ids: []
          },
          {
            kind: 'workflow_schedule',
            mode: 'unrestricted',
            application_ids: []
          }
        ]
      })
    );

    renderSection();

    expect(await screen.findByText('Claude gateway app')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '移除' }));
    expect(
      screen.getByText('当前类型尚未添加任何白名单应用')
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /保存/ }));

    await waitFor(() => {
      expect(rolesApi.replaceSettingsRoleApplicationScope).toHaveBeenCalledWith(
        'gateway_user',
        {
          rules: [
            { kind: 'agent_flow', mode: 'allowlist', application_ids: [] },
            {
              kind: 'workflow_extension',
              mode: 'unrestricted',
              application_ids: []
            },
            {
              kind: 'workflow_schedule',
              mode: 'unrestricted',
              application_ids: []
            }
          ]
        },
        'csrf-token-1',
        expect.stringMatching(/^(zh_Hans|en_US)$/)
      );
    });
  });

  test('disables controls when role is not editable', async () => {
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue(
      makeScope({
        role_code: 'root',
        rules: [
          {
            kind: 'agent_flow',
            mode: 'allowlist',
            application_ids: ['app-claude']
          },
          {
            kind: 'workflow_extension',
            mode: 'unrestricted',
            application_ids: []
          },
          {
            kind: 'workflow_schedule',
            mode: 'unrestricted',
            application_ids: []
          }
        ]
      })
    );

    renderSection({ roleCode: 'root', canEdit: false });

    expect(await screen.findByText('Claude gateway app')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /添加应用/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: '移除' })).toBeDisabled();
    expect(screen.getByRole('button', { name: /保存/ })).toBeDisabled();
  });
});
