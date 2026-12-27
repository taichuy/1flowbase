import { useMemo, useRef } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { Alert, Layout, Modal } from 'antd';

import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useAuthStore } from '../../../../state/auth-store';
import { ModelProviderCatalogPanel } from '../../components/model-providers/ModelProviderCatalogPanel';
import { OfficialPluginInstallPanel } from '../../components/model-providers/installation/OfficialPluginInstallPanel';
import { PluginUploadInstallModal } from '../../components/model-providers/installation/PluginUploadInstallModal';
import {
  settingsModelProviderCatalogQueryKey,
  settingsModelProviderInstancesQueryKey,
  settingsModelProviderOptionsQueryKey
} from '../../api/model-providers';
import {
  settingsOfficialPluginsQueryKey,
  settingsPluginFamiliesQueryKey
} from '../../api/extensions/plugins';
import '../../components/model-providers/model-provider-panel.css';
import '../../components/model-providers/model-provider-drawer.css';
import {
  getErrorMessage,
  getPluginUploadErrorMessage,
  MODEL_PROVIDER_MAIN_INSTANCE_QUERY_KEY_PREFIX,
  MODEL_PROVIDER_MODELS_QUERY_KEY_PREFIX,
  resetUploadState
} from './model-providers/shared';
import { frontstageBlockCatalogQueryKeyPrefix } from '../../../frontstage/api/block-catalog';
import { useModelProviderData } from './model-providers/use-model-provider-data';
import { useModelProviderMutations } from './model-providers/use-model-provider-mutations';
import { useOfficialPluginTask } from './model-providers/use-official-plugin-task';
import { SettingsSectionSurface } from '../../components/SettingsSectionSurface';
import { i18nText } from '../../../../shared/i18n/text';
import { ModelProviderDrawerFlow } from './model-providers/ModelProviderDrawerFlow';
import { ModelProviderInstancesFlow } from './model-providers/ModelProviderInstancesFlow';
import { requestFamilyUpgrade } from './model-providers/request-family-upgrade';
import { useModelProviderSectionState } from './model-providers/use-model-provider-section-state';

function getSectionError(
  data: ReturnType<typeof useModelProviderData>,
  mutations: ReturnType<typeof useModelProviderMutations>,
  pluginTaskQuery: ReturnType<typeof useOfficialPluginTask>['pluginTaskQuery']
) {
  return (
    getErrorMessage(data.catalogQuery.error) ??
    getErrorMessage(data.familiesQuery.error) ??
    getErrorMessage(data.instancesQuery.error) ??
    getErrorMessage(data.optionsQuery.error) ??
    getErrorMessage(data.mainInstanceQuery.error) ??
    getErrorMessage(mutations.createMutation.error) ??
    getErrorMessage(mutations.updateMutation.error) ??
    getErrorMessage(mutations.updateInstanceInclusionMutation.error) ??
    getErrorMessage(mutations.updateMainInstanceSettingsMutation.error) ??
    getErrorMessage(mutations.previewMutation.error) ??
    getErrorMessage(mutations.usageMutation.error) ??
    getErrorMessage(mutations.resetCreditCountMutation.error) ??
    getErrorMessage(mutations.consumeResetCreditMutation.error) ??
    getErrorMessage(mutations.authenticateMutation.error) ??
    getErrorMessage(mutations.revealSecretMutation.error) ??
    getErrorMessage(mutations.validateMutation.error) ??
    getErrorMessage(mutations.refreshMutation.error) ??
    getErrorMessage(mutations.deleteMutation.error) ??
    getErrorMessage(mutations.familyDeleteMutation.error) ??
    getErrorMessage(mutations.officialInstallMutation.error) ??
    getErrorMessage(mutations.versionMutation.error) ??
    getErrorMessage(pluginTaskQuery.error)
  );
}

