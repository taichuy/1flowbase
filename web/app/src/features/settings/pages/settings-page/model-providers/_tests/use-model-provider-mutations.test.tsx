import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import type { SettingsModelProviderInstance } from '../../../../api/model-providers';
import {
  MODEL_PROVIDER_MAIN_INSTANCE_QUERY_KEY_PREFIX,
  MODEL_PROVIDER_MODELS_QUERY_KEY_PREFIX
} from '../shared';
import { useModelProviderMutations } from '../use-model-provider-mutations';

const modelProvidersApi = vi.hoisted(() => ({
  authenticateSettingsModelProviderInstance: vi.fn(),
  consumeSettingsModelProviderResetCredit: vi.fn(),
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
  createSettingsModelProviderInstance: vi.fn(),
  deleteSettingsModelProviderInstance: vi.fn(),
  getSettingsModelProviderResetCreditCount: vi.fn(),
  getSettingsModelProviderUsageWindows: vi.fn(),
  previewSettingsModelProviderModels: vi.fn(),
  refreshSettingsModelProviderModels: vi.fn(),
  revealSettingsModelProviderSecret: vi.fn(),
  updateSettingsModelProviderInstance: vi.fn(),
  updateSettingsModelProviderMainInstance: vi.fn(),
  validateSettingsModelProviderInstance: vi.fn()
}));

const pluginsApi = vi.hoisted(() => ({
  settingsOfficialPluginsQueryKey: ['settings', 'plugins', 'official-catalog'],
  settingsPluginFamiliesQueryKey: ['settings', 'plugins', 'families'],
  deleteSettingsPluginFamily: vi.fn(),
  installSettingsPluginCurrentNodeArtifact: vi.fn(),
  installSettingsOfficialPlugin: vi.fn(),
  refreshSettingsPluginCurrentNodeArtifact: vi.fn(),
  switchSettingsPluginFamilyVersion: vi.fn(),
  upgradeSettingsPluginFamilyLatest: vi.fn(),
  uploadSettingsPluginPackage: vi.fn()
}));

const blockCatalogApi = vi.hoisted(() => ({
  frontstageBlockCatalogQueryKeyPrefix: ['frontstage', 'block-catalog']
}));

vi.mock('../../../../api/model-providers', () => modelProvidersApi);
vi.mock('../../../../api/extensions/plugins', () => pluginsApi);
vi.mock('../../../../../frontstage/api/block-catalog', () => blockCatalogApi);
vi.mock(
  '../../../../components/model-providers/installation/plugin-installation-status',
  () => ({
    formatPluginAvailabilityStatus: vi.fn(() => ({ label: '可用' }))
  })
);

function createQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false }
    }
  });
}

function setupMutations(
  queryClient = createQueryClient(),
  onUploadSucceeded = vi.fn()
) {
  const stateSetter = vi.fn();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );

  const view = renderHook(
    () =>
      useModelProviderMutations({
        csrfToken: 'csrf-123',
        queryClient,
        setDrawerState: stateSetter,
        setInstanceModalState: stateSetter,
        setOfficialInstallState: stateSetter,
        setUploadValidationMessage: stateSetter,
        setUploadResultSummary: stateSetter,
        onUploadSucceeded,
        setRecentVersionSwitchNotice: stateSetter
      }),
    { wrapper }
  );

  return view.result;
}

function buildInstance(): SettingsModelProviderInstance {
  return {
    id: 'provider-1',
    installation_id: 'installation-1',
    provider_code: 'openai_compatible',
    protocol: 'openai_compatible',
    display_name: 'OpenAI Production',
    status: 'ready',
    included_in_main: true,
    config_json: {
      base_url: 'https://api.openai.com/v1',
      api_key: 'sk-M****ODA='
    },
    configured_models: [
      {
        model_id: 'gpt-4o-mini',
        enabled: true,
        context_window_override_tokens: null,
        supports_multimodal: true
      }
    ],
    enabled_model_ids: ['gpt-4o-mini'],
    catalog_refresh_status: 'ready',
    catalog_last_error_message: null,
    catalog_refreshed_at: '2026-04-18T10:05:00Z',
    model_count: 1
  };
}

function buildPluginTask(id: string) {
  return {
    id,
    installation_id: 'installation-1',
    workspace_id: null,
    provider_code: 'openai_compatible',
    task_kind: 'install',
    status: 'queued',
    status_message: null,
    detail_json: {},
    created_at: '2026-04-18T10:05:00Z',
    updated_at: '2026-04-18T10:05:00Z',
    finished_at: null
  };
}

