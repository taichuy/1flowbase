import { apiFetch, apiFetchVoid } from '../../transport';

export interface ConsoleRole {
  code: string;
  name: string;
  introduction: string;
  scope_kind: 'system' | 'workspace';
  is_builtin: boolean;
  is_editable: boolean;
  auto_grant_new_permissions: boolean;
  is_default_member_role: boolean;
  permission_codes: string[];
}

export interface ConsoleRolePermissions {
  role_code: string;
  permission_codes: string[];
}

export type ConsolePolicyGroupKind = 'settings_feature' | 'plugin' | 'other';
export type ConsolePolicyStrategy = 'full' | 'custom';
export type ConsolePolicyRowScope = 'disabled' | 'own' | 'scope_all';
export type ConsolePolicyCatalogLocale = 'zh_Hans' | 'en_US';

export interface ConsolePolicyCatalogOption<TValue extends string = string> {
  value: TValue;
  label: string;
  description: string;
}

export interface ConsolePolicyOperationSimpleAuthorization {
  kind: 'simple';
}

export interface ConsolePolicyOperationResourceActionAuthorization {
  kind: 'resource_action';
  resource_code: string;
  action_code: string;
}

export type ConsolePolicyOperationAuthorization =
  | ConsolePolicyOperationSimpleAuthorization
  | ConsolePolicyOperationResourceActionAuthorization;

export interface ConsolePolicyCatalogSimpleFullProfile {
  kind: 'simple';
  enabled: boolean;
}

export interface ConsolePolicyCatalogRowFullProfile {
  kind: 'row';
  scope: ConsolePolicyRowScope;
}

export type ConsolePolicyCatalogFullProfile =
  | ConsolePolicyCatalogSimpleFullProfile
  | ConsolePolicyCatalogRowFullProfile;

export interface ConsolePolicyCatalogRoute {
  method: string;
  path: string;
}

export interface ConsolePolicyCatalogOperation {
  operation_id: string;
  summary: string;
  description: string;
  order: number;
  route: ConsolePolicyCatalogRoute;
  full_profile: ConsolePolicyCatalogFullProfile;
  allowed_row_scopes: ConsolePolicyCatalogOption<ConsolePolicyRowScope>[];
  authorization: ConsolePolicyOperationAuthorization;
}

export interface ConsolePolicyCatalogGroup {
  kind: ConsolePolicyGroupKind;
  group_id: string;
  settings_feature_id: string | null;
  label: string;
  description: string;
  operations: ConsolePolicyCatalogOperation[];
}

export interface ConsolePolicyCatalogResourceAction {
  action_code: string;
  label: string;
  description: string;
}

export interface ConsolePolicyCatalogResource {
  resource_code: string;
  label: string;
  description: string;
  actions: ConsolePolicyCatalogResourceAction[];
}

export interface ConsolePolicyCatalog {
  schema_version: string;
  locale: ConsolePolicyCatalogLocale;
  settings_order_revision: number;
  group_strategy_options: ConsolePolicyCatalogOption<ConsolePolicyStrategy>[];
  groups: ConsolePolicyCatalogGroup[];
  resources: ConsolePolicyCatalogResource[];
}

export interface ReplaceConsoleSettingsOrderInput {
  expected_revision: number;
  group_ids: string[];
}

export interface ConsoleRoleConsolePolicySimpleOperation {
  operation_id: string;
  kind: 'simple';
  enabled: boolean;
}

export interface ConsoleRoleConsolePolicyRowOperation {
  operation_id: string;
  kind: 'row';
  scope: ConsolePolicyRowScope;
}

export type ConsoleRoleConsolePolicyOperation =
  | ConsoleRoleConsolePolicySimpleOperation
  | ConsoleRoleConsolePolicyRowOperation;

export interface ConsoleRoleConsolePolicyGroup {
  kind: ConsolePolicyGroupKind;
  group_id: string;
  enabled: boolean;
  strategy: ConsolePolicyStrategy;
  operations: ConsoleRoleConsolePolicyOperation[];
}

