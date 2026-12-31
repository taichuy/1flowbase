import { ApiClientError } from '../errors';
import { apiFetch } from '../transport';
import { apiUpload, type ApiUploadProgress } from '../transport/upload';
import type { ConsolePluginTask } from './administration/plugins';
import type {
  ConsoleMcpBundleImportReport,
  ConsoleMcpBundlePreview
} from './administration/mcp-management';

export type ConsoleExtensionSlotGroup =
  | 'model_provider'
  | 'gateway_network'
  | 'managed_service'
  | 'client_collector'
  | 'other';

export type ConsoleExtensionCategory =
  | 'agent-flow'
  | 'capability-plugins'
  | 'host-extensions'
  | 'i18n'
  | 'mcp'
  | 'runtime-extensions';

export type ConsoleInstalledExtensionCategoryFilter =
  | ConsoleExtensionCategory
  | 'plugins'
  | 'resources';

export type ConsoleExtensionApplicationAction =
  | 'none'
  | 'import_agent_flow'
  | 'import_mcp'
  | 'activate_i18n'
  | 'configure_model_provider';

export type ConsoleExtensionApplicationStatus =
  | 'not_required'
  | 'not_applied'
  | 'applied'
  | 'available';

export interface ConsoleExtensionWarning {
  code: string;
  message: string;
  overridable: boolean;
}

export type ConsolePluginFaultDomain = 'node' | 'contract' | 'graph';

export type ConsolePluginQuarantineReasonCode =
  | 'artifact_missing'
  | 'artifact_outdated'
  | 'artifact_mismatched'
  | 'artifact_corrupted'
  | 'manifest_incompatible'
  | 'host_version_incompatible'
  | 'authorization_missing'
  | 'dependency_missing'
  | 'dependency_cycle'
  | 'dependency_quarantined'
  | 'resource_conflict'
  | 'runtime_activation_failed';

export interface ConsoleInstalledExtensionVersion {
  contract_version: string | null;
  id: string;
  version: string;
  source_kind: string;
  trust_level: string;
  warnings: ConsoleExtensionWarning[];
  local_path: string | null;
  expected_checksum: string | null;
  local_checksum: string | null;
  signature_status: string;
  signature_algorithm: string | null;
  signing_key_id: string | null;
  status: string;
  is_current: boolean;
  desired_state: string | null;
  artifact_status: string | null;
  runtime_status: string | null;
  availability_status: string | null;
  last_error: string | null;
  quarantine_reason_code: ConsolePluginQuarantineReasonCode | null;
  quarantine_fault_domain: ConsolePluginFaultDomain | null;
  deletable: boolean;
  delete_reasons: string[];
  created_by: string;
  created_at: string;
  updated_at: string;
}

export interface ConsoleExtensionCompatibilityChallenge {
  reason: 'below_minimum_host_version';
  current_host_version: string;
  minimum_host_version: string;
}

export interface ConsoleExtensionRiskChallenge {
  warnings: ConsoleExtensionWarning[];
  compatibility: ConsoleExtensionCompatibilityChallenge | null;
}

export interface ConsoleInstalledExtension {
  os_isolation_mode: 'portable_env_only' | 'process_hardened' | null;
  contract_version: string | null;
  id: string;
  category: ConsoleExtensionCategory;
  catalog_id: string;
  organization: string;
  artifact_id: string;
  display_name: string | null;
  description: string | null;
  icon: string | null;
  protocol: string | null;
  plugin_type: string | null;
  slot_group: ConsoleExtensionSlotGroup | null;
  slot_codes: string[];
  host_version_requirement: string | null;
  settings_path: string | null;
  version: string;
  node_id: string;
  source_kind: string;
  trust_level: string;
  warnings: ConsoleExtensionWarning[];
  local_path: string | null;
  expected_checksum: string | null;
  local_checksum: string | null;
  signature_status: string;
  signature_algorithm: string | null;
  signing_key_id: string | null;
  status: string;
  is_current: boolean;
  desired_state: string | null;
  artifact_status: string | null;
  runtime_status: string | null;
  availability_status: string | null;
  last_error: string | null;
  quarantine_reason_code: ConsolePluginQuarantineReasonCode | null;
  quarantine_fault_domain: ConsolePluginFaultDomain | null;
  application_action: ConsoleExtensionApplicationAction;
  application_status: ConsoleExtensionApplicationStatus;
  created_by: string;
  created_at: string;
  updated_at: string;
  installed_versions: ConsoleInstalledExtensionVersion[];
}

