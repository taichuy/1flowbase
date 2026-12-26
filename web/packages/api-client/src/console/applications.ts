import type {
  ConsoleWorkflowExtensionHttpMethod,
  ConsoleWorkflowExtensionResponseMode
} from '../application-public-api';
import { apiFetch, apiFetchVoid } from '../transport';

export type ConsoleApplicationType = 'agent_flow' | 'workflow' | 'agent_logs';
export type ConsoleWorkflowTriggerType = 'extension' | 'schedule' | 'event';
export type CreateConsoleWorkflowTriggerConfig =
  | {
      cron: string;
      timezone?: string;
      input_payload: unknown;
    }
  | {
      subpath: string;
      http_method: ConsoleWorkflowExtensionHttpMethod;
      response_mode: ConsoleWorkflowExtensionResponseMode;
    };

export interface ConsoleApplicationTag {
  id: string;
  name: string;
}

export interface ConsoleApplicationTagCatalogEntry extends ConsoleApplicationTag {
  application_count: number;
}

export interface ConsoleApplicationTypeOption {
  value: ConsoleApplicationType;
  label: string;
}

export interface ConsoleWorkflowTriggerTypeOption {
  value: ConsoleWorkflowTriggerType;
  label: string;
}

export interface ConsoleApplicationCollector {
  collector_code: string;
  source_client: string;
  display_name: string;
  icon: string | null;
  description: string;
  version: string;
  execution_target: 'client';
  catalog_id: string;
  category: 'runtime-extensions';
  installation_status: 'not_installed' | 'installed' | 'missing';
  installed_version: string | null;
  extension_installation_id: string | null;
  installable: boolean;
  can_install: boolean;
  can_update: boolean;
  asset_base_url: string | null;
  documentation_url: string | null;
  shell_installer_url: string | null;
  powershell_installer_url: string | null;
}

export interface ConsoleApplicationKindOption {
  value: string;
  label: string;
  application_type: ConsoleApplicationType;
  workflow_trigger_type: ConsoleWorkflowTriggerType | null;
}

export interface ConsoleApplicationCatalog {
  kinds: ConsoleApplicationKindOption[];
  collectors: ConsoleApplicationCollector[];
  types: ConsoleApplicationTypeOption[];
  workflow_triggers: ConsoleWorkflowTriggerTypeOption[];
  tags: ConsoleApplicationTagCatalogEntry[];
}

export interface ConsoleApplicationSummary {
  id: string;
  application_type: ConsoleApplicationType;
  name: string;
  description: string;
  icon: string | null;
  icon_type: string | null;
  icon_background: string | null;
  created_by: string;
  updated_at: string;
  tags: ConsoleApplicationTag[];
}

export type ConsoleApplicationPublicationStatus =
  | 'published'
  | 'unpublished'
  | 'not_applicable';

export interface ConsoleApplicationDeletionStatus {
  lifecycle_state: 'active' | 'deleting' | 'delete_paused';
  deletion_total_units: number;
  deletion_completed_units: number;
}

export interface ConsoleApplicationManagementItem extends ConsoleApplicationDeletionStatus {
  id: string;
  application_type: ConsoleApplicationType;
  workflow_trigger_type: ConsoleWorkflowTriggerType | null;
  name: string;
  description: string;
  icon: string | null;
  icon_type: string | null;
  icon_background: string | null;
  created_by: string;
  created_by_display_name: string;
  created_at: string;
  updated_at: string;
  tags: ConsoleApplicationTag[];
  publication_status: ConsoleApplicationPublicationStatus;
  api_enabled: boolean;
}

export interface ConsoleApplicationManagementPage {
  items: ConsoleApplicationManagementItem[];
  total: number;
  page: number;
  page_size: number;
}

export interface ConsoleApplicationManagementQuery {
  page?: number;
  page_size?: number;
  filter?: Record<string, unknown>;
  sort?: string;
}

export interface ConsoleApplicationSections {
  orchestration: {
    status: string;
    subject_kind: string;
    subject_status: string;
    current_subject_id: string | null;
    current_draft_id: string | null;
  };
  api: {
    status: 'active' | 'planned' | 'available' | 'unavailable';
    credential_kind:
      | 'application_api_key'
      | 'user_or_public'
      | 'not_applicable';
    invoke_routing_mode:
      | 'api_key_bound_application'
      | 'published_workflow_operation'
      | 'not_available';
    invoke_path_template: string | null;
    api_capability_status:
      | 'enabled'
      | 'disabled'
      | 'not_published'
      | 'available'
      | 'unavailable';
    credentials_status:
      | 'configured'
      | 'missing'
      | 'not_required'
      | 'not_applicable';
  };
  logs: {
    status: string;
    runs_capability_status: string;
    run_object_kind: string;
    log_retention_status: string;
  };
  monitoring: {
    status: string;
    metrics_capability_status: string;
    metrics_object_kind: string;
    tracing_config_status: string;
  };
}

export interface ConsoleApplicationDetail extends ConsoleApplicationSummary {
  workflow_trigger_type: ConsoleWorkflowTriggerType | null;
  sections: ConsoleApplicationSections;
}

export interface ConsoleApplicationEnvironmentVariable {
  name: string;
  value_type: string;
  value: unknown;
  description: string;
  updated_at: string;
}

export interface CreateConsoleApplicationInput {
  application_type: ConsoleApplicationType;
  workflow_trigger_type?: ConsoleWorkflowTriggerType | null;
  workflow_trigger_config?: CreateConsoleWorkflowTriggerConfig | null;
  name: string;
  description: string;
  icon: string | null;
  icon_type: string | null;
  icon_background: string | null;
}