export function SettingsModelProvidersSection(
  _props: { canManage?: boolean } = {}
) {
  const can = useConsoleOperationAccess();
  const queryClient = useQueryClient();
  const [upgradeModal, upgradeModalContextHolder] = Modal.useModal();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const drawerDraftInstanceIdRef = useRef<string | null>(null);
  const {
    drawerState,
    instanceModalState,
    uploadModalOpen,
    uploadFileList,
    uploadValidationMessage,
    uploadResultSummary,
    recentVersionSwitchNotice,
    officialSearchQuery,
    setDrawerState,
    setInstanceModalState,
    setUploadModalOpen,
    setUploadFileList,
    setUploadValidationMessage,
    setUploadResultSummary,
    setRecentVersionSwitchNotice,
    setOfficialSearchQuery
  } = useModelProviderSectionState();
  const clearUploadState = () => {
    resetUploadState(
      setUploadFileList,
      setUploadValidationMessage,
      setUploadResultSummary
    );
    uploadMutation.reset();
  };

  const handleOfficialInstallSettled = async (status: 'success' | 'failed') => {
    if (status !== 'success') {
      return;
    }

    await Promise.all([
      queryClient.invalidateQueries({
        queryKey: settingsModelProviderCatalogQueryKey
      }),
      queryClient.invalidateQueries({
        queryKey: settingsModelProviderInstancesQueryKey
      }),
      queryClient.invalidateQueries({
        queryKey: settingsPluginFamiliesQueryKey
      }),
      queryClient.invalidateQueries({
        queryKey: settingsModelProviderOptionsQueryKey
      }),
      queryClient.invalidateQueries({
        queryKey: MODEL_PROVIDER_MAIN_INSTANCE_QUERY_KEY_PREFIX
      }),
      queryClient.invalidateQueries({
        queryKey: MODEL_PROVIDER_MODELS_QUERY_KEY_PREFIX
      }),
      queryClient.invalidateQueries({
        queryKey: settingsOfficialPluginsQueryKey
      }),
      queryClient.invalidateQueries({
        queryKey: frontstageBlockCatalogQueryKeyPrefix
      })
    ]);
    queryClient.removeQueries({
      queryKey: frontstageBlockCatalogQueryKeyPrefix,
      type: 'inactive'
    });
  };
  const { officialInstallState, setOfficialInstallState, pluginTaskQuery } =
    useOfficialPluginTask({
      onSettled: handleOfficialInstallSettled
    });
  const data = useModelProviderData({
    drawerState,
    instanceModalState,
    officialSearchQuery
  });
  const {
    familiesQuery,
    officialCatalogQuery,
    installedFamilies,
    retainedFamilies,
    officialCatalogEntries,
    officialSourceMeta,
    currentCatalogEntriesByProviderCode,
    familiesByProviderCode,
    overviewRows
  } = data;
  const mutations = useModelProviderMutations({
    csrfToken,
    setDrawerState,
    setInstanceModalState,
    setOfficialInstallState,
    setUploadValidationMessage,
    setUploadResultSummary,
    onUploadSucceeded: () => {
      setUploadModalOpen(false);
      clearUploadState();
      window.location.reload();
    },
    setRecentVersionSwitchNotice
  });
  const {
    familyDeleteMutation,
    officialInstallMutation,
    uploadMutation,
    versionMutation
  } = mutations;

  const errorMessage = getSectionError(data, mutations, pluginTaskQuery);
  const uploadErrorMessage =
    uploadValidationMessage ??
    getPluginUploadErrorMessage(uploadMutation.error);
  const sectionStatus = useMemo(
    () =>
      errorMessage ? (
        <Alert type="error" showIcon title={errorMessage} />
      ) : null,
    [errorMessage]
  );
  const officialCatalogErrorMessage = officialCatalogQuery.error
    ? i18nText('settings', 'auto.official_supplier_catalog_unavailable')
    : null;

  return (
    <>
      {upgradeModalContextHolder}
      <SettingsSectionSurface heightMode="fill" status={sectionStatus}>
        <div className="model-provider-panel">
          <Layout className="model-provider-panel__main">
            <Layout.Content className="model-provider-panel__left">
              <ModelProviderCatalogPanel
                overviewRows={overviewRows}
                entries={installedFamilies}
                retained={retainedFamilies}
                currentCatalogEntries={currentCatalogEntriesByProviderCode}
                loading={familiesQuery.isLoading}
                switchingProviderCode={
                  versionMutation.isPending &&
                  versionMutation.variables.mode === 'switch'
                    ? versionMutation.variables.providerCode
                    : null
                }
                upgradingProviderCode={
                  versionMutation.isPending &&
                  versionMutation.variables.mode === 'upgrade'
                    ? versionMutation.variables.providerCode
                    : null
                }
                uninstallingProviderCode={
                  familyDeleteMutation.isPending
                    ? familyDeleteMutation.variables
                    : null
                }
                onViewInstances={(entry) => {
                  setInstanceModalState({
                    providerCode: entry.provider_code,
                    displayName: entry.display_name
                  });
                }}
                onCreate={(entry) => {
                  drawerDraftInstanceIdRef.current = null;
                  setDrawerState({
                    mode: 'create',
                    providerCode: entry.provider_code
                  });
                }}
                onUpgradeLatest={(entry) => {
                  void requestFamilyUpgrade({
                    family: entry,
                    officialCatalogEntries,
                    queryClient,
                    upgradeModal,
                    versionMutation
                  });
                }}
                onSwitchVersion={(entry, installationId) => {
                  versionMutation.mutate({
                    mode: 'switch',
                    providerCode: entry.provider_code,
                    installationId
                  });
                }}
                onUninstall={(entry) => {
                  familyDeleteMutation.mutate(entry.provider_code);
                }}
              />
            </Layout.Content>

            <Layout.Sider
              width={360}
              theme="light"
              className="model-provider-panel__sidebar"
            >
              <OfficialPluginInstallPanel
                sourceMeta={officialSourceMeta}
                entries={officialCatalogEntries}
                catalogErrorMessage={officialCatalogErrorMessage}
                familiesByProviderCode={familiesByProviderCode}
                searchQuery={officialSearchQuery}
                loading={officialCatalogQuery.isLoading}
                activePluginId={officialInstallState.pluginId}
                installState={officialInstallState.status}
                upgradingProviderCode={
                  versionMutation.isPending &&
                  versionMutation.variables?.mode === 'upgrade'
                    ? (versionMutation.variables.providerCode ?? null)
                    : null
                }
                onInstall={(entry, compatibilityOverride) => {
                  officialInstallMutation.mutate({
                    pluginId: entry.plugin_id,
                    compatibilityOverride
                  });
                }}
                onOpenUpload={() => {
                  setUploadModalOpen(true);
                  clearUploadState();
                }}
                onSearchQueryChange={setOfficialSearchQuery}
                onRetryCatalog={() => {
                  void officialCatalogQuery.refetch();
                }}
                onUpgradeLatest={(entry, compatibilityOverride) => {
                  versionMutation.mutate({
                    mode: 'upgrade',
                    providerCode: entry.provider_code,
                    compatibilityOverride
                  });
                }}
              />
            </Layout.Sider>
          </Layout>
        </div>
      </SettingsSectionSurface>

      <ModelProviderDrawerFlow
        drawerState={drawerState}
        setDrawerState={setDrawerState}
        drawerDraftInstanceIdRef={drawerDraftInstanceIdRef}
        can={can}
        data={data}
        mutations={mutations}
      />

      <ModelProviderInstancesFlow
        instanceModalState={instanceModalState}
        recentVersionSwitchNotice={recentVersionSwitchNotice}
        setInstanceModalState={setInstanceModalState}
        setRecentVersionSwitchNotice={setRecentVersionSwitchNotice}
        setDrawerState={setDrawerState}
        data={data}
        mutations={mutations}
      />

      <PluginUploadInstallModal
        open={uploadModalOpen}
        submitting={uploadMutation.isPending}
        resultSummary={uploadResultSummary}
        errorMessage={uploadErrorMessage}
        fileList={uploadFileList}
        onClose={() => {
          setUploadModalOpen(false);
          clearUploadState();
        }}
        onChange={(nextFiles) => {
          clearUploadState();
          setUploadFileList(nextFiles.slice(-1));
        }}
        onSubmit={() => {
          const file = uploadFileList[0]?.originFileObj;
          if (!(file instanceof File)) {
            setUploadValidationMessage(
              i18nText('settings', 'auto.select_plug_package_first')
            );
            return;
          }

          uploadMutation.mutate(file);
        }}
      />
    </>
  );
}
