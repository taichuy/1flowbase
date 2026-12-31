import type { ConsolePricingConditionalRule } from '../administration/billing';
import { apiFetch } from '../../transport';

export interface ConsoleModelProviderConfigField {
  endpoint_preview?: {
    prefix?: string;
    template: string;
    protocols?: Record<string, { prefix?: string; template: string }>;
    normalize_chat_path?: boolean;
    query_defaults?: Record<string, string>;
    version_query?: string;
  };
  key: string;
  field_type: string;
  label?: string | null;
  control?: string | null;
  required: boolean;
  advanced: boolean;
  description?: string | null;
  placeholder?: string | null;
  default_value?: unknown;
  options?: ConsolePluginFormOption[];
}

export interface ConsolePluginFormOption {
  label: string;
  value: unknown;
  description?: string;
  disabled?: boolean;
}

export interface ConsolePluginFormCondition {
  field: string;
  operator: string;
  value?: unknown;
  values: unknown[];
}

export interface ConsolePluginFormFieldSchema {
  key: string;
  label: string;
  type: string;
  control?: string;
  group?: string;
  order?: number;
  advanced?: boolean;
  required?: boolean;
  send_mode?: string;
  enabled_by_default?: boolean;
  description?: string;
  placeholder?: string;
  default_value?: unknown;
  min?: number;
  max?: number;
  step?: number;
  precision?: number;
  unit?: string;
  options: ConsolePluginFormOption[];
  visible_when: ConsolePluginFormCondition[];
  disabled_when: ConsolePluginFormCondition[];
}

export interface ConsolePluginFormSchema {
  schema_version: '1.0.0' | string;
  title?: string;
  description?: string;
  fields: ConsolePluginFormFieldSchema[];
}

export interface ConsoleProviderModelDescriptor {
  model_id: string;
  display_name: string;
  source: string;
  supports_streaming: boolean;
  supports_tool_call: boolean;
  supports_multimodal: boolean;
  context_window: number | null;
  max_output_tokens: number | null;
  provider_metadata: Record<string, unknown>;
}

export interface ConsoleModelProviderConfiguredModel {
  model_id: string;
  enabled: boolean;
  context_window_override_tokens: number | null;
  supports_multimodal?: boolean | null;
  pricing_provider_code?: string;
  pricing_model_id?: string;
}

export interface ConsoleModelProviderPricingTarget {
  provider_code: string;
  upstream_model_id: string;
  input_token_unit_size: number;
  input_token_unit_price: string;
  output_token_unit_size: number;
  output_token_unit_price: string;
  cache_hit_token_unit_size: number;
  cache_hit_token_unit_price: string;
  cache_write_token_unit_size: number;
  cache_write_token_unit_price: string;
  effective_from: string;
  effective_to: string | null;
  timezone: string;
  weekday_mask: number;
  local_time_start: string | null;
  local_time_end: string | null;
  rules: ConsolePricingConditionalRule[];
}

export type ConsoleModelProviderDistributionRule = string;

export type ConsoleModelProviderDistributionConfigValue =
  | { type: 'string'; value: string }
  | { type: 'integer'; value: number }
  | { type: 'boolean'; value: boolean };

export interface ConsoleModelProviderCatalogEntry {
  installation_id: string;
  provider_code: string;
  plugin_id: string;
  plugin_version: string;
  plugin_type: string;
  namespace: string;
  label_key: string;
  description_key: string | null;
  display_name: string;
  protocol: string;
  help_url: string | null;
  default_base_url: string | null;
  model_discovery_mode: string;
  supports_model_fetch_without_credentials: boolean;
  desired_state: string;
  availability_status: string;
  form_schema: ConsoleModelProviderConfigField[];
  auth?: ConsoleModelProviderAuthProjection;
  operational_capabilities: ConsoleModelProviderOperationalCapability[];
  predefined_models: ConsoleProviderModelDescriptor[];
}

export type ConsoleModelProviderOperationalCapability =
  | 'validate_config'
  | 'list_models'
  | 'usage_windows'
  | 'reset_credits'
  | string;

export interface ConsoleModelProviderAuthProjection {
  actions: ConsoleModelProviderAuthAction[];
}

export interface ConsoleModelProviderAuthAction {
  code: string;
  label: string;
  user_action_kinds: Array<'device_code' | 'paste_callback_url' | string>;
}

export type ConsoleModelProviderAuthOperation =
  | { type: 'begin'; action: string }
  | { type: 'poll' }
  | { type: 'submit'; value: string }
  | { type: 'cancel' };