export interface UpdateConsoleApplicationInput {
  name: string;
  description: string;
  tag_ids: string[];
  icon?: string;
  icon_type?: string;
  icon_background?: string;
}

export interface CreateConsoleApplicationTagInput {
  name: string;
}

export interface ReplaceConsoleApplicationEnvironmentVariablesInput {
  variables: Array<{
    name: string;
    value_type: string;
    value: unknown;
    description: string;
  }>;
}

export function listConsoleApplications(
  baseUrl?: string
): Promise<ConsoleApplicationSummary[]> {
  return apiFetch<ConsoleApplicationSummary[]>({
    path: '/api/console/applications',
    baseUrl
  });
}

export function listConsoleApplicationManagement(
  query: ConsoleApplicationManagementQuery = {},
  baseUrl?: string
): Promise<ConsoleApplicationManagementPage> {
  const searchParams = new URLSearchParams();
  if (query.page !== undefined) {
    searchParams.set('page', String(query.page));
  }
  if (query.page_size !== undefined) {
    searchParams.set('page_size', String(query.page_size));
  }
  if (query.filter !== undefined) {
    searchParams.set('filter', JSON.stringify(query.filter));
  }
  if (query.sort !== undefined) {
    searchParams.set('sort', query.sort);
  }
  const queryString = searchParams.toString();

  return apiFetch<ConsoleApplicationManagementPage>({
    path: `/api/console/settings/applications${queryString ? `?${queryString}` : ''}`,
    baseUrl
  });
}

export function getConsoleApplicationCatalog(
  baseUrl?: string,
  scope?: 'basic' | 'collectors'
): Promise<ConsoleApplicationCatalog> {
  return apiFetch<ConsoleApplicationCatalog>({
    path: scope
      ? `/api/console/applications/catalog?scope=${scope}`
      : '/api/console/applications/catalog',
    baseUrl
  });
}

export function createConsoleApplication(
  input: CreateConsoleApplicationInput,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleApplicationDetail> {
  return apiFetch<ConsoleApplicationDetail>({
    path: '/api/console/applications',
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function getConsoleApplication(
  applicationId: string,
  baseUrl?: string
): Promise<ConsoleApplicationDetail> {
  return apiFetch<ConsoleApplicationDetail>({
    path: `/api/console/applications/${applicationId}`,
    baseUrl
  });
}

export function updateConsoleApplication(
  applicationId: string,
  input: UpdateConsoleApplicationInput,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleApplicationDetail> {
  return apiFetch<ConsoleApplicationDetail>({
    path: `/api/console/applications/${applicationId}`,
    method: 'PATCH',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function deleteConsoleApplication(
  applicationId: string,
  csrfToken: string,
  baseUrl?: string
): Promise<void> {
  return apiFetchVoid({
    path: `/api/console/applications/${applicationId}`,
    method: 'DELETE',
    csrfToken,
    baseUrl
  });
}

export function stopApplicationDeletion(
  applicationId: string,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleApplicationDeletionStatus> {
  return apiFetch({
    path: `/api/console/applications/${applicationId}/deletion/stop`,
    method: 'POST',
    csrfToken,
    baseUrl
  });
}

export function resumeApplicationDeletion(
  applicationId: string,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleApplicationDeletionStatus> {
  return apiFetch({
    path: `/api/console/applications/${applicationId}/deletion/resume`,
    method: 'POST',
    csrfToken,
    baseUrl
  });
}

export function listConsoleApplicationEnvironmentVariables(
  applicationId: string,
  baseUrl?: string
): Promise<ConsoleApplicationEnvironmentVariable[]> {
  return apiFetch<ConsoleApplicationEnvironmentVariable[]>({
    path: `/api/console/applications/${applicationId}/environment-variables`,
    baseUrl
  });
}

export function replaceConsoleApplicationEnvironmentVariables(
  applicationId: string,
  input: ReplaceConsoleApplicationEnvironmentVariablesInput,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleApplicationEnvironmentVariable[]> {
  return apiFetch<ConsoleApplicationEnvironmentVariable[]>({
    path: `/api/console/applications/${applicationId}/environment-variables`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function createConsoleApplicationTag(
  input: CreateConsoleApplicationTagInput,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleApplicationTagCatalogEntry> {
  return apiFetch<ConsoleApplicationTagCatalogEntry>({
    path: '/api/console/applications/tags',
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}

export interface ReplaceConsoleWorkflowEventTriggerInput {
  source?: import('./events').EventSourceSelection;
  /** @deprecated Listener activation is owned by application publication/enabled state. */
  // @field-contract-compat source=application_publication.api_enabled alias=enabled remove_by=2027-02-08
  enabled?: boolean;
  contract_id: string;
  trigger_phase: import('./events').EventTriggerPhase;
  input_mapping: Record<string, string>;
}
export interface ConsoleWorkflowEventTrigger extends ReplaceConsoleWorkflowEventTriggerInput {
  /** Legacy configuration flag, not effective listening state. */
  enabled: boolean;
  id: string;
  workspace_id: string;
  application_id: string;
  updated_by: string;
  updated_at: string;
}
export function getConsoleWorkflowEventTrigger(
  applicationId: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleWorkflowEventTrigger | null>({
    path: `/api/console/applications/${encodeURIComponent(applicationId)}/workflow-event-trigger`,
    baseUrl
  });
}
export function replaceConsoleWorkflowEventTrigger(
  applicationId: string,
  body: ReplaceConsoleWorkflowEventTriggerInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleWorkflowEventTrigger>({
    path: `/api/console/applications/${encodeURIComponent(applicationId)}/workflow-event-trigger`,
    method: 'PUT',
    body,
    csrfToken,
    baseUrl
  });
}
