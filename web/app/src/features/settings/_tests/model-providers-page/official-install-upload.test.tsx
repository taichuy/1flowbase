import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { modelProviderManagerOperations } from './operation-permission-fixture';
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { QueryObserver, type QueryClient } from '@tanstack/react-query';
import { Grid } from 'antd';
import { beforeAll, vi } from 'vitest';
import {
  modelProviderCatalogEntries,
  primaryContractProviderModels
} from '../../../../test/model-provider-contract-fixtures';

const membersApi = vi.hoisted(() => ({
  settingsMembersQueryKey: ['settings', 'members'],
  fetchSettingsMembers: vi.fn(),
  createSettingsMember: vi.fn(),
  disableSettingsMember: vi.fn(),
  enableSettingsMember: vi.fn(),
  deleteSettingsMember: vi.fn(),
  resetSettingsMemberPassword: vi.fn(),
  replaceSettingsMemberRoles: vi.fn()
}));

const rolesApi = vi.hoisted(() => ({
  settingsRolesQueryKey: ['settings', 'roles'],
  settingsRolePermissionsQueryKey: vi.fn((roleCode: string) => [
    'settings',
    'roles',
    roleCode,
    'permissions'
  ]),
  fetchSettingsRoles: vi.fn(),
  createSettingsRole: vi.fn(),
  updateSettingsRole: vi.fn(),
  deleteSettingsRole: vi.fn(),
  fetchSettingsRolePermissions: vi.fn(),
  replaceSettingsRolePermissions: vi.fn()
}));

const permissionsApi = vi.hoisted(() => ({
  settingsPermissionsQueryKey: ['settings', 'permissions'],
  fetchSettingsPermissions: vi.fn()
}));

const docsApi = vi.hoisted(() => ({
  settingsApiDocsCatalogQueryKey: ['settings', 'docs', 'catalog'],
  settingsApiDocsCategoryOperationsQueryKey: vi.fn((categoryId: string) => [
    'settings',
    'docs',
    'category',
    categoryId,
    'operations'
  ]),
  settingsApiDocsOperationSpecQueryKey: vi.fn((operationId: string) => [
    'settings',
    'docs',
    'operation',
    operationId,
    'openapi'
  ]),
  fetchSettingsApiDocsCatalog: vi.fn(),
  fetchSettingsApiDocsCategoryOperations: vi.fn(),
  fetchSettingsApiDocsOperationSpec: vi.fn()
}));

const modelProvidersApi = vi.hoisted(() => ({
  settingsModelProviderCatalogQueryKey: [
    'settings',
    'model-providers',
    'catalog'
  ],
  settingsModelProviderInstancesQueryKey: [
    'settings',
    'model-providers',
    'instances'
  ],
  settingsModelProviderOptionsQueryKey: [
    'settings',
    'model-providers',
    'options'
  ],
  settingsModelProviderModelsQueryKey: vi.fn((instanceId: string) => [
    'settings',
    'model-providers',
    'models',
    instanceId
  ]),
  fetchSettingsModelProviderCatalog: vi.fn(),
  fetchSettingsModelProviderInstances: vi.fn(),
  fetchSettingsModelProviderOptions: vi.fn(),
  fetchSettingsModelProviderMainInstance: vi.fn(),
  fetchSettingsModelProviderModels: vi.fn(),
  previewSettingsModelProviderModels: vi.fn(),
  createSettingsModelProviderInstance: vi.fn(),
  updateSettingsModelProviderInstance: vi.fn(),
  updateSettingsModelProviderMainInstance: vi.fn(),
  revealSettingsModelProviderSecret: vi.fn(),
  validateSettingsModelProviderInstance: vi.fn(),
  refreshSettingsModelProviderModels: vi.fn(),
  deleteSettingsModelProviderInstance: vi.fn()
}));

