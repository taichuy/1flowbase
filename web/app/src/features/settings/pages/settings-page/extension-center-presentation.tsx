import {
  installSettingsExtension,
  type SettingsExtensionCatalogEntry,
  type SettingsExtensionCategory,
  type SettingsExtensionCenterCategory,
  type SettingsInstalledExtension
} from '../../api/extensions/extensions';

export type ExtensionRow =
  | SettingsInstalledExtension
  | SettingsExtensionCatalogEntry;

export type UpdateState =
  | 'unchecked'
  | 'checking'
  | 'current'
  | 'update_available'
  | 'unknown_error';

export type ExtensionOperation = {
  kind: 'catalog';
  entry: SettingsExtensionCatalogEntry;
  update: boolean;
  activateI18nAfterInstall?: boolean;
};

export type ExtensionOverrides = Parameters<typeof installSettingsExtension>[2];

export type DiscoverCategoryKey =
  | 'discover'
  | 'plugins'
  | 'application-templates'
  | 'agent-flow'
  | 'mcp'
  | 'i18n'
  | 'ui-components'
  | 'model-pricing';

export type PluginSlotFilterKey =
  | 'all'
  | 'model_provider'
  | 'gateway_network'
  | 'managed_service'
  | 'client_collector'
  | 'other';

export const PLUGIN_SLOT_FILTERS: PluginSlotFilterKey[] = [
  'all',
  'model_provider',
  'gateway_network',
  'managed_service',
  'client_collector',
  'other'
];

export function normalizeDiscoverCategory(
  category: SettingsExtensionCenterCategory
): DiscoverCategoryKey {
  switch (category) {
    case 'installed':
    case 'discover':
      return 'discover';
    case 'plugins':
    case 'runtime-extensions':
    case 'capability-plugins':
    case 'host-extensions':
      return 'plugins';
    case 'application-templates':
    case 'agent-flow':
    case 'mcp':
    case 'i18n':
    case 'ui-components':
    case 'model-pricing':
      return category;
  }
}

export function resolveBackendCatalogCategory(
  category: Exclude<
    SettingsExtensionCenterCategory,
    | 'installed'
    | 'discover'
    | 'model-pricing'
    | 'ui-components'
    | 'application-templates'
  >
): SettingsExtensionCategory {
  if (category === 'plugins') {
    return 'runtime-extensions';
  }
  return category;
}

export function isPluginFamilyCategory(category: string): boolean {
  return (
    category === 'runtime-extensions' ||
    category === 'capability-plugins' ||
    category === 'host-extensions' ||
    category === 'plugins'
  );
}

export function isInstalledRow(
  row: ExtensionRow
): row is SettingsInstalledExtension {
  return 'node_id' in row;
}

export function supportsFamilyUninstall(category: SettingsExtensionCategory) {
  return category === 'runtime-extensions' || category === 'capability-plugins';
}

export function isFamilyUninstallRow(
  row: ExtensionRow
): row is SettingsInstalledExtension {
  return (
    isInstalledRow(row) &&
    supportsFamilyUninstall(row.category) &&
    row.source_kind !== 'builtin'
  );
}

export function extensionCatalogId(row: ExtensionRow) {
  return isInstalledRow(row) ? row.catalog_id : row.id;
}

function stripQuotes(value: string): string {
  return value.trim().replace(/^"+|"+$/g, '').trim();
}

export function extensionName(row: ExtensionRow) {
  if (isInstalledRow(row)) {
    const displayName = row.display_name ? stripQuotes(row.display_name) : '';
    return displayName || row.artifact_id;
  }
  return stripQuotes(row.name) || row.artifact;
}

export function extensionIdentifierLabel(row: ExtensionRow) {
  const artifact = isInstalledRow(row) ? row.artifact_id : row.artifact;
  return `@${row.organization}/${artifact}`;
}

function normalizeRenderableIconUrl(raw: string | null | undefined): string | null {
  const trimmed = raw?.trim() ?? '';
  if (!trimmed) return null;
  if (
    trimmed.startsWith('https://') ||
    trimmed.startsWith('http://') ||
    trimmed.startsWith('data:image/') ||
    trimmed.startsWith('/')
  ) {
    return trimmed;
  }
  return null;
}