export interface ConsoleModelProviderAuthUserAction {
  kind: 'device_code' | 'paste_callback_url' | string;
  open_url: string | null;
  user_code: string | null;
  expires_at: string | null;
  poll_interval_seconds: number | null;
  prompt: string | null;
}

export interface ConsoleAuthenticateModelProviderInstanceResult {
  instance: ConsoleModelProviderInstance;
  status: 'pending' | 'authorized' | 'failed' | 'cancelled';
  message: string | null;
  user_action: ConsoleModelProviderAuthUserAction | null;
}

export interface ConsoleModelProviderUsageWindow {
  limit_window_seconds: number;
  used_percent: number;
  reset_at: string | null;
}

export interface ConsoleModelProviderUsageWindowsResult {
  windows: ConsoleModelProviderUsageWindow[];
  queried_at: string;
}

export interface ConsoleModelProviderResetCreditCountResult {
  available_count: number;
}

export interface ConsumeConsoleModelProviderResetCreditInput {
  idempotency_key: string;
}

export interface ConsumeConsoleModelProviderResetCreditResult {
  consumed: boolean;
}

export type ConsoleModelProviderRequestLogStatus =
  | 'succeeded'
  | 'failed'
  | 'empty_response'
  | 'failed_after_first_token';

export interface ConsoleModelProviderRequestLog {
  attempt_id: string;
  flow_run_id: string;
  user_id: string | null;
  user_account: string | null;
  application_id: string | null;
  conversation_id: string | null;
  application_name: string;
  attempt_index: number;
  is_retry: boolean;
  retry_reason: string | null;
  provider_instance_id: string | null;
  provider_instance_display_name: string | null;
  provider_code: string;
  plugin_id: string | null;
  protocol: string;
  upstream_model_id: string;
  pricing_provider_code: string | null;
  pricing_model_id: string | null;
  total_cost: string | null;
  currency_code: string | null;
  billing_status: string | null;
  reasoning_effort: string | null;
  status: ConsoleModelProviderRequestLogStatus | string;
  error_code: string | null;
  failed_after_first_token: boolean;
  input_tokens: number | null;
  output_tokens: number | null;
  total_tokens: number | null;
  input_cache_hit_tokens: number | null;
  cache_write_tokens: number | null;
  input_cache_hit_rate: number | null;
  started_at: string;
  first_token_at: string | null;
  finished_at: string | null;
  time_to_first_token_ms: number | null;
  total_duration_ms: number | null;
}

export interface ConsoleModelProviderRequestLogsPage {
  items: ConsoleModelProviderRequestLog[];
  total_count: number;
  page: number;
  page_size: number;
}

export interface ConsoleModelProviderRequestLogsFilter {
  user_id?: string;
  application_name?: string;
  provider_instance_id?: string;
  model_id?: string;
  status?: string;
  zero_output_only?: boolean;
  started_after?: string;
  started_before?: string;
  page?: number;
  page_size?: number;
}

export interface DeleteConsoleModelProviderRequestLogsInput {
  attempt_ids: string[];
}

export interface DeleteConsoleModelProviderRequestLogsResult {
  deleted_count: number;
}

export interface ClearConsoleModelProviderRequestLogsBatchInput {
  continuation_token?: string;
}

export interface ClearConsoleModelProviderRequestLogsBatchResult {
  deleted_count: number;
  has_more: boolean;
  continuation_token: string;
}

export interface ConsoleModelProviderCatalogResponse {
  locale_meta: Record<string, unknown>;
  i18n_catalog: Record<string, unknown>;
  entries: ConsoleModelProviderCatalogEntry[];
}

export interface ConsoleModelProviderInstance {
  id: string;
  installation_id: string;
  provider_code: string;
  protocol: string;
  display_name: string;
  status: string;
  included_in_main: boolean;
  config_json: Record<string, unknown>;
  configured_models: ConsoleModelProviderConfiguredModel[];
  enabled_model_ids: string[];
  catalog_refresh_status: string | null;
  catalog_last_error_message: string | null;
  catalog_refreshed_at: string | null;
  model_count: number;
}

export interface CreateConsoleModelProviderInput {
  installation_id: string;
  display_name: string;
  included_in_main?: boolean;
  configured_models: ConsoleModelProviderConfiguredModel[];
  preview_token?: string | null;
  config: Record<string, unknown>;
}

export interface PreviewConsoleModelProviderModelsInput {
  installation_id?: string;
  instance_id?: string;
  config: Record<string, unknown>;
}