export interface ConsoleRoleConsolePolicy {
  role_code: string;
  groups: ConsoleRoleConsolePolicyGroup[];
}

export type ReplaceConsoleRoleConsolePolicyInput = Pick<
  ConsoleRoleConsolePolicy,
  'groups'
>;

export interface ConsoleRoleFrontstageRouteNode {
  id: string;
  kind: 'group' | 'page' | 'tab';
  title: string | null;
  slug: string | null;
  children: ConsoleRoleFrontstageRouteNode[];
}

export interface ConsoleRoleFrontstageRoutes {
  role_code: string;
  checked_page_ids: string[];
  checked_tab_ids: string[];
  tree: ConsoleRoleFrontstageRouteNode[];
}

export interface ReplaceConsoleRoleFrontstageRoutesInput {
  page_ids: string[];
  tab_ids: string[];
}

export type ConsoleRoleDataPolicyScope = 'own' | 'scope_all' | 'system_all';
export type ConsoleRoleDataPolicyOverrideScope =
  ConsoleRoleDataPolicyScope | null;
export type ConsoleRoleDataPolicyWriteScope = Exclude<
  ConsoleRoleDataPolicyScope,
  'system_all'
>;

export interface ConsoleRoleDefaultDataPolicy {
  can_view: boolean;
  can_create: boolean;
  can_update: boolean;
  can_delete: boolean;
  default_view_scope: ConsoleRoleDataPolicyScope;
  default_update_scope: ConsoleRoleDataPolicyWriteScope;
  default_delete_scope: ConsoleRoleDataPolicyWriteScope;
}

export interface ConsoleRoleModelDataPolicy {
  data_model_id: string;
  can_create_override: boolean | null;
  view_scope_override: ConsoleRoleDataPolicyOverrideScope;
  update_scope_override: ConsoleRoleDataPolicyWriteScope | null;
  delete_scope_override: ConsoleRoleDataPolicyWriteScope | null;
}

export interface ConsoleRoleDataPolicy {
  role_code: string;
  default_policy: ConsoleRoleDefaultDataPolicy;
  model_policies: ConsoleRoleModelDataPolicy[];
}

export interface ReplaceConsoleRoleDataPolicyInput {
  default_policy: ConsoleRoleDefaultDataPolicy;
  model_policies: ConsoleRoleModelDataPolicy[];
}

export type ConsoleRoleApplicationKind =
  | 'agent_flow'
  | 'workflow_extension'
  | 'workflow_schedule'
  | 'workflow_event'
  | 'agent_logs';

export type ConsoleRoleApplicationScopeLocale = 'en_US' | 'zh_Hans';

export type ConsoleRoleApplicationScopeMode =
  | 'unrestricted'
  | 'own_plus_allowlist'
  | 'allowlist';

export type ConsoleRoleApplicationType =
  | 'agent_flow'
  | 'workflow'
  | 'agent_logs';

export type ConsoleRoleWorkflowTriggerType =
  | 'extension'
  | 'schedule'
  | 'event';

export interface ConsoleRoleApplicationScopeKindNode {
  key: string;
  kind: ConsoleRoleApplicationKind | null;
  application_type: ConsoleRoleApplicationType;
  workflow_trigger_type: ConsoleRoleWorkflowTriggerType | null;
  label: string;
  children: ConsoleRoleApplicationScopeKindNode[];
}

export interface ConsoleRoleApplicationScopeRule {
  kind: ConsoleRoleApplicationKind;
  mode: ConsoleRoleApplicationScopeMode;
  include_shared: boolean;
  application_ids: string[];
}

export interface ConsoleRoleApplicationScopeItem {
  id: string;
  kind: ConsoleRoleApplicationKind;
  api_enabled: boolean;
  extension_method: string | null;
  extension_slug: string | null;
  name: string;
  description: string;
  application_type: ConsoleRoleApplicationType;
  workflow_trigger_type: ConsoleRoleWorkflowTriggerType | null;
  updated_at: string;
  shared: boolean;
  selected: boolean;
}