describe('useModelProviderMutations', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    modelProvidersApi.getSettingsModelProviderUsageWindows.mockResolvedValue({
      queried_at: '2026-08-20T10:00:00Z',
      windows: []
    });
    modelProvidersApi.getSettingsModelProviderResetCreditCount.mockResolvedValue(
      { available_count: 2 }
    );
    modelProvidersApi.consumeSettingsModelProviderResetCredit.mockResolvedValue(
      { consumed: true }
    );
    modelProvidersApi.updateSettingsModelProviderInstance.mockResolvedValue(
      buildInstance()
    );
    pluginsApi.installSettingsOfficialPlugin.mockResolvedValue({
      installation: {},
      task: buildPluginTask('task-install')
    });
    pluginsApi.upgradeSettingsPluginFamilyLatest.mockResolvedValue(
      buildPluginTask('task-upgrade')
    );
  });

  test('draft creation and authentication each invalidate the provider read caches', async () => {
    const queryClient = createQueryClient();
    const mutations = setupMutations(queryClient);
    const instance = buildInstance();
    const authentication = {
      instance,
      status: 'authorized',
      message: null,
      user_action: null
    };
    modelProvidersApi.createSettingsModelProviderInstance.mockResolvedValue(instance);
    modelProvidersApi.authenticateSettingsModelProviderInstance.mockResolvedValue(authentication);
    const providerKeys = [
      [...modelProvidersApi.settingsModelProviderCatalogQueryKey, 'zh_Hans'],
      modelProvidersApi.settingsModelProviderInstancesQueryKey,
      pluginsApi.settingsPluginFamiliesQueryKey,
      modelProvidersApi.settingsModelProviderOptionsQueryKey,
      [...MODEL_PROVIDER_MAIN_INSTANCE_QUERY_KEY_PREFIX, instance.provider_code],
      [...MODEL_PROVIDER_MODELS_QUERY_KEY_PREFIX, instance.id],
      pluginsApi.settingsOfficialPluginsQueryKey
    ];
    const runAndCheckInvalidation = async (mutate: () => Promise<unknown>, result: unknown) => {
      for (const key of providerKeys) queryClient.setQueryData(key, 'cached');
      await act(async () => { expect(await mutate()).toEqual(result); });
      for (const key of providerKeys) expect(queryClient.getQueryState(key)?.isInvalidated).toBe(true);
    };

    await runAndCheckInvalidation(() => mutations.current.createMutation.mutateAsync({
      installationId: instance.installation_id,
      display_name: instance.display_name,
      included_in_main: false,
      configured_models: [],
      config: {}
    }), instance);
    await runAndCheckInvalidation(() => mutations.current.authenticateMutation.mutateAsync({
      instanceId: instance.id,
      operation: { type: 'begin', action: 'device_login' }
    }), authentication);
  });

  test('toggling main-instance inclusion does not submit masked secret config', async () => {
    const mutations = setupMutations();

    await act(async () => {
      await mutations.current.updateInstanceInclusionMutation.mutateAsync({
        instance: buildInstance(),
        included_in_main: false
      });
    });

    expect(
      modelProvidersApi.updateSettingsModelProviderInstance
    ).toHaveBeenCalledWith(
      'provider-1',
      {
        display_name: 'OpenAI Production',
        included_in_main: false,
        configured_models: [
          {
            model_id: 'gpt-4o-mini',
            enabled: true,
            context_window_override_tokens: null,
            supports_multimodal: true
          }
        ],
        config: {}
      },
      'csrf-123'
    );
  });

  test('AC-005～007 dispatch account operations through the typed client and never retries a consume', async () => {
    const mutations = setupMutations();

    await act(async () => {
      await mutations.current.usageMutation.mutateAsync('provider-1');
      await mutations.current.resetCreditCountMutation.mutateAsync(
        'provider-1'
      );
      await mutations.current.consumeResetCreditMutation.mutateAsync({
        instanceId: 'provider-1',
        idempotency_key: 'logical-reset-1'
      });
    });

    expect(
      modelProvidersApi.getSettingsModelProviderUsageWindows
    ).toHaveBeenCalledWith('provider-1');
    expect(
      modelProvidersApi.getSettingsModelProviderResetCreditCount
    ).toHaveBeenCalledWith('provider-1');
    expect(
      modelProvidersApi.consumeSettingsModelProviderResetCredit
    ).toHaveBeenCalledTimes(1);
    expect(
      modelProvidersApi.consumeSettingsModelProviderResetCredit
    ).toHaveBeenCalledWith(
      'provider-1',
      { idempotency_key: 'logical-reset-1' },
      'csrf-123'
    );
  });

  test('AC-002 sends the complete routing policy and revision when updating main-instance settings', async () => {
    const mutations = setupMutations();
    modelProvidersApi.updateSettingsModelProviderMainInstance.mockResolvedValue(
      {
        provider_code: 'openai_compatible',
        auto_include_new_instances: true,
        revision: 8,
        model_routing_policies: [
          {
            model_id: 'gpt-4o-mini',
            distribution_rule: 'retry_round_robin',
            provider_instance_ids: ['provider-2', 'provider-1'],
            excluded_provider_instance_ids: ['provider-2']
          }
        ]
      }
    );

    await act(async () => {
      await mutations.current.updateMainInstanceSettingsMutation.mutateAsync({
        providerCode: 'openai_compatible',
        auto_include_new_instances: true,
        expected_revision: 7,
        model_routing_policies: [
          {
            model_id: 'gpt-4o-mini',
            distribution_rule: 'retry_round_robin',
            provider_instance_ids: ['provider-2', 'provider-1'],
            excluded_provider_instance_ids: ['provider-2']
          }
        ]
      });
    });

    expect(
      modelProvidersApi.updateSettingsModelProviderMainInstance
    ).toHaveBeenCalledWith(
      'openai_compatible',
      {
        auto_include_new_instances: true,
        expected_revision: 7,
        model_routing_policies: [
          {
            model_id: 'gpt-4o-mini',
            distribution_rule: 'retry_round_robin',
            provider_instance_ids: ['provider-2', 'provider-1'],
            excluded_provider_instance_ids: ['provider-2']
          }
        ]
      },
      'csrf-123'
    );
  });

  test('passes official plugin host compatibility override to install and upgrade mutations', async () => {
    const mutations = setupMutations();
    const compatibilityOverride = {
      reason: 'below_minimum_host_version',
      acknowledged_current_host_version: '0.2.0',
      acknowledged_minimum_host_version: '0.3.0'
    } as const;

    await act(async () => {
      await mutations.current.officialInstallMutation.mutateAsync({
        pluginId: '1flowbase.openai_compatible',
        compatibilityOverride
      });
    });

    expect(pluginsApi.installSettingsOfficialPlugin).toHaveBeenCalledWith(
      '1flowbase.openai_compatible',
      'csrf-123',
      compatibilityOverride
    );

    await act(async () => {
      await mutations.current.versionMutation.mutateAsync({
        mode: 'upgrade',
        providerCode: 'openai_compatible',
        compatibilityOverride
      });
    });

    expect(pluginsApi.upgradeSettingsPluginFamilyLatest).toHaveBeenCalledWith(
      'openai_compatible',
      'csrf-123',
      compatibilityOverride
    );
  });

  test('invalidates active and removes inactive frontstage catalog caches after plugin changes', async () => {
    const queryClient = createQueryClient();
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries');
    const removeSpy = vi.spyOn(queryClient, 'removeQueries');
    pluginsApi.uploadSettingsPluginPackage.mockResolvedValue({
      installation: {
        display_name: 'Blocks',
        plugin_version: '1.0.0',
        trust_level: 'official',
        availability_status: 'available'
      }
    });
    const mutations = setupMutations(queryClient);

    pluginsApi.installSettingsOfficialPlugin.mockResolvedValue({
      installation: {},
      task: {
        ...buildPluginTask('task-install-success'),
        status: 'succeeded',
        finished_at: '2026-07-10T13:00:00Z'
      }
    });

    await act(async () => {
      await mutations.current.officialInstallMutation.mutateAsync({
        pluginId: 'official.blocks'
      });
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: blockCatalogApi.frontstageBlockCatalogQueryKeyPrefix
    });
    expect(removeSpy).toHaveBeenCalledWith({
      queryKey: blockCatalogApi.frontstageBlockCatalogQueryKeyPrefix,
      type: 'inactive'
    });

    invalidateSpy.mockClear();
    removeSpy.mockClear();

    await act(async () => {
      await mutations.current.uploadMutation.mutateAsync(
        new File(['plugin'], 'blocks.1flowbasepkg')
      );
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: blockCatalogApi.frontstageBlockCatalogQueryKeyPrefix
    });
    expect(removeSpy).toHaveBeenCalledWith({
      queryKey: blockCatalogApi.frontstageBlockCatalogQueryKeyPrefix,
      type: 'inactive'
    });

    invalidateSpy.mockClear();
    removeSpy.mockClear();
    pluginsApi.deleteSettingsPluginFamily.mockResolvedValue(undefined);

    await act(async () => {
      await mutations.current.familyDeleteMutation.mutateAsync(
        'official.blocks'
      );
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: blockCatalogApi.frontstageBlockCatalogQueryKeyPrefix
    });
    expect(removeSpy).toHaveBeenCalledWith({
      queryKey: blockCatalogApi.frontstageBlockCatalogQueryKeyPrefix,
      type: 'inactive'
    });
  });

  test('notifies the page after a successful plugin upload', async () => {
    const onUploadSucceeded = vi.fn();
    pluginsApi.uploadSettingsPluginPackage.mockResolvedValue({
      installation: {
        display_name: 'Blocks',
        plugin_version: '1.0.0',
        trust_level: 'official',
        availability_status: 'available'
      }
    });
    const mutations = setupMutations(createQueryClient(), onUploadSucceeded);

    await act(async () => {
      await mutations.current.uploadMutation.mutateAsync(
        new File(['plugin'], 'blocks.1flowbasepkg')
      );
    });

    expect(onUploadSucceeded).toHaveBeenCalledOnce();
  });
});