export interface PreviewConsoleModelProviderModelsResponse {
  models: ConsoleProviderModelDescriptor[];
  preview_token: string;
  expires_at: string;
}

export interface UpdateConsoleModelProviderInput {
  display_name: string;
  included_in_main?: boolean;
  configured_models: ConsoleModelProviderConfiguredModel[];
  preview_token?: string | null;
  config: Record<string, unknown>;
}

export interface ConsoleModelProviderMainInstance {
  provider_code: string;
  auto_include_new_instances: boolean;
  revision: number;
  model_routing_policies: ConsoleModelProviderMainModelRoutingPolicy[];
  distribution_rules?: ConsoleModelProviderDistributionRuleDefinition[];
}

export interface ConsoleModelProviderDistributionRuleDefinition {
  value: string;
  rule_id: string;
  rule_version: string;
  contract_version: string;
  display_name: string;
  config_fields: Array<{
    key: string;
    value_type: 'string' | 'integer' | 'boolean';
    required: boolean;
  }>;
}

export interface ConsoleModelProviderMainModelRoutingPolicy {
  model_id: string;
  distribution_rule: ConsoleModelProviderDistributionRule;
  distribution_rule_id?: string;
  distribution_rule_contract_version?: string;
  distribution_rule_config?: Record<
    string,
    ConsoleModelProviderDistributionConfigValue
  >;
  provider_instance_ids: string[];
  excluded_provider_instance_ids: string[];
}

export interface ConsoleValidateModelProviderResult {
  instance: ConsoleModelProviderInstance;
  output: Record<string, unknown>;
}

export interface ConsoleModelProviderModelCatalog {
  provider_instance_id: string;
  refresh_status: string;
  source: string;
  last_error_message: string | null;
  refreshed_at: string | null;
  models: ConsoleProviderModelDescriptor[];
}

export interface RevealConsoleModelProviderSecretResult {
  key: string;
  value: unknown;
}

export interface ConsoleModelProviderMainInstanceSummary {
  provider_code: string;
  auto_include_new_instances: boolean;
  group_count: number;
  model_count: number;
}

export interface ConsoleModelProviderOptionGroup {
  model_id: string;
  pricing_configured: boolean;
  distribution_rule: ConsoleModelProviderDistributionRule;
  model: ConsoleProviderModelDescriptor;
  targets: ConsoleModelProviderOptionTarget[];
}

export interface ConsoleModelProviderOptionTarget {
  source_instance_id: string;
  source_instance_display_name: string;
  routing_enabled: boolean;
  model: ConsoleProviderModelDescriptor;
}

export interface ConsoleModelProviderOption {
  provider_code: string;
  plugin_type: string;
  namespace: string;
  label_key: string;
  description_key: string | null;
  protocol: string;
  display_name: string;
  icon?: string | null;
  parameter_form: ConsolePluginFormSchema | null;
  main_instance: ConsoleModelProviderMainInstanceSummary;
  model_groups: ConsoleModelProviderOptionGroup[];
}

export interface ConsoleModelProviderOptions {
  locale_meta: Record<string, unknown>;
  i18n_catalog: Record<string, unknown>;
  providers: ConsoleModelProviderOption[];
  pricing_targets: ConsoleModelProviderPricingTarget[];
}

export interface DeleteConsoleModelProviderResult {
  deleted: boolean;
}

export interface ConsoleModelProviderCatalogFilter {
  locale?: string;
}

export interface UpdateConsoleModelProviderMainInstanceInput {
  auto_include_new_instances: boolean;
  expected_revision: number;
  model_routing_policies?: ConsoleModelProviderMainModelRoutingPolicy[];
}

function buildModelProviderCatalogPath(
  path: string,
  filter?: ConsoleModelProviderCatalogFilter
) {
  if (!filter?.locale) {
    return path;
  }

  const params = new URLSearchParams();
  params.set('locale', filter.locale);
  return `${path}?${params.toString()}`;
}

export function listConsoleModelProviderCatalog(
  filter?: ConsoleModelProviderCatalogFilter,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderCatalogResponse>({
    path: buildModelProviderCatalogPath(
      '/api/console/settings/model-providers/catalog',
      filter
    ),
    baseUrl
  });
}

export function listConsoleModelProviderInstances(baseUrl?: string) {
  return apiFetch<ConsoleModelProviderInstance[]>({
    path: '/api/console/settings/model-providers/instances',
    baseUrl
  });
}