export interface ConsoleInstalledExtensionPage {
  active_tasks: Record<string, string>;
  limit: number;
  total_entries: number;
  next_cursor: string | null;
  entries: ConsoleInstalledExtension[];
}

export interface ConsoleExtensionCatalogEntry {
  category: ConsoleExtensionCategory;
  id: string;
  name: string;
  organization: string;
  artifact: string;
  version: string;
  description: string;
  host_version_requirement: string;
  source: Record<string, unknown>;
  signature: Record<string, unknown> | null;
  checksum: string | null;
  download_locator: Record<string, unknown>;
  catalog_page: number;
  catalog_source: string;
  current_version: string | null;
  installation_status: string;
  artifact_kind: string | null;
  installation_source: string | null;
  extension_installation_id: string | null;
  builtin_template_id: string | null;
  trust: string;
  warnings: ConsoleExtensionWarning[];
  compatibility: ConsoleExtensionCompatibilityChallenge | null;
  slot_group: ConsoleExtensionSlotGroup | null;
  slot_codes: string[];
  keywords: string[];
  mcp_instances: ConsoleMcpExtensionTemplateInstance[];
}

export interface ConsoleMcpExtensionTemplateInstance {
  instance_id: string;
  name: string;
  description_short: string | null;
  workspace_status: 'applied' | 'missing' | 'modified';
}

export interface ConsoleExtensionCatalogPage {
  category: ConsoleExtensionCategory;
  freshness: 'fresh' | 'stale';
  catalog_page: string;
  catalog_page_number: number;
  catalog_page_checksum: string;
  catalog_page_locator: string;
  limit: number;
  next_cursor: string | null;
  total_entries: number;
  entries: ConsoleExtensionCatalogEntry[];
}

export interface ConsoleExtensionUpdateItem {
  catalog_id: string;
  current_version: string;
  latest_version: string | null;
  status: 'current' | 'update_available' | 'unknown_error';
}

export interface ConsoleExtensionUpdateResponse {
  category: ConsoleExtensionCategory;
  items: ConsoleExtensionUpdateItem[];
}

export interface ConsoleExtensionRiskOverride {
  reason: string;
  acknowledged_warnings: string[];
}

export interface ConsoleExtensionCompatibilityOverride {
  reason: 'below_minimum_host_version';
  acknowledged_current_host_version: string;
  acknowledged_minimum_host_version: string;
}

export interface ConsoleExtensionInstallResponse {
  installation: ConsoleInstalledExtension;
  local_artifact_was_present: boolean;
  node_plugin_installation_id: string | null;
  application_action: ConsoleExtensionApplicationAction;
  application_status: ConsoleExtensionApplicationStatus;
}

export type ConsoleMcpExtensionConflictResolution = 'keep_existing';

export interface ConsoleInstalledMcpExtensionApplyOptions {
  instance_id?: string;
  conflict_resolution?: ConsoleMcpExtensionConflictResolution;
  integrity_override?: ConsoleExtensionRiskOverride;
}

export interface ConsoleInstalledMcpExtensionPreview {
  extension_installation_id: string;
  artifact_installation_status: 'installed';
  workspace_application_status:
    | 'imported'
    | 'already_present'
    | 'ready_to_import'
    | 'confirmation_required';
  required_conflict_resolution: ConsoleMcpExtensionConflictResolution | null;
  integrity_warnings: ConsoleExtensionWarning[];
  required_integrity_override: ConsoleExtensionRiskChallenge | null;
  preview: ConsoleMcpBundlePreview;
}

