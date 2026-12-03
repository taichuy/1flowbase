import type { Dispatch, SetStateAction } from 'react';

import { ModelProviderInstancesModal } from '../../../components/model-providers/ModelProviderInstancesModal';
import type {
  ModelProviderDrawerState,
  ModelProviderInstanceModalState,
  RecentVersionSwitchNotice
} from './shared';
import type { useModelProviderData } from './use-model-provider-data';
import type { useModelProviderMutations } from './use-model-provider-mutations';

interface ModelProviderInstancesFlowProps {
  instanceModalState: ModelProviderInstanceModalState;
  recentVersionSwitchNotice: RecentVersionSwitchNotice;
  setInstanceModalState: Dispatch<
    SetStateAction<ModelProviderInstanceModalState>
  >;
  setRecentVersionSwitchNotice: Dispatch<
    SetStateAction<RecentVersionSwitchNotice>
  >;
  setDrawerState: Dispatch<SetStateAction<ModelProviderDrawerState>>;
  data: Pick<
    ReturnType<typeof useModelProviderData>,
    | 'modalInstances'
    | 'modalCatalogEntry'
    | 'modalProviderOption'
    | 'mainInstanceQuery'
  >;
  mutations: Pick<
    ReturnType<typeof useModelProviderMutations>,
    | 'updateInstanceInclusionMutation'
    | 'updateMainInstanceSettingsMutation'
    | 'validateMutation'
    | 'refreshMutation'
    | 'deleteMutation'
  >;
}

export function ModelProviderInstancesFlow({
  instanceModalState,
  recentVersionSwitchNotice,
  setInstanceModalState,
  setRecentVersionSwitchNotice,
  setDrawerState,
  data,
  mutations
}: ModelProviderInstancesFlowProps) {
  const {
    modalInstances,
    modalCatalogEntry,
    modalProviderOption,
    mainInstanceQuery
  } = data;
  const {
    updateInstanceInclusionMutation,
    updateMainInstanceSettingsMutation,
    validateMutation,
    refreshMutation,
    deleteMutation
  } = mutations;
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

  return (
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
  );
}