export interface ConsoleRoleApplicationScope {
  role_code: string;
  kind_tree: ConsoleRoleApplicationScopeKindNode[];
  rules: ConsoleRoleApplicationScopeRule[];
}

export interface ConsoleRoleApplicationScopeApplicationsQuery {
  kind: ConsoleRoleApplicationKind;
  q?: string;
  selected_only?: boolean;
  include_shared?: boolean;
  page?: number;
  page_size?: number;
}

export interface ConsoleRoleApplicationScopeApplicationsPage {
  role_code: string;
  kind: ConsoleRoleApplicationKind;
  page: number;
  page_size: number;
  has_more: boolean;
  items: ConsoleRoleApplicationScopeItem[];
}

export interface ReplaceConsoleRoleApplicationScopeInput {
  rules: ConsoleRoleApplicationScopeRule[];
}

export interface CreateConsoleRoleInput {
  code: string;
  name: string;
  introduction: string;
  auto_grant_new_permissions?: boolean;
  is_default_member_role?: boolean;
}

export interface UpdateConsoleRoleInput {
  name: string;
  introduction: string;
  auto_grant_new_permissions?: boolean;
  is_default_member_role?: boolean;
}

export interface ReplaceConsoleRolePermissionsInput {
  permission_codes: string[];
}

export function listConsoleRoles(baseUrl?: string): Promise<ConsoleRole[]> {
  return apiFetch<ConsoleRole[]>({
    path: '/api/console/settings/roles',
    baseUrl
  });
}