export interface ConsoleInstalledMcpExtensionImport {
  extension_installation_id: string;
  artifact_installation_status: 'installed';
  workspace_application_status:
    | 'imported'
    | 'partially_imported'
    | 'not_imported';
  integrity_warnings: ConsoleExtensionWarning[];
  import_report: ConsoleMcpBundleImportReport;
}

export interface ConsoleBuiltinMcpTemplatePreview {
  builtin_template_id: string;
  workspace_application_status: 'already_present' | 'ready_to_import';
  preview: ConsoleMcpBundlePreview;
}

export interface ConsoleBuiltinMcpTemplateImport {
  builtin_template_id: string;
  workspace_application_status:
    | 'imported'
    | 'partially_imported'
    | 'not_imported';
  import_report: ConsoleMcpBundleImportReport;
}

interface ConsoleInstalledMcpExtensionConflictErrorBody {
  status: number;
  code: 'mcp_bundle_conflict_confirmation_required';
  message: string;
  extension_installation_id: string;
  artifact_installation_status: 'installed';
  workspace_application_status: 'not_imported';
  required_conflict_resolution: ConsoleMcpExtensionConflictResolution;
  integrity_warnings: ConsoleExtensionWarning[];
  preview: ConsoleMcpBundlePreview;
}

export interface ConsoleInstalledMcpExtensionIntegrityChallengeErrorBody {
  status: number;
  code: 'mcp_bundle_integrity_confirmation_required';
  message: string;
  extension_installation_id: string;
  artifact_installation_status: 'installed';
  workspace_application_status: 'not_imported';
  integrity_warnings: ConsoleExtensionWarning[];
  required_integrity_override: ConsoleExtensionRiskChallenge;
  preview: ConsoleMcpBundlePreview;
}

export interface ConsoleExtensionUploadMetadata {
  category?: ConsoleExtensionCategory;
  organization?: string;
  artifact_id?: string;
  version?: string;
}

interface ConsoleExtensionRiskChallengeErrorBody {
  status: number;
  code: 'extension_risk_confirmation_required';
  message: string;
  risk_challenge: ConsoleExtensionRiskChallenge;
}

const BASE = '/api/console/settings/extension-center';

export interface ConsoleInstalledExtensionFilter {
  tasks_only?: boolean;
  locale?: string;
  q?: string;
  slot_code?: string;
  source_kind?: string;
}

export function listConsoleInstalledExtensions(
  cursor?: string,
  limit = 20,
  category?: ConsoleInstalledExtensionCategoryFilter,
  filters?: ConsoleInstalledExtensionFilter
) {
  const query = new URLSearchParams({ limit: String(limit) });
  if (filters?.tasks_only) query.set('tasks_only', 'true');
  if (cursor) query.set('cursor', cursor);
  if (category) query.set('category', category);
  if (filters?.q) query.set('q', filters.q);
  if (filters?.slot_code) query.set('slot_code', filters.slot_code);
  if (filters?.source_kind) query.set('source_kind', filters.source_kind);
  return apiFetch<ConsoleInstalledExtensionPage>({
    path: `${BASE}/installed?${query.toString()}`,
    headers: filters?.locale
      ? { 'x-1flowbase-locale': filters.locale }
      : undefined
  });
}

export function selectConsoleInstalledExtension(
  installationId: string,
  csrfToken: string
) {
  return apiFetch<ConsoleInstalledExtension>({
    path: `${BASE}/installed/${encodeURIComponent(installationId)}/select`,
    method: 'POST',
    csrfToken
  });
}

export function enableConsoleInstalledExtension(
  installationId: string,
  csrfToken: string
) {
  return apiFetch<ConsolePluginTask>({
    path: `${BASE}/installed/${encodeURIComponent(installationId)}/enable`,
    method: 'POST',
    csrfToken
  });
}

