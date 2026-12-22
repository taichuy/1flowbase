import {
  applyConsoleInstalledMcpExtension,
  getConsoleInstalledMcpExtensionConflict,
  getConsoleInstalledMcpExtensionIntegrityChallenge,
  getConsoleExtensionRiskChallenge,
  installConsoleExtension,
  uploadConsoleExtension,
  listConsoleExtensionCatalog,
  listConsoleInstalledExtensions,
  previewConsoleInstalledMcpExtension,
  type ConsoleExtensionCatalogEntry,
  type ConsoleExtensionApplicationAction,
  type ConsoleExtensionCategory,
  type ConsoleExtensionCompatibilityOverride,
  type ConsoleExtensionRiskOverride,
  type ConsoleInstalledExtensionCategoryFilter,
  type ConsoleInstalledExtensionFilter,
  type ConsoleInstalledMcpExtensionApplyOptions,
  type ConsoleInstalledExtension
} from '@1flowbase/api-client';

export {
  getConsoleExtensionCatalogEntry as fetchSettingsExtensionCatalogEntry,
  checkConsoleExtensionUpdates as checkSettingsExtensionUpdates,
  deleteConsoleInstalledExtension as deleteSettingsInstalledExtension,
  deleteConsoleInstalledExtensionVersion as deleteSettingsInstalledExtensionVersion,
  enableConsoleInstalledExtension as enableSettingsInstalledExtension,
  disableConsoleInstalledExtension as disableSettingsInstalledExtension,
  previewConsoleBuiltinMcpTemplate as previewSettingsBuiltinMcpTemplate,
  applyConsoleBuiltinMcpTemplate as applySettingsBuiltinMcpTemplate
} from '@1flowbase/api-client';

export type SettingsExtensionCategory = ConsoleExtensionCategory;
export type SettingsInstalledCategoryFilter =
  ConsoleInstalledExtensionCategoryFilter;
export type SettingsInstalledExtensionFilter = ConsoleInstalledExtensionFilter;
export type SettingsExtensionApplicationAction =
  ConsoleExtensionApplicationAction;
export type SettingsExtensionCenterCategory =
  | 'installed'
  | 'discover'
  | 'plugins'
  | 'model-pricing'
  | 'ui-components'
  | 'application-templates'
  | SettingsExtensionCategory;
export type SettingsInstalledExtension = ConsoleInstalledExtension;
export type SettingsExtensionCatalogEntry = ConsoleExtensionCatalogEntry;

export const settingsInstalledExtensionsQueryKey = (
  cursor: string | undefined,
  category?: SettingsInstalledCategoryFilter,
  filters?: SettingsInstalledExtensionFilter
) =>
  [
    'settings',
    'extension-center',
    'installed',
    category ?? 'all',
    filters?.q ?? '',
    filters?.slot_code ?? 'all-slots',
    filters?.source_kind ?? 'all-sources',
    cursor ?? 'start',
    ...(filters?.locale ? [filters.locale] : [])
  ] as const;

export const settingsInstalledExtensionsInfiniteQueryKey = (
  category?: SettingsInstalledCategoryFilter,
  filters?: SettingsInstalledExtensionFilter
) =>
  [
    'settings',
    'extension-center',
    'installed-infinite',
    category ?? 'all',
    filters?.q ?? '',
    filters?.slot_code ?? 'all-slots',
    filters?.source_kind ?? 'all-sources'
  ] as const;

export const settingsExtensionCatalogQueryKey = (
  category: SettingsExtensionCategory,
  {
    q,
    slot_code,
    cursor
  }: {
    q?: string;
    slot_code?: string;
    cursor?: string;
  }
) =>
  [
    'settings',
    'extension-center',
    'catalog',
    category,
    q ?? '',
    slot_code ?? 'all-slots',
    cursor ?? 'start'
  ] as const;

export const settingsExtensionCatalogInfiniteQueryKey = (
  category: SettingsExtensionCategory,
  {
    q,
    slot_code
  }: {
    q?: string;
    slot_code?: string;
  }
) =>
  [
    'settings',
    'extension-center',
    'catalog-infinite',
    category,
    q ?? '',
    slot_code ?? 'all-slots'
  ] as const;

export async function fetchSettingsActiveTasks() {
  const { active_tasks } = await listConsoleInstalledExtensions(
    undefined,
    undefined,
    undefined,
    { tasks_only: true }
  );
  return active_tasks;
}

export function fetchSettingsInstalledExtensions(
  cursor?: string,
  category?: SettingsInstalledCategoryFilter,
  filters?: SettingsInstalledExtensionFilter,
  limit = 24
) {
  return listConsoleInstalledExtensions(cursor, limit, category, filters);
}

export function fetchSettingsExtensionCatalog(
  category: SettingsExtensionCategory,
  query: {
    q?: string;
    slot_code?: string;
    cursor?: string;
    limit?: number;
    refresh?: boolean;
  } = {}
) {
  return listConsoleExtensionCatalog(category, query);
}

export function installSettingsExtension(
  entry: SettingsExtensionCatalogEntry,
  csrfToken: string,
  overrides: {
    compatibility_override?: ConsoleExtensionCompatibilityOverride;
    risk_override?: ConsoleExtensionRiskOverride;
  },
  update: boolean
) {
  return installConsoleExtension(
    {
      category: entry.category,
      catalog_id: entry.id,
      version: entry.version,
      ...overrides
    },
    csrfToken,
    update
  );
}

export function previewSettingsInstalledMcpExtension(
  extensionInstallationId: string,
  csrfToken: string,
  instanceId?: string
) {
  return previewConsoleInstalledMcpExtension(
    extensionInstallationId,
    csrfToken,
    instanceId ? { instance_id: instanceId } : {}
  );
}

export function applySettingsInstalledMcpExtension(
  extensionInstallationId: string,
  csrfToken: string,
  options: ConsoleInstalledMcpExtensionApplyOptions = {}
) {
  return applyConsoleInstalledMcpExtension(
    extensionInstallationId,
    csrfToken,
    options
  );
}

export { getConsoleExtensionRiskChallenge as getSettingsExtensionRiskChallenge };
export const uploadSettingsExtension = uploadConsoleExtension;
export { getConsoleInstalledMcpExtensionConflict as getSettingsInstalledMcpExtensionConflict };
export { getConsoleInstalledMcpExtensionIntegrityChallenge as getSettingsInstalledMcpExtensionIntegrityChallenge };
