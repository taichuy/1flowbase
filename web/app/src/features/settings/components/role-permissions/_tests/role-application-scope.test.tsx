import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App as AntdApp } from 'antd';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import { useAuthStore } from '../../../../../state/auth-store';
import { RoleApplicationScopeSection } from '../RoleApplicationScopeSection';

const rolesApi = vi.hoisted(() => ({
  settingsRoleApplicationScopeQueryKey: (roleCode: string) =>
    ['settings', 'roles', roleCode, 'application-scope'] as const,
  fetchSettingsRoleApplicationScope: vi.fn(),
  replaceSettingsRoleApplicationScope: vi.fn()
}));

vi.mock('../../../api/identity-access/roles', () => rolesApi);

const WORKSPACE_APPS = [
  {
    id: 'app-claude',
    name: 'claude',
    description: 'Claude gateway app',
    application_type: 'agent_flow' as const,
    workflow_trigger_type: null
  },
  {
    id: 'app-codex',
    name: 'codex',
    description: 'Codex gateway app',
    application_type: 'agent_flow' as const,
    workflow_trigger_type: null
  }
];

function renderSection(props?: {
  roleCode?: string;
  canEdit?: boolean;
}) {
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
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue({
      role_code: 'gateway_user',
      mode: 'unrestricted',
      application_ids: [],
      applications: WORKSPACE_APPS
    });
    rolesApi.replaceSettingsRoleApplicationScope.mockImplementation(
      async (role_code, input) => ({
        role_code,
        mode: input.mode,
        application_ids: input.application_ids,
        applications: WORKSPACE_APPS
      })
    );
  });

  test('switches from unrestricted to allowlist, adds an app, and saves', async () => {
    renderSection();

    expect(
      await screen.findByText(/当前不限制应用范围/)
    ).toBeInTheDocument();

    const saveButton = screen.getByRole('button', { name: /保存/ });
    expect(saveButton).toBeDisabled();

    fireEvent.click(screen.getByText('仅限指定应用'));
    expect(saveButton).toBeEnabled();

    const selectInput = screen.getByRole('combobox');
    fireEvent.mouseDown(selectInput);
    fireEvent.click(await screen.findByTitle('claude'));

    expect(screen.getByText('Claude gateway app')).toBeInTheDocument();

    fireEvent.click(saveButton);

    await waitFor(() => {
      expect(rolesApi.replaceSettingsRoleApplicationScope).toHaveBeenCalledWith(
        'gateway_user',
        {
          mode: 'allowlist',
          application_ids: ['app-claude']
        },
        'csrf-token-1'
      );
    });
  });

  test('removes an allowlisted app and keeps fail-closed allowlist mode when saving empty', async () => {
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue({
      role_code: 'gateway_user',
      mode: 'allowlist',
      application_ids: ['app-claude'],
      applications: WORKSPACE_APPS
    });

    renderSection();

    expect(await screen.findByText('Claude gateway app')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '移除' }));
    expect(screen.getByText('尚未选择任何应用')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /保存/ }));

    await waitFor(() => {
      expect(rolesApi.replaceSettingsRoleApplicationScope).toHaveBeenCalledWith(
        'gateway_user',
        {
          mode: 'allowlist',
          application_ids: []
        },
        'csrf-token-1'
      );
    });
  });

  test('disables controls when role is not editable', async () => {
    rolesApi.fetchSettingsRoleApplicationScope.mockResolvedValue({
      role_code: 'root',
      mode: 'allowlist',
      application_ids: ['app-claude'],
      applications: WORKSPACE_APPS
    });

    renderSection({ roleCode: 'root', canEdit: false });

    expect(await screen.findByText('Claude gateway app')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '移除' })).toBeDisabled();
    expect(screen.getByRole('button', { name: /保存/ })).toBeDisabled();
  });
});