export function disableConsoleInstalledExtension(
  installationId: string,
  csrfToken: string
) {
  return apiFetch<ConsolePluginTask>({
    path: `${BASE}/installed/${encodeURIComponent(installationId)}/disable`,
    method: 'POST',
    csrfToken
  });
}

export function deleteConsoleInstalledExtension(
  installationId: string,
  csrfToken: string,
  options?: { scope?: 'version' }
) {
  const query = options?.scope
    ? `?scope=${encodeURIComponent(options.scope)}`
    : '';
  return apiFetch<ConsoleInstalledExtension>({
    path: `${BASE}/installed/${encodeURIComponent(installationId)}${query}`,
    method: 'DELETE',
    csrfToken
  });
}

export function deleteConsoleInstalledExtensionVersion(
  installationId: string,
  csrfToken: string
) {
  return deleteConsoleInstalledExtension(installationId, csrfToken, {
    scope: 'version'
  });
}

export function listConsoleExtensionCatalog(
  category: ConsoleExtensionCategory,
  {
    slot_code,
    q,
    limit = 20,
    cursor,
    refresh
  }: {
    slot_code?: string;
    q?: string;
    limit?: number;
    cursor?: string;
    refresh?: boolean;
  } = {}
) {
  const query = new URLSearchParams();
  if (slot_code) query.set('slot_code', slot_code);
  if (q) query.set('q', q);
  query.set('limit', String(limit));
  if (cursor) query.set('cursor', cursor);
  if (refresh) query.set('refresh', 'true');
  return apiFetch<ConsoleExtensionCatalogPage>({
    path: `${BASE}/catalog/${category}?${query.toString()}`
  });
}

export function getConsoleExtensionCatalogEntry(
  category: ConsoleExtensionCategory,
  catalogId: string
) {
  return apiFetch<ConsoleExtensionCatalogEntry>({
    path: `${BASE}/catalog/${category}/${encodeURIComponent(catalogId)}`
  });
}

export function checkConsoleExtensionUpdates(
  input: {
    category: ConsoleExtensionCategory;
    items: Array<{
      catalog_id: string;
      current_version: string;
      installed_versions: string[];
    }>;
  },
  csrfToken: string
) {
  return apiFetch<ConsoleExtensionUpdateResponse>({
    path: `${BASE}/update-check`,
    method: 'POST',
    body: input,
    csrfToken
  });
}

export function installConsoleExtension(
  input: {
    category: ConsoleExtensionCategory;
    catalog_id: string;
    version: string;
    compatibility_override?: ConsoleExtensionCompatibilityOverride;
    risk_override?: ConsoleExtensionRiskOverride;
  },
  csrfToken: string,
  update = false,
  baseUrl?: string
) {
  return apiFetch<ConsoleExtensionInstallResponse>({
    path: `${BASE}/${update ? 'update' : 'install'}`,
    baseUrl,
    method: 'POST',
    body: input,
    csrfToken
  });
}

export function uploadConsoleExtension(
  file: File,
  metadata: ConsoleExtensionUploadMetadata,
  csrfToken: string,
  overrides: {
    compatibility_override?: ConsoleExtensionCompatibilityOverride;
    risk_override?: ConsoleExtensionRiskOverride;
  } = {},
  onUploadProgress?: (progress: ApiUploadProgress) => void
) {
  const formData = new FormData();
  formData.append('file', file);
  if (metadata.category) formData.append('category', metadata.category);
  if (metadata.organization) {
    formData.append('organization', metadata.organization);
  }
  if (metadata.artifact_id) {
    formData.append('artifact_id', metadata.artifact_id);
  }
  if (metadata.version) {
    formData.append('version', metadata.version);
  }
  if (overrides.compatibility_override) {
    formData.append(
      'compatibility_override',
      JSON.stringify(overrides.compatibility_override)
    );
  }
  if (overrides.risk_override) {
    formData.append('risk_override', JSON.stringify(overrides.risk_override));
  }

  if (onUploadProgress) {
    return apiUpload<ConsoleExtensionInstallResponse>({
      path: `${BASE}/install-upload`,
      rawBody: formData,
      csrfToken,
      onUploadProgress
    });
  }
  return apiFetch<ConsoleExtensionInstallResponse>({
    path: `${BASE}/install-upload`,
    method: 'POST',
    rawBody: formData,
    contentType: null,
    csrfToken
  });
}

