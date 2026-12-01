import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App as AntdApp } from 'antd';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import { useAuthStore } from '../../../../../state/auth-store';
import type {
  SettingsRoleApplicationScope,
  SettingsRoleApplicationScopeApplicationsQuery,
  SettingsRoleApplicationScopeItem,
  SettingsRoleApplicationScopeKindNode
} from '../../../api/identity-access/roles';
import { RoleApplicationScopeSection } from '../RoleApplicationScopeSection';

const rolesApi = vi.hoisted(() => ({
  settingsRoleApplicationScopeQueryKey: (roleCode: string, locale?: string) =>
    locale
      ? (['settings', 'roles', roleCode, 'application-scope', locale] as const)
      : (['settings', 'roles', roleCode, 'application-scope'] as const),
  settingsRoleApplicationScopeApplicationsQueryKey: (
    roleCode: string,
    query: SettingsRoleApplicationScopeApplicationsQuery
  ) =>
    [
      'settings',
      'roles',
      roleCode,
      'application-scope',
      'applications',
      query.kind,
      query.q?.trim() ?? '',
      Boolean(query.selected_only),
      query.page ?? 1,
      query.page_size ?? 10
    ] as const,
  fetchSettingsRoleApplicationScope: vi.fn(),
  fetchSettingsRoleApplicationScopeApplications: vi.fn(),
  replaceSettingsRoleApplicationScope: vi.fn()
}));

vi.mock('../../../api/identity-access/roles', () => rolesApi);

const KIND_TREE: SettingsRoleApplicationScopeKindNode[] = [
  {
    key: 'agent_flow',
    kind: 'agent_flow',
    application_type: 'agent_flow',
    workflow_trigger_type: null,
    label: 'Agent 应用',
    children: []
  },
  {
    key: 'agent_logs',
    kind: 'agent_logs',
    application_type: 'agent_logs',
    workflow_trigger_type: null,
    label: 'Agent 日志',
    children: []
  },
  {
    key: 'workflow',
    kind: null,
    application_type: 'workflow',
    workflow_trigger_type: null,
    label: '工作流',
    children: [
      {
        key: 'workflow_extension',
        kind: 'workflow_extension',
        application_type: 'workflow',
        workflow_trigger_type: 'extension',
        label: 'API 扩展',
        children: []
      },
      {
        key: 'workflow_event',
        kind: 'workflow_event',
        application_type: 'workflow',
        workflow_trigger_type: 'event',
        label: '事件',
        children: []
      },
      {
        key: 'workflow_schedule',
        kind: 'workflow_schedule',
        application_type: 'workflow',
        workflow_trigger_type: 'schedule',
        label: '定时任务',
        children: []
      }
    ]
  }
];

const AGENT_FLOW_PAGE_1: SettingsRoleApplicationScopeItem[] = [
  {
    id: 'app-claude',
    kind: 'agent_flow',
    api_enabled: true,
    extension_method: null,
    extension_slug: null,
    name: 'claude',
    description: 'Claude gateway app',
    application_type: 'agent_flow',
    workflow_trigger_type: null,
    updated_at: '2026-12-01T10:30:00Z',
    selected: false
  }
];

const AGENT_FLOW_PAGE_2: SettingsRoleApplicationScopeItem[] = [
  {
    id: 'app-codex',
    kind: 'agent_flow',
    api_enabled: false,
    extension_method: null,
    extension_slug: null,
    name: 'codex',
    description: 'Codex gateway app',
    application_type: 'agent_flow',
    workflow_trigger_type: null,
    updated_at: '2026-11-30T08:15:00Z',
    selected: false
  }
];

const EXTENSION_PAGE_1: SettingsRoleApplicationScopeItem[] = [
  {
    id: 'app-ext-invoice',
    kind: 'workflow_extension',
    api_enabled: true,
    extension_method: 'POST',
    extension_slug: 'invoice-sync',
    name: '发票同步 API',
    description: 'Exposed workflow endpoint',
    application_type: 'workflow',
    workflow_trigger_type: 'extension',
    updated_at: '2026-12-01T12:00:00Z',
    selected: false
  }
];