const pluginsApi = vi.hoisted(() => ({
  settingsOfficialPluginsQueryKey: ['settings', 'plugins', 'official-catalog'],
  settingsPluginFamiliesQueryKey: ['settings', 'plugins', 'families'],
  fetchSettingsPluginFamilies: vi.fn(),
  fetchSettingsOfficialPluginCatalog: vi.fn(),
  installSettingsOfficialPlugin: vi.fn(),
  uploadSettingsPluginPackage: vi.fn(),
  upgradeSettingsPluginFamilyLatest: vi.fn(),
  switchSettingsPluginFamilyVersion: vi.fn(),
  deleteSettingsPluginFamily: vi.fn(),
  installSettingsPluginCurrentNodeArtifact: vi.fn(),
  refreshSettingsPluginCurrentNodeArtifact: vi.fn(),
  fetchSettingsPluginTask: vi.fn()
}));

const systemRuntimeApi = vi.hoisted(() => ({
  settingsSystemRuntimeQueryKey: ['settings', 'system-runtime'],
  fetchSettingsSystemRuntimeProfile: vi.fn()
}));

const fileManagementApi = vi.hoisted(() => ({
  settingsFileStoragesQueryKey: ['settings', 'files', 'storages'],
  settingsFileTablesQueryKey: ['settings', 'files', 'tables'],
  fetchSettingsFileStorages: vi.fn(),
  createSettingsFileStorage: vi.fn(),
  fetchSettingsFileTables: vi.fn(),
  createSettingsFileTable: vi.fn(),
  updateSettingsFileTableBinding: vi.fn()
}));

const consoleNavigationApi = vi.hoisted(() => ({
  settingsConsoleNavigationQueryKey: ['settings', 'console-navigation'],
  fetchSettingsConsoleNavigation: vi.fn()
}));

vi.mock('../../api/identity-access/members', () => membersApi);
vi.mock('../../api/identity-access/roles', () => rolesApi);
vi.mock('../../api/identity-access/permissions', () => permissionsApi);
vi.mock('../../api/api-docs', () => docsApi);
vi.mock('../../api/model-providers', () => modelProvidersApi);
vi.mock('../../api/extensions/plugins', () => pluginsApi);
vi.mock('../../api/system-runtime', () => systemRuntimeApi);
vi.mock('../../api/file-management', () => fileManagementApi);
vi.mock('../../api/console-navigation', () => consoleNavigationApi);
vi.mock('@scalar/api-reference-react', () => ({
  ApiReferenceReact: () => <div data-testid="settings-page-scalar">Scalar</div>
}));

import { AppProviders } from '../../../../app/AppProviders';
import { createApplicationQueryClient } from '../../../../app/bootstrap/authenticated-navigation';
import { AppRouterProvider } from '../../../../app/router';
import { frontstageBlockCatalogQueryKey } from '../../../frontstage/api/block-catalog';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import {
  buildMainInstanceSettings,
  buildSettingsModelProviderInstances,
  buildSettingsModelProviderOptions
} from '../model-provider-test-fixtures';
// Transform the real lazy route owners before behavior assertions begin.
beforeAll(async () => {
  await Promise.all([
    import('../../../../app-shell/AppShellFrame'),
    import('../../pages/SettingsPage'),
    import('../../pages/settings-page/ModelProviderSettingsTabs')
  ]);
});

const useBreakpointSpy = vi.spyOn(Grid, 'useBreakpoint');

function authenticateWithPermissions(
  permissions: string[],
  effectiveDisplayRole: 'member' | 'root' = 'member'
) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: {
      id: 'user-1',
      account: effectiveDisplayRole,
      effective_display_role: effectiveDisplayRole,
      current_workspace_id: 'workspace-1'
    },
    me: {
      id: 'user-1',
      account: effectiveDisplayRole,
      email: `${effectiveDisplayRole}@example.com`,
      phone: null,
      nickname: effectiveDisplayRole,
      name: effectiveDisplayRole,
      avatar_url: null,
      introduction: '',
      effective_display_role: effectiveDisplayRole,
      policy_fingerprint: 'fixture-policy'
    }
  });
  seedAccessFixture(permissions);
}

