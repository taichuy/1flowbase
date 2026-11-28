import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  type SetStateAction
} from 'react';

import { useQueryClient } from '@tanstack/react-query';
import { Alert, Layout, Modal } from 'antd';
import type { UploadFile } from 'antd/es/upload/interface';

import { useAuthStore } from '../../../../state/auth-store';
import { ModelProviderCatalogPanel } from '../../components/model-providers/ModelProviderCatalogPanel';
import { ModelProviderInstanceDrawer } from '../../components/model-providers/ModelProviderInstanceDrawer';
import { ModelProviderInstancesModal } from '../../components/model-providers/ModelProviderInstancesModal';
import { OfficialPluginInstallPanel } from '../../components/model-providers/installation/OfficialPluginInstallPanel';
import { confirmOfficialPluginUpgrade } from '../../components/model-providers/installation/official-plugin-upgrade-confirmation';
import { PluginUploadInstallModal } from '../../components/model-providers/installation/PluginUploadInstallModal';
import {
  settingsModelProviderCatalogQueryKey,
  settingsModelProviderInstancesQueryKey,
  settingsModelProviderOptionsQueryKey
} from '../../api/model-providers';
import {
  fetchSettingsOfficialPluginCatalog,
  settingsOfficialPluginsQueryKey,
  settingsPluginFamiliesQueryKey,
  type SettingsPluginFamilyEntry
} from '../../api/extensions/plugins';
import '../../components/model-providers/model-provider-panel.css';
import '../../components/model-providers/model-provider-drawer.css';
import {
  getErrorMessage,
  getPluginUploadErrorMessage,
  MODEL_PROVIDER_MAIN_INSTANCE_QUERY_KEY_PREFIX,
  MODEL_PROVIDER_MODELS_QUERY_KEY_PREFIX,
  resetUploadState,
  type ModelProviderDrawerState,
  type ModelProviderInstanceModalState,
  type RecentVersionSwitchNotice,
  type UploadResultSummary
} from './model-providers/shared';
import { frontstageBlockCatalogQueryKeyPrefix } from '../../../frontstage/api/block-catalog';
import { useModelProviderData } from './model-providers/use-model-provider-data';
import { useModelProviderMutations } from './model-providers/use-model-provider-mutations';
import { useOfficialPluginTask } from './model-providers/use-official-plugin-task';
import { SettingsSectionSurface } from '../../components/SettingsSectionSurface';
import { i18nText } from '../../../../shared/i18n/text';

type DraftDrawerOwner = {
  drawer: Extract<ModelProviderDrawerState, { mode: 'create' }>;
  installationId: string | undefined;
  session: string;
  draftInstanceId?: string;
  creation?: { discardRequested: boolean };
  discarding?: boolean;
};

function draftSessionKey({
  actor,
  csrfToken,
  me,
  sessionStatus
}: ReturnType<typeof useAuthStore.getState>) {
  return JSON.stringify([
    sessionStatus,
    csrfToken,
    actor?.id,
    actor?.current_workspace_id,
    actor?.effective_display_role,
    me?.policy_fingerprint
  ]);
}

interface ModelProviderSectionState {
  drawerState: ModelProviderDrawerState;
  instanceModalState: ModelProviderInstanceModalState;
  uploadModalOpen: boolean;
  uploadFileList: UploadFile[];
  uploadValidationMessage: string | null;
  uploadResultSummary: UploadResultSummary;
  recentVersionSwitchNotice: RecentVersionSwitchNotice;
  officialSearchQuery: string;
}

type ModelProviderSectionAction =
  | {
      type: 'setDrawerState';
      value: SetStateAction<ModelProviderDrawerState>;
    }
  | {
      type: 'setInstanceModalState';
      value: SetStateAction<ModelProviderInstanceModalState>;
    }
  | { type: 'setUploadModalOpen'; value: SetStateAction<boolean> }
  | { type: 'setUploadFileList'; value: SetStateAction<UploadFile[]> }
  | {
      type: 'setUploadValidationMessage';
      value: SetStateAction<string | null>;
    }
  | {
      type: 'setUploadResultSummary';
      value: SetStateAction<UploadResultSummary>;
    }
  | {
      type: 'setRecentVersionSwitchNotice';
      value: SetStateAction<RecentVersionSwitchNotice>;
    }
  | { type: 'setOfficialSearchQuery'; value: SetStateAction<string> };