export function previewConsoleInstalledMcpExtension(
  extension_installation_id: string,
  csrfToken: string,
  options: Pick<ConsoleInstalledMcpExtensionApplyOptions, 'instance_id'> = {}
) {
  return apiFetch<ConsoleInstalledMcpExtensionPreview>({
    path: '/api/console/mcp/bundles/preview-official',
    method: 'POST',
    body: { extension_installation_id, ...options },
    csrfToken
  });
}

export function applyConsoleInstalledMcpExtension(
  extension_installation_id: string,
  csrfToken: string,
  options: ConsoleInstalledMcpExtensionApplyOptions = {}
) {
  return apiFetch<ConsoleInstalledMcpExtensionImport>({
    path: '/api/console/mcp/bundles/import-official',
    method: 'POST',
    body: {
      extension_installation_id,
      ...options
    },
    csrfToken
  });
}

export function previewConsoleBuiltinMcpTemplate(
  builtin_template_id: string,
  instance_id: string,
  csrfToken: string
) {
  return apiFetch<ConsoleBuiltinMcpTemplatePreview>({
    path: '/api/console/mcp/bundles/preview-official',
    method: 'POST',
    body: { builtin_template_id, instance_id },
    csrfToken
  });
}

export function applyConsoleBuiltinMcpTemplate(
  builtin_template_id: string,
  instance_id: string,
  csrfToken: string
) {
  return apiFetch<ConsoleBuiltinMcpTemplateImport>({
    path: '/api/console/mcp/bundles/import-official',
    method: 'POST',
    body: { builtin_template_id, instance_id },
    csrfToken
  });
}

export function getConsoleInstalledMcpExtensionIntegrityChallenge(
  error: unknown
): ConsoleInstalledMcpExtensionIntegrityChallengeErrorBody | null {
  if (!(error instanceof ApiClientError) || error.status !== 409) return null;
  if (!error.body || typeof error.body !== 'object') return null;
  const body =
    error.body as Partial<ConsoleInstalledMcpExtensionIntegrityChallengeErrorBody>;
  return body.code === 'mcp_bundle_integrity_confirmation_required' &&
    body.required_integrity_override &&
    Array.isArray(body.integrity_warnings) &&
    body.preview
    ? (body as ConsoleInstalledMcpExtensionIntegrityChallengeErrorBody)
    : null;
}

export function getConsoleInstalledMcpExtensionConflict(
  error: unknown
): ConsoleInstalledMcpExtensionConflictErrorBody | null {
  if (!(error instanceof ApiClientError) || error.status !== 409) return null;
  if (!error.body || typeof error.body !== 'object') return null;
  const body =
    error.body as Partial<ConsoleInstalledMcpExtensionConflictErrorBody>;
  return body.code === 'mcp_bundle_conflict_confirmation_required' &&
    body.required_conflict_resolution === 'keep_existing' &&
    body.preview
    ? (body as ConsoleInstalledMcpExtensionConflictErrorBody)
    : null;
}

export function getConsoleExtensionRiskChallenge(
  error: unknown
): ConsoleExtensionRiskChallenge | null {
  if (!(error instanceof ApiClientError) || error.status !== 409) return null;
  if (!error.body || typeof error.body !== 'object') return null;

  const body = error.body as Partial<ConsoleExtensionRiskChallengeErrorBody>;
  return body.code === 'extension_risk_confirmation_required' &&
    body.risk_challenge &&
    Array.isArray(body.risk_challenge.warnings)
    ? body.risk_challenge
    : null;
}