export function createConsoleRole(
  input: CreateConsoleRoleInput,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleRole> {
  return apiFetch<ConsoleRole>({
    path: '/api/console/settings/roles',
    method: 'POST',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function updateConsoleRole(
  roleCode: string,
  input: UpdateConsoleRoleInput,
  csrfToken: string,
  baseUrl?: string
): Promise<void> {
  return apiFetchVoid({
    path: `/api/console/settings/roles/${roleCode}`,
    method: 'PATCH',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function deleteConsoleRole(
  roleCode: string,
  csrfToken: string,
  baseUrl?: string
): Promise<void> {
  return apiFetchVoid({
    path: `/api/console/settings/roles/${roleCode}`,
    method: 'DELETE',
    csrfToken,
    baseUrl
  });
}

export function fetchConsoleRolePermissions(
  roleCode: string,
  baseUrl?: string
): Promise<ConsoleRolePermissions> {
  return apiFetch<ConsoleRolePermissions>({
    path: `/api/console/settings/roles/${roleCode}/permissions`,
    baseUrl
  });
}

function buildConsoleRoleConsolePolicyCatalogPath(
  locale: ConsolePolicyCatalogLocale
) {
  const params = new URLSearchParams();
  params.set('locale', locale);
  return `/api/console/settings/roles/console-policy-catalog?${params.toString()}`;
}

export function fetchConsoleRoleConsolePolicyCatalog(
  locale: ConsolePolicyCatalogLocale,
  baseUrl?: string
): Promise<ConsolePolicyCatalog> {
  return apiFetch<ConsolePolicyCatalog>({
    path: buildConsoleRoleConsolePolicyCatalogPath(locale),
    baseUrl
  });
}

export function replaceConsoleSettingsOrder(
  input: ReplaceConsoleSettingsOrderInput,
  csrfToken: string,
  locale: ConsolePolicyCatalogLocale,
  baseUrl?: string
): Promise<ConsolePolicyCatalog> {
  const params = new URLSearchParams();
  params.set('locale', locale);
  return apiFetch<ConsolePolicyCatalog>({
    path: `/api/console/settings/roles/console-policy-catalog/order?${params.toString()}`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function fetchConsoleRoleConsolePolicy(
  roleCode: string,
  baseUrl?: string
): Promise<ConsoleRoleConsolePolicy> {
  return apiFetch<ConsoleRoleConsolePolicy>({
    path: `/api/console/settings/roles/${roleCode}/console-policy`,
    baseUrl
  });
}

export function replaceConsoleRoleConsolePolicy(
  roleCode: string,
  input: ReplaceConsoleRoleConsolePolicyInput,
  csrfToken: string,
  baseUrl?: string
): Promise<void> {
  return apiFetchVoid({
    path: `/api/console/settings/roles/${roleCode}/console-policy`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function replaceConsoleRolePermissions(
  roleCode: string,
  input: ReplaceConsoleRolePermissionsInput,
  csrfToken: string,
  baseUrl?: string
): Promise<void> {
  return apiFetchVoid({
    path: `/api/console/settings/roles/${roleCode}/permissions`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function fetchConsoleRoleFrontstageRoutes(
  roleCode: string,
  baseUrl?: string
): Promise<ConsoleRoleFrontstageRoutes> {
  return apiFetch<ConsoleRoleFrontstageRoutes>({
    path: `/api/console/settings/roles/${roleCode}/frontstage-routes`,
    baseUrl
  });
}

export function replaceConsoleRoleFrontstageRoutes(
  roleCode: string,
  input: ReplaceConsoleRoleFrontstageRoutesInput,
  csrfToken: string,
  baseUrl?: string
): Promise<void> {
  return apiFetchVoid({
    path: `/api/console/settings/roles/${roleCode}/frontstage-routes`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function fetchConsoleRoleDataPolicy(
  roleCode: string,
  baseUrl?: string
): Promise<ConsoleRoleDataPolicy> {
  return apiFetch<ConsoleRoleDataPolicy>({
    path: `/api/console/settings/roles/${roleCode}/data-policy`,
    baseUrl
  });
}

export function replaceConsoleRoleDataPolicy(
  roleCode: string,
  input: ReplaceConsoleRoleDataPolicyInput,
  csrfToken: string,
  baseUrl?: string
): Promise<ConsoleRoleDataPolicy> {
  return apiFetch<ConsoleRoleDataPolicy>({
    path: `/api/console/settings/roles/${roleCode}/data-policy`,
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

function roleApplicationScopePath(
  roleCode: string,
  locale?: ConsoleRoleApplicationScopeLocale
): string {
  const basePath = `/api/console/settings/roles/${roleCode}/application-scope`;
  if (!locale) return basePath;
  return `${basePath}?locale=${encodeURIComponent(locale)}`;
}

export function fetchConsoleRoleApplicationScope(
  roleCode: string,
  locale?: ConsoleRoleApplicationScopeLocale,
  baseUrl?: string
): Promise<ConsoleRoleApplicationScope> {
  return apiFetch<ConsoleRoleApplicationScope>({
    path: roleApplicationScopePath(roleCode, locale),
    baseUrl
  });
}

export function replaceConsoleRoleApplicationScope(
  roleCode: string,
  input: ReplaceConsoleRoleApplicationScopeInput,
  csrfToken: string,
  locale?: ConsoleRoleApplicationScopeLocale,
  baseUrl?: string
): Promise<ConsoleRoleApplicationScope> {
  return apiFetch<ConsoleRoleApplicationScope>({
    path: roleApplicationScopePath(roleCode, locale),
    method: 'PUT',
    body: input,
    csrfToken,
    baseUrl
  });
}

export function fetchConsoleRoleApplicationScopeApplications(
  roleCode: string,
  query: ConsoleRoleApplicationScopeApplicationsQuery,
  baseUrl?: string
): Promise<ConsoleRoleApplicationScopeApplicationsPage> {
  const params = new URLSearchParams();
  params.set('kind', query.kind);
  if (query.q && query.q.trim().length > 0) {
    params.set('q', query.q.trim());
  }
  if (query.selected_only) {
    params.set('selected_only', 'true');
    if (query.include_shared) params.set('include_shared', 'true');
  }
  if (query.page !== undefined) {
    params.set('page', String(query.page));
  }
  if (query.page_size !== undefined) {
    params.set('page_size', String(query.page_size));
  }
  return apiFetch<ConsoleRoleApplicationScopeApplicationsPage>({
    path: `/api/console/settings/roles/${roleCode}/application-scope/applications?${params.toString()}`,
    baseUrl
  });
}