export function extensionIcon(row: ExtensionRow): string | null {
  if (isInstalledRow(row)) {
    return normalizeRenderableIconUrl(row.icon);
  }
  const sourceIcon =
    typeof row.source?.icon === 'string' ? row.source.icon : null;
  return normalizeRenderableIconUrl(sourceIcon);
}

export function extensionVersion(row: ExtensionRow) {
  return row.version;
}

export function extensionHostRequirement(row: ExtensionRow) {
  return isInstalledRow(row)
    ? (row.host_version_requirement ?? null)
    : row.host_version_requirement;
}

export function extensionSource(row: ExtensionRow) {
  return isInstalledRow(row) ? row.source_kind : row.catalog_source;
}

export function extensionDescription(row: ExtensionRow) {
  if (isInstalledRow(row)) {
    return row.description?.trim() || null;
  }
  return row.description?.trim() || null;
}

export function extensionSlotGroup(
  row: ExtensionRow
): Exclude<PluginSlotFilterKey, 'all'> | null {
  if (!isPluginFamilyCategory(row.category)) {
    return null;
  }
  const slots = row.slot_codes ?? [];
  const pluginType = isInstalledRow(row) ? row.plugin_type : null;
  if (pluginType === 'other' || slots.includes('other')) {
    return 'other';
  }
  const isCollector =
    pluginType === 'client_collector' ||
    slots.includes('client_collector') ||
    (!isInstalledRow(row) &&
      row.source?.distribution_kind === 'client_collector');
  if (isCollector) {
    return 'client_collector';
  }
  if (pluginType === 'model_provider' || slots.includes('model_provider')) {
    return 'model_provider';
  }
  const artifact = isInstalledRow(row) ? row.artifact_id : row.artifact;
  if (
    pluginType === 'network_egress_provider' ||
    pluginType === 'provider_distribution_rule' ||
    slots.some((slot) =>
      [
        'network_egress_provider',
        'provider_distribution_rule',
        'privacy_masking'
      ].includes(slot)
    ) ||
    artifact.includes('privacy-masking')
  ) {
    return 'gateway_network';
  }
  return 'managed_service';
}

function extensionInstallationStatus(row: ExtensionRow) {
  return isInstalledRow(row) ? row.status : row.installation_status;
}

export function extensionInstallationStatusLabel(
  row: ExtensionRow,
  t: (key: string) => string
) {
  return extensionInstallationStatus(row) === 'uninstalled'
    ? t('auto.uninstalled')
    : extensionInstallationStatus(row);
}

export function extensionApplicationStatusLabel(
  status: SettingsInstalledExtension['application_status'],
  t: (key: string) => string
) {
  switch (status) {
    case 'not_required':
      return t('auto.extension_application_not_required');
    case 'not_applied':
      return t('auto.extension_application_not_applied');
    case 'applied':
      return t('auto.extension_application_applied');
    case 'available':
      return t('auto.extension_application_available');
  }
}

export function mcpTemplateWorkspaceStatusLabel(
  status: SettingsExtensionCatalogEntry['mcp_instances'][number]['workspace_status'],
  t: (key: string) => string
) {
  switch (status) {
    case 'applied':
      return t('auto.extension_application_applied');
    case 'missing':
      return t('auto.revoked');
    case 'modified':
      return t('auto.mcp_template_instance_status_modified');
  }
}

export function extensionKey(row: ExtensionRow) {
  return extensionCatalogId(row);
}

export function extensionCategoryLabel(value: string, t: (key: string) => string) {
  switch (value) {
    case 'runtime-extensions':
      return t('extension_market.runtime_extensions');
    case 'host-extensions':
      return t('extension_market.host_extensions');
    case 'capability-plugins':
      return t('extension_market.capability_plugins');
    case 'applications-demo':
      return t('auto.application_templates');
    case 'mcp':
      return t('extension_market.tab_mcp');
    case 'agent-flow':
      return t('extension_market.tab_agent_flow');
    case 'i18n':
      return t('auto.translation_catalog_title');
    default:
      return value;
  }
}

export function extensionSourceLabel(value: string, t: (key: string) => string) {
  switch (value) {
    case 'official':
    case 'official_repository':
    case 'official_registry':
      return t('auto.billing_source_official');
    case 'mirror':
    case 'mirror_registry':
      return t('extension_market.badge_mirror');
    case 'uploaded':
    case 'local':
    case 'upload':
      return t('extension_market.badge_uploaded');
    case 'builtin':
      return t('auto.built_in');
    default:
      return value;
  }
}