const initialModelProviderSectionState: ModelProviderSectionState = {
  drawerState: null,
  instanceModalState: null,
  uploadModalOpen: false,
  uploadFileList: [],
  uploadValidationMessage: null,
  uploadResultSummary: null,
  recentVersionSwitchNotice: null,
  officialSearchQuery: ''
};

function resolveSetState<T>(value: SetStateAction<T>, current: T): T {
  return typeof value === 'function'
    ? (value as (previous: T) => T)(current)
    : value;
}

function modelProviderSectionReducer(
  state: ModelProviderSectionState,
  action: ModelProviderSectionAction
): ModelProviderSectionState {
  switch (action.type) {
    case 'setDrawerState':
      return {
        ...state,
        drawerState: resolveSetState(action.value, state.drawerState)
      };
    case 'setInstanceModalState':
      return {
        ...state,
        instanceModalState: resolveSetState(
          action.value,
          state.instanceModalState
        )
      };
    case 'setUploadModalOpen':
      return {
        ...state,
        uploadModalOpen: resolveSetState(action.value, state.uploadModalOpen)
      };
    case 'setUploadFileList':
      return {
        ...state,
        uploadFileList: resolveSetState(action.value, state.uploadFileList)
      };
    case 'setUploadValidationMessage':
      return {
        ...state,
        uploadValidationMessage: resolveSetState(
          action.value,
          state.uploadValidationMessage
        )
      };
    case 'setUploadResultSummary':
      return {
        ...state,
        uploadResultSummary: resolveSetState(
          action.value,
          state.uploadResultSummary
        )
      };
    case 'setRecentVersionSwitchNotice':
      return {
        ...state,
        recentVersionSwitchNotice: resolveSetState(
          action.value,
          state.recentVersionSwitchNotice
        )
      };
    case 'setOfficialSearchQuery':
      return {
        ...state,
        officialSearchQuery: resolveSetState(
          action.value,
          state.officialSearchQuery
        )
      };
  }

  return state;
}

