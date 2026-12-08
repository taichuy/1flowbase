import type { TFunction } from 'i18next';
import type {
  ConsolePluginFaultDomain,
  ConsolePluginQuarantineReasonCode
} from '@1flowbase/api-client';

export interface PluginQuarantineState {
  status?: string | null;
  desired_state?: string | null;
  artifact_status?: string | null;
  runtime_status?: string | null;
  availability_status?: string | null;
  quarantine_reason_code?: ConsolePluginQuarantineReasonCode | null;
  quarantine_fault_domain?: ConsolePluginFaultDomain | null;
  host_version_requirement?: string | null;
}

export function isPluginArtifactOperational(
  artifact: Pick<
    PluginQuarantineState,
    | 'artifact_status'
    | 'runtime_status'
    | 'availability_status'
    | 'quarantine_reason_code'
  >
): boolean {
  if (artifact.quarantine_reason_code) {
    return false;
  }
  if (artifact.artifact_status !== 'ready') {
    return false;
  }
  if (artifact.runtime_status === 'load_failed') {
    return false;
  }
  if (
    artifact.availability_status != null &&
    artifact.availability_status !== 'available'
  ) {
    return false;
  }
  return true;
}

export function pluginFaultDomainLabel(
  domain: ConsolePluginFaultDomain | null | undefined,
  t: TFunction<'settings'>
): string | null {
  switch (domain) {
    case 'node':
      return t('extension_market.quarantine_domain_node');
    case 'contract':
      return t('extension_market.quarantine_domain_contract');
    case 'graph':
      return t('extension_market.quarantine_domain_graph');
    default:
      return null;
  }
}

export function pluginQuarantineReasonText(
  reasonCode: ConsolePluginQuarantineReasonCode | null | undefined,
  t: TFunction<'settings'>,
  hostVersionRequirement?: string | null
): string | null {
  switch (reasonCode) {
    case 'artifact_missing':
      return t('extension_market.quarantine_reason_artifact_missing');
    case 'artifact_outdated':
      return t('extension_market.quarantine_reason_artifact_outdated');
    case 'artifact_mismatched':
      return t('extension_market.quarantine_reason_artifact_mismatched');
    case 'artifact_corrupted':
      return t('extension_market.quarantine_reason_artifact_corrupted');
    case 'manifest_incompatible':
      return t('extension_market.quarantine_reason_manifest_incompatible');
    case 'host_version_incompatible':
      return hostVersionRequirement
        ? t('extension_market.quarantine_reason_host_version_with_req', {
            requirement: hostVersionRequirement
          })
        : t('extension_market.quarantine_reason_host_version_incompatible');
    case 'authorization_missing':
      return t('extension_market.quarantine_reason_authorization_missing');
    case 'dependency_missing':
      return t('extension_market.quarantine_reason_dependency_missing');
    case 'dependency_cycle':
      return t('extension_market.quarantine_reason_dependency_cycle');
    case 'dependency_quarantined':
      return t('extension_market.quarantine_reason_dependency_quarantined');
    case 'resource_conflict':
      return t('extension_market.quarantine_reason_resource_conflict');
    case 'runtime_activation_failed':
      return t('extension_market.quarantine_reason_runtime_activation_failed');
    default:
      return null;
  }
}

export function isPluginQuarantinedState(state: PluginQuarantineState): boolean {
  if (state.status === 'uninstalled' || state.desired_state === 'disabled') {
    return false;
  }
  return Boolean(
    state.quarantine_reason_code ||
      state.runtime_status === 'load_failed' ||
      state.availability_status === 'load_failed' ||
      state.availability_status === 'install_incomplete'
  );
}
