import type { Dispatch, SetStateAction, RefObject } from 'react';

import type { useConsoleOperationAccess } from '../../../../../state/console-operation-access';
import { ModelProviderInstanceDrawer } from '../../../components/model-providers/ModelProviderInstanceDrawer';
import type { ModelProviderDrawerState } from './shared';
import type { useModelProviderData } from './use-model-provider-data';
import type { useModelProviderMutations } from './use-model-provider-mutations';

interface ModelProviderDrawerFlowProps {
  drawerState: ModelProviderDrawerState;
  setDrawerState: Dispatch<SetStateAction<ModelProviderDrawerState>>;
  drawerDraftInstanceIdRef: RefObject<string | null>;
  can: ReturnType<typeof useConsoleOperationAccess>;
  data: Pick<
    ReturnType<typeof useModelProviderData>,
    | 'drawerInstance'
    | 'drawerModelCatalog'
    | 'drawerCatalogEntry'
    | 'drawerDefaultIncludedInMain'
  >;
  mutations: Pick<
    ReturnType<typeof useModelProviderMutations>,
    | 'createMutation'
    | 'updateMutation'
    | 'previewMutation'
    | 'validateMutation'
    | 'usageMutation'
    | 'resetCreditCountMutation'
    | 'consumeResetCreditMutation'
    | 'authenticateMutation'
    | 'revealSecretMutation'
    | 'deleteMutation'
  >;
}

export function ModelProviderDrawerFlow({
  drawerState,
  setDrawerState,
  drawerDraftInstanceIdRef,
  can,
  data,
  mutations
}: ModelProviderDrawerFlowProps) {
  const {
    drawerInstance,
    drawerModelCatalog,
    drawerCatalogEntry,
    drawerDefaultIncludedInMain
  } = data;
  const {
    createMutation,
    updateMutation,
    previewMutation,
    validateMutation,
    usageMutation,
    resetCreditCountMutation,
    consumeResetCreditMutation,
    authenticateMutation,
    revealSecretMutation,
    deleteMutation
  } = mutations;
  const activeDrawerInstanceId =
    drawerInstance?.id ?? drawerDraftInstanceIdRef.current;

  async function discardDrawerDraft() {
    if (drawerState?.mode !== 'create' || !activeDrawerInstanceId) {
      setDrawerState(null);
      return;
    }

    if (!can('model_providers.instances.delete')) {
      drawerDraftInstanceIdRef.current = null;
      setDrawerState(null);
      return;
    }
    try {
      if (can('model_providers.instances.authenticate'))
        await authenticateMutation.mutateAsync({
          instanceId: activeDrawerInstanceId,
          operation: { type: 'cancel' }
        });
    } catch {
      // Deleting this isolated Draft remains the cleanup boundary even when
      // the provider no longer has a pending authorization to cancel.
    }

    await deleteMutation.mutateAsync(activeDrawerInstanceId);
    drawerDraftInstanceIdRef.current = null;
    setDrawerState(null);
  }
  return (
    <ModelProviderInstanceDrawer
      open={drawerState !== null}
      mode={drawerState?.mode ?? 'create'}
      catalogEntry={drawerCatalogEntry}
      instance={drawerInstance}
      cachedModelCatalog={drawerModelCatalog}
      defaultIncludedInMain={drawerDefaultIncludedInMain}
      submitting={createMutation.isPending || updateMutation.isPending}
      onClose={() => {
        if (drawerState?.mode === 'create' && activeDrawerInstanceId) {
          return discardDrawerDraft();
        }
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
        if (!drawerCatalogEntry || drawerState?.mode !== 'create') {
          throw new Error('missing provider catalog entry');
        }

        const draft = await createMutation.mutateAsync({
          installationId: drawerCatalogEntry.installation_id,
          display_name: values.display_name,
          included_in_main: values.included_in_main,
          configured_models: [],
          config: values.config
        });
        drawerDraftInstanceIdRef.current = draft.id;
        setDrawerState((current) =>
          current?.mode === 'create'
            ? { ...current, draftInstanceId: draft.id }
            : current
        );
        return authenticateMutation.mutateAsync({
          instanceId: draft.id,
          operation: values.operation
        });
      }}
      onSubmit={async (values) => {
        if (activeDrawerInstanceId) {
          await updateMutation.mutateAsync({
            instanceId: activeDrawerInstanceId,
            display_name: values.display_name,
            included_in_main: values.included_in_main,
            configured_models: values.configured_models,
            preview_token: values.preview_token,
            config: values.config
          });
          drawerDraftInstanceIdRef.current = null;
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
        drawerDraftInstanceIdRef.current = null;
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
  );
}