function authenticateAsModelProviderManager() {
  authenticateWithPermissions(modelProviderManagerOperations);
}

function renderApp(pathname: string, queryClient?: QueryClient) {
  window.history.pushState({}, '', pathname);

  return render(
    <AppProviders queryClient={queryClient}>
      <AppRouterProvider />
    </AppProviders>
  );
}

describe('ModelProvidersPage - official install and upload', () => {
  beforeEach(() => {
    consoleNavigationApi.fetchSettingsConsoleNavigation.mockResolvedValue({
      route_definitions: [
        {
          route_id: 'settings.model-providers',
          surface_key: 'model-providers',
          path: '/settings/model-providers',
          surface_kind: 'system'
        }
      ],
      navigation_items: [
        {
          item_id: 'model-providers',
          route_id: 'settings.model-providers',
          parent_item_id: 'settings',
          label_key: 'auto.model_provider',
          navigation_slot: 'settings',
          order: 1
        }
      ],
      permission_bindings: []
    });
    resetAuthStore();
    useBreakpointSpy.mockReturnValue({
      xs: true,
      sm: true,
      md: true,
      lg: true,
      xl: false,
      xxl: false
    });
    membersApi.fetchSettingsMembers.mockResolvedValue([]);
    rolesApi.fetchSettingsRoles.mockResolvedValue([]);
    rolesApi.fetchSettingsRolePermissions.mockResolvedValue({
      role_code: 'member',
      permission_codes: []
    });
    permissionsApi.fetchSettingsPermissions.mockResolvedValue([]);
    docsApi.fetchSettingsApiDocsCatalog.mockResolvedValue({
      title: '1flowbase API',
      version: '0.1.0',
      categories: []
    });
    docsApi.fetchSettingsApiDocsCategoryOperations.mockResolvedValue({
      id: 'console',
      label: '控制面',
      operations: []
    });
    docsApi.fetchSettingsApiDocsOperationSpec.mockResolvedValue({
      openapi: '3.1.0',
      info: { title: '1flowbase API', version: '0.1.0' },
      paths: {},
      components: {}
    });
    modelProvidersApi.fetchSettingsModelProviderCatalog.mockResolvedValue(
      modelProviderCatalogEntries
    );
    modelProvidersApi.fetchSettingsModelProviderInstances.mockResolvedValue(
      buildSettingsModelProviderInstances()
    );
    modelProvidersApi.fetchSettingsModelProviderOptions.mockResolvedValue(
      buildSettingsModelProviderOptions()
    );
    modelProvidersApi.fetchSettingsModelProviderMainInstance.mockResolvedValue(
      buildMainInstanceSettings()
    );
    modelProvidersApi.updateSettingsModelProviderMainInstance.mockResolvedValue(
      buildMainInstanceSettings(false)
    );
    modelProvidersApi.previewSettingsModelProviderModels.mockResolvedValue({
      models: [
        {
          model_id: 'gpt-4o-mini',
          display_name: 'gpt-4o-mini',
          source: 'dynamic',
          supports_streaming: true,
          supports_tool_call: true,
          supports_multimodal: false,
          context_window: null,
          max_output_tokens: null,
          parameter_form: null,
          provider_metadata: {}
        }
      ],
      preview_token: 'preview-1',
      expires_at: '2026-04-22T12:00:00Z'
    });
    modelProvidersApi.fetchSettingsModelProviderModels.mockResolvedValue({
      provider_instance_id: 'provider-1',
      refresh_status: 'ready',
      source: 'hybrid',
      last_error_message: null,
      refreshed_at: '2026-04-18T10:01:00Z',
      models: primaryContractProviderModels
    });
    modelProvidersApi.revealSettingsModelProviderSecret.mockResolvedValue({
      key: 'api_key',
      value: 'super-secret'
    });
    pluginsApi.fetchSettingsPluginFamilies.mockResolvedValue([
      {
        provider_code: 'openai_compatible',
        display_name: 'OpenAI Compatible',
        protocol: 'openai_compatible',
        help_url: 'https://platform.openai.com/docs/api-reference',
        default_base_url: 'https://api.openai.com/v1',
        model_discovery_mode: 'hybrid',
        current_installation_id: 'installation-1',
        current_version: '0.1.0',
        installation_status: 'assigned',
        current_local_artifact: {
          node_id: 'test-node',
          installation_id: 'installation-1',
          local_version: '0.1.0',
          local_checksum: null,
          installed_path: '/tmp/plugins/openai_compatible/0.1.0',
          artifact_status: 'ready',
          runtime_status: 'inactive',
          checked_at: '2026-04-18T10:00:00Z',
          last_error: null
        },
        latest_version: '0.2.0',
        has_update: true,
        installed_versions: [
          {
            installation_id: 'installation-2',
            plugin_version: '0.2.0',
            source_kind: 'official_registry',
            trust_level: 'verified_official',
            created_at: '2026-04-19T09:00:00Z',
            is_current: false
          },
          {
            installation_id: 'installation-1',
            plugin_version: '0.1.0',
            source_kind: 'official_registry',
            trust_level: 'verified_official',
            created_at: '2026-04-18T09:00:00Z',
            is_current: true
          }
        ]
      }
    ]);
    pluginsApi.fetchSettingsOfficialPluginCatalog.mockResolvedValue({
      locale_meta: { resolved_locale: 'zh_Hans', fallback_locale: 'en_US' },
      page: { limit: 20, next_cursor: null },
      entries: []
    });
    pluginsApi.installSettingsOfficialPlugin.mockResolvedValue({
      installation: {
        id: 'installation-1',
        provider_code: 'openai_compatible',
        plugin_id: 'openai_compatible@0.1.0',
        plugin_version: '0.1.0',
        contract_version: '1flowbase.provider/v1',
        protocol: 'openai_compatible',
        display_name: 'OpenAI Compatible',
        source_kind: 'official_registry',
        trust_level: 'verified_official',
        verification_status: 'valid',
        enabled: true,
        install_path: '/tmp/openai-compatible',
        checksum: 'sha256:abc123',
        signature_status: 'unsigned',
        signature_algorithm: null,
        signing_key_id: null,
        metadata_json: {},
        created_at: '2026-04-18T21:00:00Z',
        updated_at: '2026-04-18T21:00:00Z'
      },
      task: {
        id: 'task-1',
        installation_id: 'installation-1',
        workspace_id: 'workspace-1',
        provider_code: 'openai_compatible',
        task_kind: 'assign',
        status: 'success',
        status_message: 'assigned',
        detail_json: {},
        created_at: '2026-04-18T21:00:00Z',
        updated_at: '2026-04-18T21:00:00Z',
        finished_at: '2026-04-18T21:00:00Z'
      }
    });
    pluginsApi.upgradeSettingsPluginFamilyLatest.mockResolvedValue({
      id: 'task-upgrade',
      installation_id: 'installation-2',
      workspace_id: 'workspace-1',
      provider_code: 'openai_compatible',
      task_kind: 'switch_version',
      status: 'success',
      status_message: 'switched',
      detail_json: {
        previous_installation_id: 'installation-1',
        previous_version: '0.1.0',
        target_installation_id: 'installation-2',
        target_version: '0.2.0',
        migrated_instance_count: 2
      },
      created_at: '2026-04-19T10:00:00Z',
      updated_at: '2026-04-19T10:00:00Z',
      finished_at: '2026-04-19T10:00:00Z'
    });
    pluginsApi.switchSettingsPluginFamilyVersion.mockResolvedValue({
      id: 'task-switch',
      installation_id: 'installation-1',
      workspace_id: 'workspace-1',
      provider_code: 'openai_compatible',
      task_kind: 'switch_version',
      status: 'success',
      status_message: 'switched',
      detail_json: {
        previous_installation_id: 'installation-2',
        previous_version: '0.2.0',
        target_installation_id: 'installation-1',
        target_version: '0.1.0',
        migrated_instance_count: 2
      },
      created_at: '2026-04-19T10:05:00Z',
      updated_at: '2026-04-19T10:05:00Z',
      finished_at: '2026-04-19T10:05:00Z'
    });
    pluginsApi.deleteSettingsPluginFamily.mockResolvedValue({
      id: 'task-delete',
      installation_id: 'installation-1',
      workspace_id: 'workspace-1',
      provider_code: 'openai_compatible',
      task_kind: 'uninstall',
      status: 'success',
      status_message: 'deleted',
      detail_json: {
        deleted_instance_count: 2,
        deleted_installation_count: 1
      },
      created_at: '2026-04-19T10:10:00Z',
      updated_at: '2026-04-19T10:10:00Z',
      finished_at: '2026-04-19T10:10:00Z'
    });
    pluginsApi.fetchSettingsPluginTask.mockResolvedValue({
      id: 'task-1',
      installation_id: 'installation-1',
      workspace_id: 'workspace-1',
      provider_code: 'openai_compatible',
      task_kind: 'assign',
      status: 'success',
      status_message: 'assigned',
      detail_json: {},
      created_at: '2026-04-18T21:00:00Z',
      updated_at: '2026-04-18T21:00:00Z',
      finished_at: '2026-04-18T21:00:00Z'
    });
    systemRuntimeApi.fetchSettingsSystemRuntimeProfile.mockResolvedValue({
      topology: { relationship: 'same_host' },
      hosts: []
    });
    fileManagementApi.fetchSettingsFileStorages.mockResolvedValue([]);
    fileManagementApi.fetchSettingsFileTables.mockResolvedValue([]);
  });

  test('renders official install cards beneath the installed provider area', async () => {
    authenticateAsModelProviderManager();
    pluginsApi.fetchSettingsPluginFamilies.mockResolvedValue([]);
    pluginsApi.fetchSettingsOfficialPluginCatalog.mockResolvedValue({
      source_kind: 'official_registry',
      source_label: '官方源',
      registry_url: 'https://official.example.com/official-registry.json',
      entries: [
        {
          plugin_id: '1flowbase.openai_compatible',
          provider_code: 'openai_compatible',
          display_name: 'OpenAI Compatible',
          description:
            '面向 OpenAI 兼容 Chat Completions API 的 provider 插件。',
          latest_version: '0.1.0',
          protocol: 'openai_compatible',
          help_url:
            'https://github.com/taichuy/1flowbase-official-plugins/tree/main/models/openai_compatible',
          model_discovery_mode: 'hybrid',
          install_status: 'not_installed'
        }
      ]
    });

    renderApp('/settings/model-providers');

    await waitFor(
      () => {
        expect(
          pluginsApi.fetchSettingsOfficialPluginCatalog
        ).toHaveBeenCalled();
      },
      { timeout: 10_000 }
    );
    expect(
      (
        await screen.findAllByRole(
          'heading',
          { name: '模型供应商' },
          { timeout: 10000 }
        )
      ).length
    ).toBeGreaterThan(0);
    expect(
      await screen.findByRole(
        'button',
        { name: '安装到当前 workspace' },
        { timeout: 10000 }
      )
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        '面向 OpenAI 兼容 Chat Completions API 的 provider 插件。'
      )
    ).toBeInTheDocument();
    expect(
      screen.queryByText('协议：openai_compatible')
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText('预置模型与运行时发现合并显示')
    ).not.toBeInTheDocument();
    expect(screen.queryByText('来源：官方源')).not.toBeInTheDocument();
    expect(
      screen.queryByText('1flowbase.openai_compatible')
    ).not.toBeInTheDocument();
  });

  test('deduplicates official install cards for the same provider and keeps only one latest entry', async () => {
    authenticateAsModelProviderManager();
    pluginsApi.fetchSettingsPluginFamilies.mockResolvedValue([]);
    pluginsApi.fetchSettingsOfficialPluginCatalog.mockResolvedValue({
      source_kind: 'official_registry',
      source_label: '官方源',
      registry_url: 'https://official.example.com/official-registry.json',
      entries: [
        {
          plugin_id: '1flowbase.openai_compatible@0.1.0',
          provider_code: 'openai_compatible',
          display_name: 'OpenAI Compatible',
          latest_version: '0.1.0',
          protocol: 'openai_compatible',
          help_url: 'https://example.com/openai-010',
          model_discovery_mode: 'hybrid',
          install_status: 'installed'
        },
        {
          plugin_id: '1flowbase.openai_compatible@0.2.0',
          provider_code: 'openai_compatible',
          display_name: 'OpenAI Compatible',
          latest_version: '0.2.0',
          protocol: 'openai_compatible',
          help_url: 'https://example.com/openai-020',
          model_discovery_mode: 'hybrid',
          install_status: 'not_installed'
        }
      ]
    });

    renderApp('/settings/model-providers');

    await waitFor(() => {
      expect(pluginsApi.fetchSettingsOfficialPluginCatalog).toHaveBeenCalled();
    });

    expect(await screen.findByText('0.2.0')).toBeInTheDocument();
    expect(screen.getByText('latest')).toBeInTheDocument();
    expect(screen.getByText('hybrid')).toBeInTheDocument();
    expect(screen.queryByText('0.1.0')).not.toBeInTheDocument();
  });

  test('refreshes the intended caches only after the official install poll succeeds', async () => {
    authenticateAsModelProviderManager();
    pluginsApi.fetchSettingsPluginFamilies.mockResolvedValue([]);
    pluginsApi.fetchSettingsOfficialPluginCatalog.mockResolvedValue({
      source_kind: 'official_registry',
      source_label: '官方源',
      registry_url: 'https://official.example.com/official-registry.json',
      entries: [
        {
          plugin_id: '1flowbase.openai_compatible',
          provider_code: 'openai_compatible',
          display_name: 'OpenAI Compatible',
          latest_version: '0.1.0',
          protocol: 'openai_compatible',
          help_url:
            'https://github.com/taichuy/1flowbase-official-plugins/tree/main/models/openai_compatible',
          model_discovery_mode: 'hybrid',
          install_status: 'not_installed'
        }
      ]
    });
    pluginsApi.installSettingsOfficialPlugin.mockResolvedValue({
      installation: {
        id: 'installation-1',
        provider_code: 'openai_compatible',
        plugin_id: 'openai_compatible@0.1.0',
        plugin_version: '0.1.0',
        contract_version: '1flowbase.provider/v1',
        protocol: 'openai_compatible',
        display_name: 'OpenAI Compatible',
        source_kind: 'official_registry',
        trust_level: 'verified_official',
        verification_status: 'valid',
        enabled: true,
        install_path: '/tmp/openai-compatible',
        checksum: 'sha256:abc123',
        signature_status: 'unsigned',
        signature_algorithm: null,
        signing_key_id: null,
        metadata_json: {},
        created_at: '2026-04-18T21:00:00Z',
        updated_at: '2026-04-18T21:00:00Z'
      },
      task: {
        id: 'task-1',
        installation_id: 'installation-1',
        workspace_id: 'workspace-1',
        provider_code: 'openai_compatible',
        task_kind: 'assign',
        status: 'running',
        status_message: null,
        detail_json: {},
        created_at: '2026-04-18T21:00:00Z',
        updated_at: '2026-04-18T21:00:00Z',
        finished_at: null
      }
    });
    const runningTask = {
      id: 'task-1',
      installation_id: 'installation-1',
      workspace_id: 'workspace-1',
      provider_code: 'openai_compatible',
      task_kind: 'assign',
      status: 'running',
      status_message: null,
      detail_json: {},
      created_at: '2026-04-18T21:00:00Z',
      updated_at: '2026-04-18T21:00:00Z',
      finished_at: null
    };
    const successfulTask = {
      ...runningTask,
      status: 'success',
      status_message: 'assigned',
      updated_at: '2026-04-18T21:00:01Z',
      finished_at: '2026-04-18T21:00:01Z'
    };
    let finishPoll!: (task: typeof successfulTask) => void;
    const terminalPoll = new Promise<typeof successfulTask>((resolve) => {
      finishPoll = resolve;
    });
    pluginsApi.fetchSettingsPluginTask
      .mockResolvedValueOnce(runningTask)
      .mockReturnValueOnce(terminalPoll);

    const queryClient = createApplicationQueryClient();
    renderApp('/settings/model-providers', queryClient);
    await waitFor(() => {
      expect(pluginsApi.fetchSettingsOfficialPluginCatalog).toHaveBeenCalled();
    });

    fireEvent.click(
      await screen.findByRole(
        'button',
        { name: '安装到当前 workspace' },
        { timeout: 10000 }
      )
    );

    const installButtons = await screen.findAllByRole(
      'button',
      { name: '安装到当前 workspace' },
      { timeout: 10000 }
    );
    const activeProviderFamilies = [
      modelProvidersApi.settingsModelProviderCatalogQueryKey,
      modelProvidersApi.settingsModelProviderInstancesQueryKey,
      modelProvidersApi.settingsModelProviderOptionsQueryKey,
      pluginsApi.settingsPluginFamiliesQueryKey,
      pluginsApi.settingsOfficialPluginsQueryKey
    ];
    // Inactive descendants retain their invalidation state after active queries refetch.
    const providerCacheKeys = [
      ...activeProviderFamilies.map((family) => [
        ...family,
        'inactive-install-cache-probe'
      ]),
      ['settings', 'model-providers', 'main-instance', 'openai_compatible'],
      ['settings', 'model-providers', 'models', 'provider-1']
    ];
    const scope = { workspaceId: 'workspace-1', actorId: 'user-1' };
    const activeBlockKey = frontstageBlockCatalogQueryKey({
      ...scope,
      permissionFingerprint: 'active-policy'
    });
    const inactiveBlockKey = frontstageBlockCatalogQueryKey({
      ...scope,
      permissionFingerprint: 'inactive-policy'
    });
    const unrelatedKeys = [
      ['settings', 'model-providers', 'unrelated'],
      ['settings', 'plugins', 'unrelated'],
      ['frontstage', 'unrelated']
    ];
    for (const key of [...providerCacheKeys, ...unrelatedKeys]) {
      queryClient.setQueryData(key, 'cached');
    }
    queryClient.setQueryData(activeBlockKey, 'old active catalog');
    queryClient.setQueryData(inactiveBlockKey, 'old inactive catalog');
    const fetchBlockCatalog = vi.fn().mockResolvedValue('fresh active catalog');
    const unsubscribe = new QueryObserver(queryClient, {
      queryKey: activeBlockKey,
      queryFn: fetchBlockCatalog,
      staleTime: Infinity
    }).subscribe(() => {});

    const refreshedProviderKeys: (readonly unknown[])[] = [];
    const unsubscribeCache = queryClient.getQueryCache().subscribe((event) => {
      if (
        event.type === 'updated' &&
        event.action.type === 'fetch' &&
        activeProviderFamilies.some((family) =>
          family.every((part, index) => event.query.queryKey[index] === part)
        )
      ) {
        refreshedProviderKeys.push(event.query.queryKey);
      }
    });

    try {
      fireEvent.click(installButtons[installButtons.length - 1]!);
      await waitFor(() => {
        expect(pluginsApi.installSettingsOfficialPlugin).toHaveBeenCalledWith(
          '1flowbase.openai_compatible',
          'csrf-123'
        );
        expect(screen.getAllByText('安装中').length).toBeGreaterThanOrEqual(1);
      });
      await waitFor(
        () => expect(pluginsApi.fetchSettingsPluginTask).toHaveBeenCalledTimes(2),
        { timeout: 4000 }
      );

      for (const key of providerCacheKeys) {
        expect(
          queryClient.getQueryState(key)?.isInvalidated,
          key.join('/')
        ).toBe(false);
      }
      expect(refreshedProviderKeys).toEqual([]);
      expect(fetchBlockCatalog).not.toHaveBeenCalled();
      expect(queryClient.getQueryState(activeBlockKey)?.isInvalidated).toBe(false);
      expect(queryClient.getQueryData(inactiveBlockKey)).toBe(
        'old inactive catalog'
      );
      expect(queryClient.getQueryState(inactiveBlockKey)?.isInvalidated).toBe(false);

      finishPoll(successfulTask);
      await waitFor(() => {
        expect(screen.getByText('已安装到当前 workspace')).toBeInTheDocument();
        for (const key of providerCacheKeys) {
          expect(
            queryClient.getQueryState(key)?.isInvalidated,
            key.join('/')
          ).toBe(true);
        }
        expect(queryClient.getQueryData(activeBlockKey)).toBe(
          'fresh active catalog'
        );
        expect(queryClient.getQueryState(inactiveBlockKey)).toBeUndefined();
      });
      for (const family of activeProviderFamilies) {
        expect(
          refreshedProviderKeys.some((key) =>
            family.every((part, index) => key[index] === part)
          ),
          family.join('/')
        ).toBe(true);
      }
      expect(fetchBlockCatalog).toHaveBeenCalledTimes(1);
      for (const key of unrelatedKeys) {
        expect(queryClient.getQueryData(key)).toBe('cached');
        expect(queryClient.getQueryState(key)?.isInvalidated).toBe(false);
      }
    } finally {
      unsubscribeCache();
      unsubscribe();
    }
  }, 15000);

  test('renders upload entry and removes the version management entry point', async () => {
    authenticateAsModelProviderManager();
    pluginsApi.fetchSettingsPluginFamilies.mockResolvedValue([
      {
        provider_code: 'openai_compatible',
        display_name: 'OpenAI Compatible',
        protocol: 'openai_compatible',
        help_url: 'https://platform.openai.com/docs/api-reference',
        default_base_url: 'https://api.openai.com/v1',
        model_discovery_mode: 'hybrid',
        current_installation_id: 'installation-upload-1',
        current_version: '0.2.0',
        installation_status: 'assigned',
        current_local_artifact: {
          node_id: 'test-node',
          installation_id: 'installation-upload-1',
          local_version: '0.2.0',
          local_checksum: null,
          installed_path: '/tmp/plugins/uploaded/0.2.0',
          artifact_status: 'ready',
          runtime_status: 'inactive',
          checked_at: '2026-04-19T10:00:00Z',
          last_error: null
        },
        latest_version: '0.2.0',
        has_update: false,
        installed_versions: [
          {
            installation_id: 'installation-upload-1',
            plugin_version: '0.2.0',
            source_kind: 'uploaded',
            trust_level: 'verified_official',
            created_at: '2026-04-19T14:00:00Z',
            is_current: true
          }
        ]
      }
    ]);
    pluginsApi.fetchSettingsOfficialPluginCatalog.mockResolvedValue({
      source_kind: 'mirror_registry',
      source_label: '镜像源',
      registry_url: 'https://mirror.example.com/official-registry.json',
      entries: [
        {
          plugin_id: '1flowbase.openai_compatible',
          provider_code: 'openai_compatible',
          display_name: 'OpenAI Compatible',
          protocol: 'openai_compatible',
          latest_version: '0.2.0',
          help_url: 'https://platform.openai.com/docs/api-reference',
          model_discovery_mode: 'hybrid',
          install_status: 'assigned'
        }
      ]
    });

    renderApp('/settings/model-providers');

    expect(
      await screen.findByRole('button', { name: '上传插件' })
    ).toBeInTheDocument();

    const catalogRow = await screen.findByRole('row', {
      name: /OpenAI Compatible/
    });
    expect(
      within(catalogRow).queryByRole('button', { name: '版本管理' })
    ).not.toBeInTheDocument();
  }, 10000);
});