export function createConsoleModelProviderInstance(
  input: CreateConsoleModelProviderInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderInstance>({
    path: '/api/console/settings/model-providers/instances',
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function previewConsoleModelProviderModels(
  input: PreviewConsoleModelProviderModelsInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<PreviewConsoleModelProviderModelsResponse>({
    path: '/api/console/settings/model-providers/preview-models',
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function updateConsoleModelProviderInstance(
  instanceId: string,
  input: UpdateConsoleModelProviderInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderInstance>({
    path: `/api/console/settings/model-providers/instances/${instanceId}`,
    method: 'PATCH',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function getConsoleModelProviderMainInstance(
  providerCode: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderMainInstance>({
    path: `/api/console/settings/model-providers/providers/${providerCode}/main-instance`,
    baseUrl
  });
}

export function updateConsoleModelProviderMainInstance(
  providerCode: string,
  input: UpdateConsoleModelProviderMainInstanceInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderMainInstance>({
    path: `/api/console/settings/model-providers/providers/${providerCode}/main-instance`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function validateConsoleModelProviderInstance(
  instanceId: string,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleValidateModelProviderResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/validate`,
    method: 'POST',
    csrfToken,
    baseUrl
  });
}

export function authenticateConsoleModelProviderInstance(
  instanceId: string,
  operation: ConsoleModelProviderAuthOperation,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleAuthenticateModelProviderInstanceResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/authenticate`,
    method: 'POST',
    body: { operation },
    csrfToken,
    baseUrl
  });
}

export function getConsoleModelProviderUsageWindows(
  instanceId: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderUsageWindowsResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/usage`,
    baseUrl
  });
}

export function getConsoleModelProviderResetCreditCount(
  instanceId: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderResetCreditCountResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/reset-credits`,
    baseUrl
  });
}

export function consumeConsoleModelProviderResetCredit(
  instanceId: string,
  input: ConsumeConsoleModelProviderResetCreditInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsumeConsoleModelProviderResetCreditResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/reset-credits/consume`,
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function getConsoleModelProviderModels(
  instanceId: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderModelCatalog>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/models`,
    baseUrl
  });
}

export function refreshConsoleModelProviderModels(
  instanceId: string,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ConsoleModelProviderModelCatalog>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/models/refresh`,
    method: 'POST',
    csrfToken,
    baseUrl
  });
}

export function revealConsoleModelProviderSecret(
  instanceId: string,
  key: string,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<RevealConsoleModelProviderSecretResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}/secrets/reveal`,
    method: 'POST',
    body: { key },
    csrfToken,
    baseUrl
  });
}

export function deleteConsoleModelProviderInstance(
  instanceId: string,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<DeleteConsoleModelProviderResult>({
    path: `/api/console/settings/model-providers/instances/${instanceId}`,
    method: 'DELETE',
    csrfToken,
    baseUrl
  });
}

export function listConsoleModelProviderOptions(baseUrl?: string) {
  return apiFetch<ConsoleModelProviderOptions>({
    path: '/api/console/model-providers/options',
    baseUrl
  });
}

export function listConsoleSettingsModelProviderOptions(baseUrl?: string) {
  return apiFetch<ConsoleModelProviderOptions>({
    path: '/api/console/settings/model-providers/options',
    baseUrl
  });
}

export function listConsoleModelProviderRequestLogs(
  filter: ConsoleModelProviderRequestLogsFilter = {},
  baseUrl?: string
) {
  const params = new URLSearchParams();
  Object.entries(filter).forEach(([key, value]) => {
    if (value !== undefined && value !== '' && value !== false) {
      params.set(key, String(value));
    }
  });
  const query = params.toString();
  return apiFetch<ConsoleModelProviderRequestLogsPage>({
    path: `/api/console/settings/model-providers/request-logs${query ? `?${query}` : ''}`,
    baseUrl
  });
}

export function deleteConsoleModelProviderRequestLogs(
  input: DeleteConsoleModelProviderRequestLogsInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<DeleteConsoleModelProviderRequestLogsResult>({
    path: '/api/console/settings/model-providers/request-logs',
    method: 'DELETE',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function clearConsoleModelProviderRequestLogsBatch(
  input: ClearConsoleModelProviderRequestLogsBatchInput,
  csrfToken: string,
  baseUrl?: string
) {
  return apiFetch<ClearConsoleModelProviderRequestLogsBatchResult>({
    path: '/api/console/settings/model-providers/request-logs/clear',
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}