export function SettingsModelProvidersSection(_props: { canManage?: boolean } = {}) {
  const can = useConsoleOperationAccess();
  const queryClient = useQueryClient();
  const [upgradeModal, upgradeModalContextHolder] = Modal.useModal();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const draftSession = useAuthStore(draftSessionKey);
  const [sectionState, dispatchSectionState] = useReducer(
    modelProviderSectionReducer,
    initialModelProviderSectionState
  );
  const draftDrawerOwnerRef = useRef<DraftDrawerOwner | null>(null);
  const {
    drawerState: storedDrawerState,
    instanceModalState,
    uploadModalOpen,
    uploadFileList,
    uploadValidationMessage,
    uploadResultSummary,
    recentVersionSwitchNotice,
    officialSearchQuery
  } = sectionState;
  // An attached draft must not reach queries or actions using a replacement session.
  const retiredDrawer =
    storedDrawerState?.mode === 'create' &&
    storedDrawerState.draftInstanceId !== undefined &&
    storedDrawerState.draftSession !== draftSession
      ? storedDrawerState
      : null;
  const drawerState = retiredDrawer ? null : storedDrawerState;
  const setDrawerState = useCallback(
    (value: SetStateAction<ModelProviderDrawerState>) => {
      draftDrawerOwnerRef.current = null;
      dispatchSectionState({ type: 'setDrawerState', value });
    },
    []
  );
  const setInstanceModalState = useCallback(
    (value: SetStateAction<ModelProviderInstanceModalState>) =>
      dispatchSectionState({ type: 'setInstanceModalState', value }),
    []
  );
  const setUploadModalOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchSectionState({ type: 'setUploadModalOpen', value }),
    []
  );
  const setUploadFileList = useCallback(
    (value: SetStateAction<UploadFile[]>) =>
      dispatchSectionState({ type: 'setUploadFileList', value }),
    []
  );
  const setUploadValidationMessage = useCallback(
    (value: SetStateAction<string | null>) =>
      dispatchSectionState({ type: 'setUploadValidationMessage', value }),
    []
  );
  const setUploadResultSummary = useCallback(
    (value: SetStateAction<UploadResultSummary>) =>
      dispatchSectionState({ type: 'setUploadResultSummary', value }),
    []
  );
  const setRecentVersionSwitchNotice = useCallback(
    (value: SetStateAction<RecentVersionSwitchNotice>) =>
      dispatchSectionState({ type: 'setRecentVersionSwitchNotice', value }),
    []
  );
  const setOfficialSearchQuery = useCallback(
    (value: SetStateAction<string>) =>
      dispatchSectionState({ type: 'setOfficialSearchQuery', value }),
    []
  );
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
  const {
    catalogQuery,
    familiesQuery,
    officialCatalogQuery,
    instancesQuery,
    optionsQuery,
    mainInstanceQuery,
    families,
    officialCatalogEntries,
    officialSourceMeta,
    currentCatalogEntriesByProviderCode,
    familiesByProviderCode,
    drawerInstance,
    drawerModelCatalog,
    drawerCatalogEntry,
    drawerDefaultIncludedInMain,
    modalInstances,
    modalCatalogEntry,
    modalProviderOption,
    overviewRows
  } = useModelProviderData({
    drawerState,
    instanceModalState,
    officialSearchQuery
  });
  const activeDrawerInstanceId =
    drawerInstance?.id ??
    (drawerState?.mode === 'create' ? drawerState.draftInstanceId : undefined);
  const createDrawer = drawerState?.mode === 'create' ? drawerState : null;
  const draftInstallationId =
    createDrawer && createDrawer.providerCode === drawerCatalogEntry?.provider_code
      ? drawerCatalogEntry.installation_id
      : undefined;
  useLayoutEffect(() => {
    if (retiredDrawer) {
      dispatchSectionState({
        type: 'setDrawerState',
        value: (current) => current === retiredDrawer ? null : current
      });
    }
    draftDrawerOwnerRef.current = createDrawer
      ? {
          drawer: createDrawer,
          installationId: draftInstallationId,
          session: draftSession,
          draftInstanceId: createDrawer.draftInstanceId
        }
      : null;
    return () => {
      draftDrawerOwnerRef.current = null;
    };
  }, [createDrawer, draftInstallationId, draftSession, retiredDrawer]);
  const {
    createMutation,
    updateMutation,
    updateInstanceInclusionMutation,
    updateMainInstanceSettingsMutation,
    previewMutation,
    validateMutation,
    usageMutation,
    resetCreditCountMutation,
    consumeResetCreditMutation,
    authenticateMutation,
    refreshMutation,
    revealSecretMutation,
    deleteMutation,
    familyDeleteMutation,
    officialInstallMutation,
    uploadMutation,
    versionMutation
  } = useModelProviderMutations({
    csrfToken,
    queryClient,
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

  const errorMessage =
    getErrorMessage(catalogQuery.error) ??
    getErrorMessage(familiesQuery.error) ??
    getErrorMessage(instancesQuery.error) ??
    getErrorMessage(optionsQuery.error) ??
    getErrorMessage(mainInstanceQuery.error) ??
    getErrorMessage(createMutation.error) ??
    getErrorMessage(updateMutation.error) ??
    getErrorMessage(updateInstanceInclusionMutation.error) ??
    getErrorMessage(updateMainInstanceSettingsMutation.error) ??
    getErrorMessage(previewMutation.error) ??
    getErrorMessage(usageMutation.error) ??
    getErrorMessage(resetCreditCountMutation.error) ??
    getErrorMessage(consumeResetCreditMutation.error) ??
    getErrorMessage(authenticateMutation.error) ??
    getErrorMessage(revealSecretMutation.error) ??
    getErrorMessage(validateMutation.error) ??
    getErrorMessage(refreshMutation.error) ??
    getErrorMessage(deleteMutation.error) ??
    getErrorMessage(familyDeleteMutation.error) ??
    getErrorMessage(officialInstallMutation.error) ??
    getErrorMessage(versionMutation.error) ??
    getErrorMessage(pluginTaskQuery.error);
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
  const modalMainInstance =
    mainInstanceQuery.data ??
    (modalProviderOption
      ? {
          provider_code: modalProviderOption.provider_code,
          auto_include_new_instances:
            modalProviderOption.main_instance.auto_include_new_instances,
          revision: 0,
          model_routing_policies: modalProviderOption.model_groups.map(
            (group) => ({
              model_id: group.model_id,
              distribution_rule: group.distribution_rule,
              provider_instance_ids: group.targets.map(
                (target) => target.source_instance_id
              ),
              excluded_provider_instance_ids: group.targets.reduce<string[]>(
                (excluded, target) => {
                  if (!target.routing_enabled) {
                    excluded.push(target.source_instance_id);
                  }
                  return excluded;
                },
                []
              )
            })
          )
        }
      : null);

  async function requestFamilyUpgrade(family: SettingsPluginFamilyEntry) {
    let officialEntry =
      officialCatalogEntries.find(
        (entry) =>
          entry.provider_code === family.provider_code &&
          entry.latest_version === family.latest_version
      ) ??
      officialCatalogEntries.find(
        (entry) => entry.provider_code === family.provider_code
      );

    if (!officialEntry) {
      try {
        const catalog = await queryClient.fetchQuery({
          queryKey: [
            ...settingsOfficialPluginsQueryKey,
            'upgrade-entry',
            family.provider_code
          ],
          queryFn: () =>
            fetchSettingsOfficialPluginCatalog({
              q: family.provider_code,
              limit: 20
            }),
          staleTime: 30_000
        });
        officialEntry =
          catalog.entries.find(
            (entry) =>
              entry.provider_code === family.provider_code &&
              entry.latest_version === family.latest_version
          ) ??
          catalog.entries.find(
            (entry) => entry.provider_code === family.provider_code
          );
      } catch {
        officialEntry = undefined;
      }
    }

    if (!officialEntry) {
      void upgradeModal.error({
        title: i18nText(
          'settings',
          'auto.official_supplier_catalog_unavailable'
        )
      });
      return;
    }

    confirmOfficialPluginUpgrade({
      modal: upgradeModal,
      entry: officialEntry,
      family,
      upgrading:
        versionMutation.isPending &&
        versionMutation.variables?.mode === 'upgrade' &&
        versionMutation.variables.providerCode === family.provider_code,
      onUpgradeLatest: (entry, compatibilityOverride) => {
        versionMutation.mutate({
          mode: 'upgrade',
          providerCode: entry.provider_code,
          compatibilityOverride
        });
      }
    });
  }

  function ownsDraftDrawer(owner: DraftDrawerOwner) {
    return draftDrawerOwnerRef.current === owner &&
      owner.session === draftSessionKey(useAuthStore.getState());
  }

  async function discardOwnedDraft(owner: DraftDrawerOwner, instanceId: string) {
    if (!ownsDraftDrawer(owner) || owner.discarding) return;
    if (!can('model_providers.instances.delete')) {
      setDrawerState(null);
      return;
    }

    owner.discarding = true;
    try {
      try {
        if (can('model_providers.instances.authenticate')) await authenticateMutation.mutateAsync({
          instanceId,
          operation: { type: 'cancel' }
        });
      } catch {
        // Deleting this isolated draft remains the cleanup boundary when
        // the provider no longer has a pending authorization to cancel.
      }
      if (!ownsDraftDrawer(owner)) return;
      if (can('model_providers.instances.delete')) await deleteMutation.mutateAsync(instanceId);
      if (ownsDraftDrawer(owner)) setDrawerState(null);
    } finally {
      owner.discarding = false;
    }
  }

  async function discardDrawerDraft() {
    const owner = draftDrawerOwnerRef.current;
    if (
      !owner ||
      owner.drawer !== createDrawer ||
      owner.installationId !== draftInstallationId ||
      owner.session !== draftSession ||
      !ownsDraftDrawer(owner)
    ) return;
    if (owner.draftInstanceId) {
      await discardOwnedDraft(owner, owner.draftInstanceId);
    } else if (owner.creation) {
      // Closing now would retire the only owner of the ID returned by POST.
      owner.creation.discardRequested = true;
    } else {
      setDrawerState(null);
    }
  }

  return (
    <>
      {upgradeModalContextHolder}
      <SettingsSectionSurface heightMode="fill" status={sectionStatus}>
        <div className="model-provider-panel">
          <Layout className="model-provider-panel__main">
            <Layout.Content className="model-provider-panel__left">
              <ModelProviderCatalogPanel
                overviewRows={overviewRows}
                entries={families}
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
                  setDrawerState({
                    mode: 'create',
                    providerCode: entry.provider_code
                  });
                }}
                onUpgradeLatest={(entry) => {
                  void requestFamilyUpgrade(entry);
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

      <ModelProviderInstanceDrawer
        open={drawerState !== null}
        mode={drawerState?.mode ?? 'create'}
        catalogEntry={drawerCatalogEntry}
        instance={drawerInstance}
        cachedModelCatalog={drawerModelCatalog}
        defaultIncludedInMain={drawerDefaultIncludedInMain}
        submitting={createMutation.isPending || updateMutation.isPending}
        onClose={() => {
          if (createDrawer) return discardDrawerDraft();
          setDrawerState(null);
        }}
        onDiscardDraft={discardDrawerDraft}
        onRevealSecret={async (fieldKey) => {
          if (!activeDrawerInstanceId) {
            throw new Error('missing provider instance');
          }

          const result = await revealSecretMutation.mutateAsync({
            instanceId: activeDrawerInstanceId,
            key: fieldKey
          });

          return typeof result.value === 'string'
            ? result.value
            : JSON.stringify(result.value ?? '');
        }}
        onAuthenticate={async (operation) => {
          if (!activeDrawerInstanceId) {
            throw new Error('missing provider instance');
          }

          return authenticateMutation.mutateAsync({
            instanceId: activeDrawerInstanceId,
            operation
          });
        }}
        onCreateDraft={async (values) => {
          const owner = draftDrawerOwnerRef.current;
          if (
            !owner ||
            owner.drawer !== createDrawer ||
            !owner.installationId ||
            owner.installationId !== draftInstallationId ||
            owner.session !== draftSession ||
            owner.draftInstanceId ||
            owner.creation ||
            !ownsDraftDrawer(owner)
          ) {
            throw new Error('missing active provider draft owner');
          }

          const creation = { discardRequested: false };
          owner.creation = creation;
          try {
            const draft = await createMutation.mutateAsync({
              installationId: owner.installationId,
              display_name: values.display_name,
              included_in_main: values.included_in_main,
              configured_models: [],
              config: values.config
            }).catch((error: unknown) => {
              // Only a returned ID can be discarded; rejection is not proof of rollback.
              if (creation.discardRequested && ownsDraftDrawer(owner)) setDrawerState(null);
              throw error;
            });
            if (
              !ownsDraftDrawer(owner) ||
              draft.provider_code !== owner.drawer.providerCode ||
              draft.installation_id !== owner.installationId
            ) {
              throw new Error('provider draft no longer belongs to the active drawer');
            }

            // Keep the returned ID owned even before React renders the attached draft.
            owner.draftInstanceId = draft.id;
            const attachDraft = () => {
              if (!ownsDraftDrawer(owner)) return;
              dispatchSectionState({
                type: 'setDrawerState',
                value: (current) =>
                  current === owner.drawer
                    ? { ...owner.drawer, draftInstanceId: draft.id, draftSession: owner.session }
                    : current
              });
            };
            if (creation.discardRequested) {
              try {
                await discardOwnedDraft(owner, draft.id);
              } catch (error) {
                // Keep the known ID on failure so the same drawer can retry discard.
                attachDraft();
                throw error;
              }
              return;
            }

            attachDraft();
            return authenticateMutation.mutateAsync({
              instanceId: draft.id,
              operation: values.operation
            });
          } finally {
            owner.creation = undefined;
          }
        }}
        onSubmit={async (values) => {
          const owner = draftDrawerOwnerRef.current;
          if (createDrawer && (
            !owner ||
            owner.drawer !== createDrawer ||
            !ownsDraftDrawer(owner) ||
            owner.creation ||
            owner.discarding ||
            owner.draftInstanceId !== activeDrawerInstanceId
          )) return;
          if (activeDrawerInstanceId) {
            await updateMutation.mutateAsync({
              instanceId: activeDrawerInstanceId,
              display_name: values.display_name,
              included_in_main: values.included_in_main,
              configured_models: values.configured_models,
              preview_token: values.preview_token,
              config: values.config
            });
            setDrawerState(null);
            return;
          }

          if (!drawerCatalogEntry) {
            throw new Error('missing provider catalog entry');
          }

          await createMutation.mutateAsync({
            installationId: drawerCatalogEntry.installation_id,
            display_name: values.display_name,
            included_in_main: values.included_in_main,
            configured_models: values.configured_models,
            preview_token: values.preview_token,
            config: values.config
          });
          setDrawerState(null);
        }}
        onPreviewModels={async (config) => {
          if (activeDrawerInstanceId) {
            return previewMutation.mutateAsync({
              instanceId: activeDrawerInstanceId,
              config
            });
          }

          if (!drawerCatalogEntry) {
            throw new Error('missing provider catalog entry');
          }

          return previewMutation.mutateAsync({
            installationId: drawerCatalogEntry.installation_id,
            config
          });
        }}
        onValidate={async () => {
          if (!activeDrawerInstanceId) {
            throw new Error('missing provider instance');
          }
          await validateMutation.mutateAsync(activeDrawerInstanceId);
        }}
        onRefreshUsage={async () => {
          if (!activeDrawerInstanceId) {
            throw new Error('missing provider instance');
          }
          return usageMutation.mutateAsync(activeDrawerInstanceId);
        }}
        onCountResetCredits={async () => {
          if (!activeDrawerInstanceId) {
            throw new Error('missing provider instance');
          }
          return resetCreditCountMutation.mutateAsync(activeDrawerInstanceId);
        }}
        onConsumeResetCredit={({ idempotency_key }) => {
          if (!activeDrawerInstanceId) {
            return Promise.reject(new Error('missing provider instance'));
          }
          return consumeResetCreditMutation.mutateAsync({
            instanceId: activeDrawerInstanceId,
            idempotency_key
          });
        }}
      />

      <ModelProviderInstancesModal
        open={instanceModalState !== null}
        catalogEntry={modalCatalogEntry}
        providerDisplayName={instanceModalState?.displayName ?? null}
        mainInstance={modalMainInstance}
        modelGroups={modalProviderOption?.model_groups ?? []}
        instances={modalInstances}
        updatingMainInstance={
          updateMainInstanceSettingsMutation.isPending ||
          mainInstanceQuery.isFetching
        }
        updatingInstanceId={
          updateInstanceInclusionMutation.isPending
            ? (updateInstanceInclusionMutation.variables?.instance.id ?? null)
            : null
        }
        refreshingCandidates={validateMutation.isPending}
        refreshing={refreshMutation.isPending}
        deleting={deleteMutation.isPending}
        versionSwitchNotice={
          instanceModalState &&
          recentVersionSwitchNotice?.providerCode ===
            instanceModalState.providerCode
            ? {
                targetVersion: recentVersionSwitchNotice.targetVersion,
                migratedInstanceCount:
                  recentVersionSwitchNotice.migratedInstanceCount
              }
            : null
        }
        onClose={() => {
          setInstanceModalState(null);
          setRecentVersionSwitchNotice((current) =>
            current && current.providerCode === instanceModalState?.providerCode
              ? null
              : current
          );
        }}
        onEdit={(instance) => {
          setDrawerState({
            mode: 'edit',
            instanceId: instance.id
          });
        }}
        onRefreshCandidates={(instance) => {
          validateMutation.mutate(instance.id);
        }}
        onRefreshModels={(instance) => {
          refreshMutation.mutate(instance.id);
        }}
        onDelete={(instance) => {
          deleteMutation.mutate(instance.id);
        }}
        onToggleAutoIncludeNewInstances={(checked) => {
          if (!instanceModalState || !modalMainInstance) {
            return;
          }

          updateMainInstanceSettingsMutation.mutate({
            providerCode: instanceModalState.providerCode,
            auto_include_new_instances: checked,
            expected_revision: modalMainInstance.revision,
            model_routing_policies: modalMainInstance.model_routing_policies
          });
        }}
        onChangeDistributionRule={(modelId, distributionRule) => {
          if (!instanceModalState || !modalMainInstance) {
            return;
          }

          const existingPolicy = modalMainInstance.model_routing_policies.find(
            (policy) => policy.model_id === modelId
          );
          const nextPolicy = existingPolicy
            ? { ...existingPolicy, distribution_rule: distributionRule }
            : {
                model_id: modelId,
                distribution_rule: distributionRule,
                provider_instance_ids:
                  modalProviderOption?.model_groups
                    .find((group) => group.model_id === modelId)
                    ?.targets.map((target) => target.source_instance_id) ?? [],
                excluded_provider_instance_ids:
                  modalProviderOption?.model_groups
                    .find((group) => group.model_id === modelId)
                    ?.targets.reduce<string[]>((excluded, target) => {
                      if (!target.routing_enabled) {
                        excluded.push(target.source_instance_id);
                      }
                      return excluded;
                    }, []) ?? []
              };

          updateMainInstanceSettingsMutation.mutate({
            providerCode: instanceModalState.providerCode,
            auto_include_new_instances:
              modalMainInstance.auto_include_new_instances,
            expected_revision: modalMainInstance.revision,
            model_routing_policies: existingPolicy
              ? modalMainInstance.model_routing_policies.map((policy) =>
                  policy.model_id === modelId ? nextPolicy : policy
                )
              : [...modalMainInstance.model_routing_policies, nextPolicy]
          });
        }}
        onSaveRoutingPolicy={(
          modelId,
          distributionRule,
          distributionRuleContractVersion,
          distributionRuleConfig,
          providerInstanceIds,
          excludedProviderInstanceIds,
          onSuccess
        ) => {
          if (!instanceModalState || !modalMainInstance) {
            return;
          }
          const existingPolicy = modalMainInstance.model_routing_policies.find(
            (policy) => policy.model_id === modelId
          );
          const nextPolicy = {
            model_id: modelId,
            distribution_rule: distributionRule,
            distribution_rule_contract_version: distributionRuleContractVersion,
            distribution_rule_config: distributionRuleConfig,
            provider_instance_ids: providerInstanceIds,
            excluded_provider_instance_ids: excludedProviderInstanceIds
          };
          updateMainInstanceSettingsMutation.mutate(
            {
              providerCode: instanceModalState.providerCode,
              auto_include_new_instances:
                modalMainInstance.auto_include_new_instances,
              expected_revision: modalMainInstance.revision,
              model_routing_policies: existingPolicy
                ? modalMainInstance.model_routing_policies.map((policy) =>
                    policy.model_id === modelId ? nextPolicy : policy
                  )
                : [...modalMainInstance.model_routing_policies, nextPolicy]
            },
            { onSuccess }
          );
        }}
        onToggleIncludedInMain={(instance, checked) => {
          updateInstanceInclusionMutation.mutate({
            instance,
            included_in_main: checked
          });
        }}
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
