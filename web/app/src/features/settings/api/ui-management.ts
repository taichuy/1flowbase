import { fetchConsolePluginSettingsPage } from '@1flowbase/api-client';
import { useAuthStore } from '../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../state/navigation-query-scope';
import { fetchCurrentMe } from '../../auth/api/session';

export {
  fetchConsoleCustomFrontendBlocks as fetchSettingsCustomBlocks,
  createConsoleCustomFrontendBlock as createSettingsCustomBlock,
  updateConsoleCustomFrontendBlock as updateSettingsCustomBlock,
  deleteConsoleCustomFrontendBlock as deleteSettingsCustomBlock,
  type ConsoleCustomFrontendBlock,
  listConsoleFrontendBlocks as fetchSettingsUiBlocks,
  type ConsoleFrontendBlockCatalogEntry,
  deleteConsoleUiTemplate as deleteSettingsUiTemplate,
  createConsoleUiComponent as createSettingsUiComponent,
  createConsoleUiTemplate as createSettingsUiTemplate,
  deleteConsoleUiComponent as deleteSettingsUiComponent,
  downloadConsoleUiCatalogComponent as downloadSettingsUiCatalogComponent,
  fetchConsoleUiCatalogPage as fetchSettingsUiCatalogPage,
  fetchConsoleUiCatalogIndex as fetchSettingsUiCatalogIndex,
  fetchConsoleUiCatalogUpdateStatus as fetchSettingsUiCatalogUpdateStatus,
  fetchConsoleUiComponent as fetchSettingsUiComponent,
  fetchConsoleUiComponents as fetchSettingsUiComponents,
  fetchConsoleUiTemplates as fetchSettingsUiTemplates,
  publishConsoleUiTemplate as publishSettingsUiTemplate,
  resetConsoleUiTemplateDefault as resetSettingsUiTemplateDefault,
  setConsoleUiTemplateDefault as setSettingsUiTemplateDefault,
  searchConsoleUiCatalog as searchSettingsUiCatalog,
  syncConsoleUiCatalogGroup as syncSettingsUiCatalogGroup,
  updateConsoleUiComponent as updateSettingsUiComponent,
  updateConsoleUiTemplate as updateSettingsUiTemplate,
  type ConsoleUiComponentRecord as SettingsUiComponentRecord,
  type ConsoleUiCatalogComponent as SettingsUiCatalogComponent,
  type ConsoleUiCatalogIndex as SettingsUiCatalogIndex,
  type ConsoleUiCatalogPage as SettingsUiCatalogPage,
  type ConsoleUiCatalogSearchResult as SettingsUiCatalogSearchResult,
  type ConsoleUiCatalogUpdateStatus as SettingsUiCatalogUpdateStatus,
  type CreateConsoleUiComponentInput as CreateSettingsUiComponentInput,
  type UpdateConsoleUiComponentInput as UpdateSettingsUiComponentInput,
  type ConsoleUiManagedTemplate as SettingsUiManagedTemplate,
  type ConsoleUiOfficialTemplate as SettingsUiOfficialTemplate,
  type ConsoleUiTemplateInput as SettingsUiTemplateInput
} from '@1flowbase/api-client';

export const settingsUiTemplatesQueryKey = [
  'settings',
  'ui-management',
  'templates'
] as const;
export const settingsUiBlocksQueryKey = [
  'settings',
  'ui-management',
  'blocks'
] as const;
export const settingsUiComponentsQueryKey = [
  'settings',
  'ui-management',
  'components'
] as const;

export const pluginSettingsPagesQueryKey = [
  'settings',
  'plugin-settings-page'
] as const;

export const pluginSettingsPageQueryOptions = (route_id: string, scope: string) => ({
  queryKey: [...pluginSettingsPagesQueryKey, route_id, scope] as const,
  queryFn: async ({ signal }: { signal: AbortSignal }) => {
    const state = useAuthStore.getState();
    const actor = state.actor;
    if (!actor || selectNavigationQueryScope(state) !== scope) {
      throw new Error('Plugin settings page requested outside its actor scope');
    }
    const page = await fetchConsolePluginSettingsPage(route_id, undefined, signal);
    const access = page.access_scope;
    if (
      page.route_id !== route_id ||
      access.user_id !== actor.id ||
      access.current_workspace_id !== actor.current_workspace_id ||
      access.effective_display_role !== actor.effective_display_role ||
      selectNavigationQueryScope(useAuthStore.getState()) !== scope
    ) {
      throw new Error('Plugin settings page response does not match the actor scope');
    }
    if (access.policy_fingerprint !== state.me?.policy_fingerprint) {
      const me = await fetchCurrentMe();
      const current = useAuthStore.getState();
      if (
        !signal.aborted &&
        selectNavigationQueryScope(current) === scope &&
        me.id === actor.id &&
        me.effective_display_role === actor.effective_display_role &&
        me.policy_fingerprint === access.policy_fingerprint
      ) {
        // The updated store scope triggers a new query. Never cache the page
        // under the key for the old policy, even when the refresh succeeds.
        current.setMe(me);
      }
      throw new Error('Plugin settings page response does not match the current policy');
    }
    return page;
  },
  retry: false,
  refetchOnMount: 'always' as const,
  refetchOnWindowFocus: 'always' as const,
  refetchOnReconnect: 'always' as const
});