function makeScope(
  overrides?: Partial<SettingsRoleApplicationScope>
): SettingsRoleApplicationScope {
  return {
    role_code: 'gateway_user',
    kind_tree: KIND_TREE,
    rules: [
      { kind: 'agent_flow', mode: 'unrestricted', application_ids: [] },
      { kind: 'agent_logs', mode: 'unrestricted', application_ids: [] },
      { kind: 'workflow_extension', mode: 'unrestricted', application_ids: [] },
      { kind: 'workflow_event', mode: 'unrestricted', application_ids: [] },
      { kind: 'workflow_schedule', mode: 'unrestricted', application_ids: [] }
    ],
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
    rolesApi.fetchSettingsRoleApplicationScopeApplications.mockImplementation(
      async (roleCode, query: SettingsRoleApplicationScopeApplicationsQuery) => {
        if (query.kind === 'agent_flow') {
          if ((query.page ?? 1) === 1) {
            return {
              role_code: roleCode,
              kind: 'agent_flow',
              page: 1,
              page_size: query.page_size ?? 10,
              has_more: true,
              items: AGENT_FLOW_PAGE_1
            };
          }
          return {
            role_code: roleCode,
            kind: 'agent_flow',
            page: 2,
            page_size: query.page_size ?? 10,
            has_more: false,
            items: AGENT_FLOW_PAGE_2
          };
        }
        if (query.kind === 'workflow_extension') {
          return {
            role_code: roleCode,
            kind: 'workflow_extension',
            page: query.page ?? 1,
            page_size: query.page_size ?? 10,
            has_more: false,
            items: EXTENSION_PAGE_1
          };
        }
        return {
          role_code: roleCode,
          kind: query.kind,
          page: query.page ?? 1,
          page_size: query.page_size ?? 10,
          has_more: false,
          items: []
        };
      }
    );
    rolesApi.replaceSettingsRoleApplicationScope.mockImplementation(
      async (role_code, input) =>
        makeScope({
          role_code,
          rules: input.rules
        })
    );
  });

  test('renders registered kind tree without total count, pages selections across pages, and saves per-kind rules', async () => {
    renderSection();

    expect(
      await screen.findByText(/当前类型不限制应用范围/)
    ).toBeInTheDocument();
    expect(screen.getByText('工作流')).toBeInTheDocument();
    expect(screen.getByText('API 扩展')).toBeInTheDocument();
    expect(screen.getByText('事件')).toBeInTheDocument();
    expect(screen.getByText('定时任务')).toBeInTheDocument();
    expect(screen.queryByText(/共 \d+ 个应用/)).not.toBeInTheDocument();

    expect(
      rolesApi.fetchSettingsRoleApplicationScopeApplications
    ).not.toHaveBeenCalled();

    const saveButton = screen.getByRole('button', { name: /保存/ });
    expect(saveButton).toBeDisabled();

    fireEvent.click(screen.getByText('本人 + 白名单'));
    expect(await screen.findByText('Claude gateway app')).toBeInTheDocument();
    expect(screen.getByText('API 已启用')).toBeInTheDocument();

    const page1Checkboxes = screen.getAllByRole('checkbox');
    fireEvent.click(page1Checkboxes[1]);
    expect(screen.getByText('已选 1 项')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '下一页' }));
    expect(await screen.findByText('Codex gateway app')).toBeInTheDocument();
    const page2Checkboxes = screen.getAllByRole('checkbox');
    fireEvent.click(page2Checkboxes[1]);
    expect(screen.getByText('已选 2 项')).toBeInTheDocument();

    fireEvent.click(screen.getByText('API 扩展'));
    fireEvent.click(screen.getByText('仅白名单'));
    expect(
      await screen.findByText('POST /api/ex/invoice-sync')
    ).toBeInTheDocument();
    expect(screen.getByText('工作流 /')).toBeInTheDocument();

    const extCheckboxes = screen.getAllByRole('checkbox');
    fireEvent.click(extCheckboxes[1]);

    fireEvent.click(saveButton);

    await waitFor(() => {
      expect(rolesApi.replaceSettingsRoleApplicationScope).toHaveBeenCalledWith(
        'gateway_user',
        {
          rules: [
            {
              kind: 'agent_flow',
              mode: 'own_plus_allowlist',
              application_ids: ['app-claude', 'app-codex']
            },
            {
              kind: 'agent_logs',
              mode: 'unrestricted',
              application_ids: []
            },
            {
              kind: 'workflow_extension',
              mode: 'allowlist',
              application_ids: ['app-ext-invoice']
            },
            {
              kind: 'workflow_event',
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

  test('passes search q and selected_only filter parameters to backend pagination query', async () => {
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue(
      makeScope({
        rules: [
          {
            kind: 'agent_flow',
            mode: 'allowlist',
            application_ids: ['app-claude']
          },
          { kind: 'agent_logs', mode: 'unrestricted', application_ids: [] },
          {
            kind: 'workflow_extension',
            mode: 'unrestricted',
            application_ids: []
          },
          { kind: 'workflow_event', mode: 'unrestricted', application_ids: [] },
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

    const searchInput = screen.getByPlaceholderText(
      '搜索应用名称、描述或扩展路径...'
    );
    fireEvent.change(searchInput, { target: { value: 'claude' } });
    fireEvent.keyDown(searchInput, { key: 'Enter', code: 'Enter' });

    await waitFor(() => {
      expect(
        rolesApi.fetchSettingsRoleApplicationScopeApplications
      ).toHaveBeenCalledWith('gateway_user', {
        kind: 'agent_flow',
        q: 'claude',
        selected_only: false,
        page: 1,
        page_size: 10
      });
    });

    fireEvent.click(screen.getByText('仅看已选'));

    await waitFor(() => {
      expect(
        rolesApi.fetchSettingsRoleApplicationScopeApplications
      ).toHaveBeenCalledWith('gateway_user', {
        kind: 'agent_flow',
        q: 'claude',
        selected_only: true,
        page: 1,
        page_size: 10
      });
    });
  });

  test('disables selection checkboxes and save when role is not editable', async () => {
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue(
      makeScope({
        role_code: 'root',
        rules: [
          {
            kind: 'agent_flow',
            mode: 'allowlist',
            application_ids: ['app-claude']
          },
          { kind: 'agent_logs', mode: 'unrestricted', application_ids: [] },
          {
            kind: 'workflow_extension',
            mode: 'unrestricted',
            application_ids: []
          },
          { kind: 'workflow_event', mode: 'unrestricted', application_ids: [] },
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
    const checkboxes = screen.getAllByRole('checkbox');
    expect(checkboxes[1]).toBeDisabled();
    expect(screen.getByRole('button', { name: /保存/ })).toBeDisabled();
  });
});
