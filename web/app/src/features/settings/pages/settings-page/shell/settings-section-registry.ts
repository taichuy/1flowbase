import { retryRouteModule } from '../../../../../app/bootstrap/route-module';
export const settingsSections = {
  system: () =>
    import('../../system-settings/SystemSettingsPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../system-settings/SystemSettingsPanel'
        )
      )
      .then(({ SystemSettingsPanel }) => ({ default: SystemSettingsPanel })),
  theme: () =>
    import('../../theme-settings/ThemeSettingsPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../theme-settings/ThemeSettingsPanel'
        )
      )
      .then(({ ThemeSettingsPanel }) => ({ default: ThemeSettingsPanel })),
  events: () =>
    import('../../events/EventsPage')
      .catch(retryRouteModule(import.meta.url, '../../events/EventsPage'))
      .then(({ EventsPage }) => ({
        default: EventsPage
      })),
  communications: () =>
    import('../../notifications/NotificationsPage')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../notifications/NotificationsPage'
        )
      )
      .then(({ NotificationsPage }) => ({ default: NotificationsPage })),
  members: () =>
    import('../MemberSettingsTabs')
      .catch(retryRouteModule(import.meta.url, '../MemberSettingsTabs'))
      .then(({ MemberSettingsTabs }) => ({
        default: MemberSettingsTabs
      })),
  roles: () =>
    import('../../../components/RolePermissionPanel')
      .catch<typeof import('../../../components/RolePermissionPanel')>(
        retryRouteModule(
          import.meta.url,
          '../../../components/RolePermissionPanel'
        )
      )
      .then(({ RolePermissionPanel }) => ({ default: RolePermissionPanel })),
  'system-runtime': () =>
    import('../../../components/SystemRuntimePanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../../components/SystemRuntimePanel'
        )
      )
      .then(({ SystemRuntimePanel }) => ({ default: SystemRuntimePanel })),
  'auth-center': () =>
    import('../SettingsAuthCenterSection')
      .catch(retryRouteModule(import.meta.url, '../SettingsAuthCenterSection'))
      .then(({ SettingsAuthCenterSection }) => ({
        default: SettingsAuthCenterSection
      })),
  'data-models': () =>
    import('../SettingsDataModelsSection')
      .catch(retryRouteModule(import.meta.url, '../SettingsDataModelsSection'))
      .then(({ SettingsDataModelsSection }) => ({
        default: SettingsDataModelsSection
      })),
  files: () =>
    import('../SettingsFilesSection')
      .catch(retryRouteModule(import.meta.url, '../SettingsFilesSection'))
      .then(({ SettingsFilesSection }) => ({
        default: SettingsFilesSection
      })),
  docs: () =>
    import('../../../components/ApiDocsPanel')
      .catch(
        retryRouteModule(import.meta.url, '../../../components/ApiDocsPanel')
      )
      .then(({ ApiDocsPanel }) => ({
        default: ApiDocsPanel
      })),
  'api-key-authentication': () =>
    import('../../../components/PersonalAccessTokensPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../../components/PersonalAccessTokensPanel'
        )
      )
      .then(({ PersonalAccessTokensPanel }) => ({
        default: PersonalAccessTokensPanel
      })),
  'model-providers': () =>
    import('../ModelProviderSettingsTabs')
      .catch(retryRouteModule(import.meta.url, '../ModelProviderSettingsTabs'))
      .then(({ ModelProviderSettingsTabs }) => ({
        default: ModelProviderSettingsTabs
      })),
  'extension-center': () =>
    import('../SettingsExtensionCenterSection')
      .catch(
        retryRouteModule(import.meta.url, '../SettingsExtensionCenterSection')
      )
      .then(({ SettingsExtensionCenterSection }) => ({
        default: SettingsExtensionCenterSection
      })),
  'mcp-management': () =>
    import('../SettingsMcpManagementSection')
      .catch(
        retryRouteModule(import.meta.url, '../SettingsMcpManagementSection')
      )
      .then(({ SettingsMcpManagementSection }) => ({
        default: SettingsMcpManagementSection
      })),
  'memory-observation': () =>
    import('../../../components/host-infrastructure/HostInfrastructureMemoryObservationPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../../components/host-infrastructure/HostInfrastructureMemoryObservationPanel'
        )
      )
      .then(({ HostInfrastructureMemoryObservationPanel }) => ({
        default: HostInfrastructureMemoryObservationPanel
      })),
  applications: () =>
    import('../../../components/application-management/ApplicationManagementPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../../components/application-management/ApplicationManagementPanel'
        )
      )
      .then(({ ApplicationManagementPanel }) => ({
        default: ApplicationManagementPanel
      })),
  backups: () =>
    import('../../../components/system-backups/SystemBackupsPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../../components/system-backups/SystemBackupsPanel'
        )
      )
      .then(({ SystemBackupsPanel }) => ({ default: SystemBackupsPanel })),
  i18n: () =>
    import('../../i18n-catalog/I18nCatalogPage')
      .catch(
        retryRouteModule(import.meta.url, '../../i18n-catalog/I18nCatalogPage')
      )
      .then(({ I18nCatalogPage }) => ({ default: I18nCatalogPage })),
  'ui-management': () =>
    import('../../../components/ui-management/UiManagementPanel')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../../components/ui-management/UiManagementPanel'
        )
      )
      .then(({ UiManagementPanel }) => ({ default: UiManagementPanel })),
  'network-center': () =>
    import('../../network-center/NetworkCenterSection')
      .catch(
        retryRouteModule(
          import.meta.url,
          '../../network-center/NetworkCenterSection'
        )
      )
      .then(({ NetworkCenterSection }) => ({ default: NetworkCenterSection }))
};
