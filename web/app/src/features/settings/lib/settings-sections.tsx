import type { SectionNavItem } from '../../../shared/ui/section-page-layout/SectionPageLayout';

export type SettingsSectionKey =
  | 'events'
  | 'communications'
  | 'docs'
  | 'api-key-authentication'
  | 'auth-center'
  | 'system'
  | 'theme'
  | 'system-runtime'
  | 'memory-observation'
  | 'i18n'
  | 'applications'
  | 'backups'
  | 'extension-center'
  | 'files'
  | 'data-models'
  | 'network-center'
  | 'mcp-management'
  | 'ui-management'
  | 'model-providers'
  | 'members'
  | 'roles';

export interface SettingsSectionNavItem extends SectionNavItem {
  key: string;
}

export interface SettingsSectionDefinition extends Omit<
  SettingsSectionNavItem,
  'label' | 'key'
> {
  key: SettingsSectionKey;
  label_key: string;
}

export interface SettingsSectionRegistryItem {
  route_id: string;
  key: string;
  label_key: string;
  to: string;
}

interface ConsoleNavigationLike {
  route_definitions: Array<{
    route_id: string;
    surface_key: string;
    path: string;
  }>;
  navigation_items: Array<{
    route_id: string;
    parent_item_id: string | null;
    label_key: string;
    navigation_slot: string;
    order: number;
  }>;
}

const settingsSectionKeys = new Set<SettingsSectionKey>([
  'events',
  'communications',
  'docs',
  'api-key-authentication',
  'auth-center',
  'system',
  'theme',
  'system-runtime',
  'memory-observation',
  'i18n',
  'applications',
  'backups',
  'extension-center',
  'files',
  'data-models',
  'network-center',
  'mcp-management',
  'ui-management',
  'model-providers',
  'members',
  'roles'
]);

export function isSettingsSectionKey(
  value: string
): value is SettingsSectionKey {
  return settingsSectionKeys.has(value as SettingsSectionKey);
}

function settingsSectionKeyFromPath(path: string, fallbackKey: string): string {
  const settingsPrefix = '/settings/';
  if (!path.startsWith(settingsPrefix)) {
    return fallbackKey;
  }

  return path.slice(settingsPrefix.length).split('/')[0] || fallbackKey;
}

// Link directly to the default tab instead of mounting an intermediate redirect.
const defaultSectionPaths = new Map([
  ['/settings/extension-center', '/settings/extension-center/installed'],
  ['/settings/roles', '/settings/roles/console-policy']
]);

export function settingsSectionItemsFromConsoleNavigation(
  navigation: ConsoleNavigationLike
): SettingsSectionRegistryItem[] {
  const routesById = new Map(
    navigation.route_definitions.map((route) => [route.route_id, route])
  );

  return navigation.navigation_items
    .filter(
      (item) =>
        item.navigation_slot === 'settings' &&
        item.parent_item_id === 'settings'
    )
    .sort((left, right) => left.order - right.order)
    .flatMap((item) => {
      const route = routesById.get(item.route_id);
      if (!route) {
        return [];
      }

      return [
        {
          route_id: route.route_id,
          key: settingsSectionKeyFromPath(route.path, route.surface_key),
          label_key: item.label_key,
          to: defaultSectionPaths.get(route.path) ?? route.path
        }
      ];
    });
}

export const settingsSectionDefinitions: SettingsSectionDefinition[] = [
  { key: 'system', label_key: 'system_settings.title', to: '/settings/system' },
  { key: 'theme', label_key: 'theme_settings.title', to: '/settings/theme' },
  {
    key: 'communications',
    label_key: 'auto.communications',
    to: '/settings/communications'
  },
  {
    key: 'docs',
    label_key: 'auto.api_documentation',
    to: '/settings/docs'
  },
  {
    key: 'api-key-authentication',
    label_key: 'auto.api_key_authentication',
    to: '/settings/api-key-authentication'
  },
  {
    key: 'auth-center',
    label_key: 'auto.auth_center',
    to: '/settings/auth-center'
  },
  {
    key: 'system-runtime',
    label_key: 'auto.system_runtime',
    to: '/settings/system-runtime'
  },
  {
    key: 'memory-observation',
    label_key: 'auto.memory_observation',
    to: '/settings/memory-observation'
  },
  {
    key: 'i18n',
    label_key: 'auto.translation_catalog_title',
    to: '/settings/i18n'
  },
  {
    key: 'applications',
    label_key: 'auto.application_management',
    to: '/settings/applications'
  },
  {
    key: 'backups',
    label_key: 'auto.backups',
    to: '/settings/backups'
  },
  {
    key: 'extension-center',
    label_key: 'auto.extension_center',
    to: '/settings/extension-center/installed'
  },
  {
    key: 'files',
    label_key: 'auto.file_management',
    to: '/settings/files'
  },
  {
    key: 'data-models',
    label_key: 'auto.data_source',
    to: '/settings/data-models'
  },
  {
    key: 'model-providers',
    label_key: 'auto.model_providers',
    to: '/settings/model-providers'
  },
  {
    key: 'network-center',
    label_key: 'auto.network_center',
    to: '/settings/network-center/proxy-types'
  },
  {
    key: 'mcp-management',
    label_key: 'auto.mcp_management',
    to: '/settings/mcp-management'
  },
  {
    key: 'ui-management',
    label_key: 'auto.ui_management',
    to: '/settings/ui-management/blocks'
  },
  {
    key: 'members',
    label_key: 'auto.user_management',
    to: '/settings/members'
  },
  {
    key: 'roles',
    label_key: 'auto.permission_management',
    to: '/settings/roles'
  },
  { key: 'events', label_key: 'events.title', to: '/settings/events' }
];
