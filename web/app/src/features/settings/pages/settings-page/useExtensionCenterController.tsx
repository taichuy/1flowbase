import {
  useExtensionActivity,
  usePluginMutationKey
} from '../../hooks/useExtensionActivity';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore
} from 'react';
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
  type QueryClient
} from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { App, Modal } from 'antd';
import { useTranslation } from 'react-i18next';
import { resolveAppLocale } from '../../../../shared/i18n/locales';
import { shellSurfacesQueryKey } from '../../../../shared/api/shell-surfaces';
import { systemMetadataQueryKey } from '../../../../shared/api/system-metadata';
import { useAuthStore } from '../../../../state/auth-store';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import {
  settingsConsoleNavigationQueryKey,
  type SettingsConsoleNavigation
} from '../../api/console-navigation';
import {
  checkSettingsExtensionUpdates,
  deleteSettingsInstalledExtension,
  deleteSettingsInstalledExtensionVersion,
  disableSettingsInstalledExtension,
  enableSettingsInstalledExtension,
  fetchSettingsExtensionCatalog,
  fetchSettingsExtensionCatalogEntry,
  fetchSettingsInstalledExtensions,
  getSettingsExtensionRiskChallenge,
  installSettingsExtension,
  settingsExtensionCatalogQueryKey,
  settingsInstalledExtensionsQueryKey,
  type SettingsExtensionCatalogEntry,
  type SettingsExtensionCategory,
  type SettingsExtensionCenterCategory,
  type SettingsInstalledCategoryFilter,
  type SettingsInstalledExtension,
  type SettingsInstalledExtensionFilter
} from '../../api/extensions/extensions';
import {
  activateSettingsInstalledI18nCatalog,
  previewSettingsInstalledI18nCatalog,
  settingsI18nCatalogQueryKey
} from '../../api/i18n-catalog';
import {
  settingsMcpCatalogQueryKey,
  settingsMcpInstancesQueryKey,
  settingsMcpInterfaceCapabilitiesQueryKey,
  settingsMcpToolsQueryKey
} from '../../api/mcp-management';
import {
  pluginSettingsPagesQueryKey,
  settingsUiTemplatesQueryKey
} from '../../api/ui-management';
import type { ExtensionApplicationTarget } from '../../components/extension-center/ExtensionApplicationFlow';
import { extensionOperationErrorText } from '../../lib/extension-operation-error';
import {
  extensionHostUpgradeMessage,
  extensionRiskWarningText
} from '../../lib/extension-risk-warning';
import {
  extensionCatalogId,
  extensionKey,
  isInstalledRow,
  isPluginFamilyCategory,
  resolveBackendCatalogCategory,
  type ExtensionOperation,
  type ExtensionOverrides,
  type ExtensionRow,
  type PluginSlotFilterKey,
  type UpdateState
} from './extension-center-presentation';

export type InstalledScopeKey = 'plugins' | 'resources' | 'other';
export type InstalledSourceFilterKey =
  | 'all'
  | 'official'
  | 'mirror'
  | 'uploaded';

function readAccessibleSettingsPathsKey(queryClient: QueryClient): string {
  const paths: string[] = [];
  const cached = queryClient.getQueriesData<SettingsConsoleNavigation>({
    queryKey: settingsConsoleNavigationQueryKey
  });
  for (const [, data] of cached) {
    if (data && Array.isArray(data.route_definitions)) {
      for (const route of data.route_definitions) {
        if (typeof route.path === 'string') {
          paths.push(route.path);
        }
      }
    }
  }
  paths.sort();
  return paths.join('\n');
}

export function useExtensionCenterController({
  category: activeTab,
  cursor,
  q
}: {
  category: Exclude<
    SettingsExtensionCenterCategory,
    'model-pricing' | 'ui-components' | 'application-templates'
  >;
  cursor?: string;
  q?: string;
}) {
  const can = useConsoleOperationAccess();
  const { message } = App.useApp();
  const { t, i18n } = useTranslation('settings');
  const locale = resolveAppLocale(i18n.resolvedLanguage ?? i18n.language);
  const navigate = useNavigate();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const queryClient = useQueryClient();

  const [selected, setSelected] = useState<ExtensionRow | null>(null);
  const [uploadOpen, setUploadOpen] = useState(false);
  const [updateStates, setUpdateStates] = useState<Record<string, UpdateState>>(
    {}
  );
  const [activeOperationKey, setActiveOperationKey] = useState<string | null>(
    null
  );
  const [applicationTarget, setApplicationTarget] =
    useState<ExtensionApplicationTarget | null>(null);
  const [pendingI18nUpdate, setPendingI18nUpdate] =
    useState<ExtensionOperation | null>(null);
  const normalizedRouteQuery = q ?? '';
  const [searchEdit, setSearchEdit] = useState<{ base: string; value: string }>(
    () => ({ base: normalizedRouteQuery, value: normalizedRouteQuery })
  );
  const searchText =
    searchEdit.base === normalizedRouteQuery
      ? searchEdit.value
      : normalizedRouteQuery;
  const setSearchText = useCallback(
    (value: string) => {
      setSearchEdit({ base: normalizedRouteQuery, value });
    },
    [normalizedRouteQuery]
  );
  const [installedScope, setInstalledScope] =
    useState<InstalledScopeKey>('plugins');
  const [slotFilter, setSlotFilter] = useState<PluginSlotFilterKey>('all');
  const [sourceFilter, setSourceFilter] =
    useState<InstalledSourceFilterKey>('all');
  const [refreshingCatalog, setRefreshingCatalog] = useState(false);

  const updateCheckRequestRef = useRef(0);
  const loadingNextInstalledRef = useRef(false);
  const loadingNextCatalogRef = useRef(false);

  const isInstalledMode = activeTab === 'installed';
  const isDiscoverAllMode = activeTab === 'discover';
  const backendCatalogCategory: SettingsExtensionCategory | null =
    isInstalledMode || isDiscoverAllMode
      ? null
      : resolveBackendCatalogCategory(activeTab);

  const effectiveInstalledCategory:
    | SettingsInstalledCategoryFilter
    | undefined = isInstalledMode
    ? installedScope === 'other'
      ? undefined
      : installedScope
    : isDiscoverAllMode
      ? undefined
      : (backendCatalogCategory ?? undefined);

  const activeInstalledFilters: SettingsInstalledExtensionFilter = {
    locale,
    q: isInstalledMode ? q?.trim() || undefined : undefined,
    slot_code: !isInstalledMode
      ? undefined
      : installedScope === 'other'
        ? 'other'
        : installedScope === 'plugins' && slotFilter !== 'all'
          ? slotFilter
          : undefined,
    source_kind:
      isInstalledMode && sourceFilter !== 'all' ? sourceFilter : undefined
  };
  const installedInitialCursor = isInstalledMode ? cursor : undefined;
  const installedQuery = useInfiniteQuery({
    queryKey: settingsInstalledExtensionsQueryKey(
      installedInitialCursor,
      effectiveInstalledCategory,
      activeInstalledFilters
    ),
    initialPageParam: installedInitialCursor,
    queryFn: ({ pageParam }) =>
      fetchSettingsInstalledExtensions(
        pageParam,
        effectiveInstalledCategory,
        activeInstalledFilters
      ),
    getNextPageParam: (lastPage) => lastPage.next_cursor ?? undefined,
    retry: false
  });

  const effectiveCatalogSlotCode =
    !isInstalledMode &&
    !isDiscoverAllMode &&
    isPluginFamilyCategory(activeTab) &&
    slotFilter !== 'all'
      ? slotFilter
      : undefined;

  const catalogQuery = useInfiniteQuery({
    queryKey: backendCatalogCategory
      ? settingsExtensionCatalogQueryKey(backendCatalogCategory, {
          q,
          slot_code: effectiveCatalogSlotCode,
          cursor
        })
      : ['settings', 'extension-center', 'catalog', 'inactive'],
    initialPageParam: cursor,
    queryFn: async ({ pageParam }) => {
      if (!backendCatalogCategory) {
        throw new Error('catalog tab required');
      }
      const page = await fetchSettingsExtensionCatalog(backendCatalogCategory, {
        q,
        slot_code: effectiveCatalogSlotCode,
        cursor: pageParam
      });
      if (
        page.category !== backendCatalogCategory ||
        page.entries.some((entry) => entry.category !== backendCatalogCategory)
      ) {
        throw new Error('extension catalog category mismatch');
      }
      return page;
    },
    getNextPageParam: (lastPage) => lastPage.next_cursor ?? undefined,
    enabled: Boolean(backendCatalogCategory) && installedQuery.isSuccess,
    retry: false
  });

  const installedEntries = useMemo(
    () => installedQuery.data?.pages.flatMap((page) => page.entries) ?? [],
    [installedQuery.data]
  );

  const catalogEntries = useMemo(() => {
    if (!backendCatalogCategory || !catalogQuery.data) return null;
    if (catalogQuery.data.pages[0]?.category !== backendCatalogCategory) {
      return null;
    }
    return catalogQuery.data.pages.flatMap((page) => page.entries);
  }, [backendCatalogCategory, catalogQuery.data]);

  const rows: ExtensionRow[] = useMemo(() => {
    if (isInstalledMode) return installedEntries;
    if (isDiscoverAllMode) return [];
    if (catalogEntries !== null) return catalogEntries;
    return catalogQuery.isError ? installedEntries : [];
  }, [
    catalogEntries,
    catalogQuery.isError,
    installedEntries,
    isDiscoverAllMode,
    isInstalledMode
  ]);

  const updateRows = isInstalledMode ? rows : installedEntries;

  const checkVisibleUpdates = useCallback(
    async (candidateRows: ExtensionRow[]) => {
      if (
        !csrfToken ||
        !can('extension_center.update_check') ||
        candidateRows.length === 0
      ) {
        return;
      }

      const checkableRows = candidateRows.filter(
        (row) =>
          (isInstalledRow(row)
            ? row.status !== 'uninstalled' &&
              !['builtin', 'local', 'upload', 'uploaded'].includes(
                row.source_kind
              )
            : row.installation_status === 'installed' &&
              row.current_version !== null) &&
          (isInstalledRow(row) || row.catalog_source !== 'builtin')
      );
      const groups = new Map<SettingsExtensionCategory, ExtensionRow[]>();
      for (const row of checkableRows) {
        const group = groups.get(row.category) ?? [];
        group.push(row);
        groups.set(row.category, group);
      }
      if (groups.size === 0) return;

      const requestId = ++updateCheckRequestRef.current;
      setUpdateStates((current) => ({
        ...current,
        ...Object.fromEntries(
          checkableRows.map((row) => [extensionKey(row), 'checking' as const])
        )
      }));
      const results = await Promise.all(
        [...groups.entries()].map(async ([category, entries]) => {
          try {
            const result = await checkSettingsExtensionUpdates(
              {
                category,
                items: entries.map((entry) => ({
                  catalog_id: extensionCatalogId(entry),
                  current_version: isInstalledRow(entry)
                    ? entry.version
                    : entry.current_version!,
                  installed_versions: isInstalledRow(entry)
                    ? entry.installed_versions.map((version) => version.version)
                    : [entry.current_version!]
                }))
              },
              csrfToken
            );
            return result.items.map(
              (item) => [item.catalog_id, item.status] as const
            );
          } catch {
            return entries.map(
              (entry) => [extensionKey(entry), 'unknown_error'] as const
            );
          }
        })
      );
      if (updateCheckRequestRef.current !== requestId) return;
      setUpdateStates((current) => ({
        ...current,
        ...Object.fromEntries(results.flat())
      }));
    },
    [csrfToken, can]
  );

  useEffect(() => {
    if (isInstalledMode || !installedQuery.isSuccess) return;
    void checkVisibleUpdates(installedEntries);
  }, [
    checkVisibleUpdates,
    installedEntries,
    installedQuery.isSuccess,
    isInstalledMode
  ]);

  const invalidateExtensionApplicationState = useCallback(async () => {
    // An initial inventory read can be blocked behind a publication after it has
    // selected the old version. Invalidation alone reuses that in-flight read.
    await queryClient.cancelQueries({
      queryKey: ['settings', 'extension-center', 'installed']
    });
    await Promise.all([
      queryClient.invalidateQueries({
        queryKey: settingsConsoleNavigationQueryKey
      }),
      queryClient.invalidateQueries({
        queryKey: ['settings', 'extension-center']
      }),
      queryClient.invalidateQueries({ queryKey: settingsMcpCatalogQueryKey }),
      queryClient.invalidateQueries({ queryKey: settingsMcpInstancesQueryKey }),
      queryClient.invalidateQueries({ queryKey: settingsMcpToolsQueryKey }),
      queryClient.invalidateQueries({
        queryKey: settingsMcpInterfaceCapabilitiesQueryKey
      }),
      queryClient.invalidateQueries({ queryKey: settingsUiTemplatesQueryKey }),
      queryClient.invalidateQueries({ queryKey: pluginSettingsPagesQueryKey }),
      queryClient.invalidateQueries({ queryKey: shellSurfacesQueryKey }),
      queryClient.invalidateQueries({
        queryKey: ['settings', 'console-policy-catalog']
      }),
      queryClient.invalidateQueries({ queryKey: ['settings', 'docs'] }),
      queryClient.invalidateQueries({ queryKey: settingsI18nCatalogQueryKey }),
      queryClient.invalidateQueries({ queryKey: systemMetadataQueryKey })
    ]);
  }, [queryClient]);

  const closeApplicationFlow = useCallback(
    () => setApplicationTarget(null),
    []
  );

  const activity = useExtensionActivity(
    invalidateExtensionApplicationState,
    activeOperationKey
  );
  const mutationKey = usePluginMutationKey();
  const handleMutationError = async (error: unknown) => {
    message.error(extensionOperationErrorText(error, t));
    await invalidateExtensionApplicationState();
  };
  const operationMutation = useMutation({
    mutationKey,
    mutationFn: async ({
      operation,
      overrides = {}
    }: {
      catalog_id: string;
      task_kind: string;
      operation: ExtensionOperation;
      overrides?: ExtensionOverrides;
    }) => {
      if (!csrfToken) throw new Error('csrf token required');
      try {
        const result = await installSettingsExtension(
          operation.entry,
          csrfToken,
          overrides,
          operation.update
        );
        if (
          operation.activateI18nAfterInstall &&
          result.application_action === 'activate_i18n'
        ) {
          try {
            const preview = await previewSettingsInstalledI18nCatalog(
              result.installation.id
            );
            await activateSettingsInstalledI18nCatalog(
              result.installation.id,
              {
                expected_revision: preview.revision,
                ...(preview.required_integrity_override
                  ? {
                      integrity_override: {
                        reason: 'user_confirmed',
                        acknowledged_warnings:
                          preview.required_integrity_override.warnings.map(
                            (warning) => warning.code
                          )
                      }
                    }
                  : {})
              },
              csrfToken
            );
            return {
              challenge: null,
              operation,
              result,
              i18nActivation: 'activated' as const
            };
          } catch {
            return {
              challenge: null,
              operation,
              result,
              i18nActivation: 'failed' as const
            };
          }
        }
        return {
          challenge: null,
          operation,
          result,
          i18nActivation: 'not_requested' as const
        };
      } catch (error) {
        const challenge = getSettingsExtensionRiskChallenge(error);
        if (!challenge) throw error;
        return {
          challenge,
          operation,
          result: null,
          i18nActivation: 'not_requested' as const
        };
      }
    },
    onSuccess: async ({ challenge, operation, result, i18nActivation }) => {
      if (challenge) {
        const upgradeMessage = extensionHostUpgradeMessage(challenge, t);
        if (upgradeMessage) {
          setActiveOperationKey(null);
          message.error(upgradeMessage);
          return;
        }
        const acknowledgedWarnings = challenge.warnings.flatMap((warning) =>
          warning.overridable ? [warning.code] : []
        );
        Modal.confirm({
          title: t('auto.risk_warnings'),
          content: (
            <ul className="structured-list__items structured-list--small">
              {challenge.warnings.map((warning, index) => (
                <li
                  className="structured-list__item"
                  key={`${warning.code}-${index}`}
                >
                  {extensionRiskWarningText(warning.code, warning.message, t)}
                </li>
              ))}
            </ul>
          ),
          okText: t('auto.confirm'),
          cancelText: t('auto.cancel'),
          onCancel: () => setActiveOperationKey(null),
          onOk: () =>
            operationMutation.mutateAsync({
              operation,
              catalog_id: operation.entry.id,
              task_kind: operation.update ? 'upgrade' : 'install',
              overrides: {
                ...(acknowledgedWarnings.length > 0
                  ? {
                      risk_override: {
                        reason: 'user_confirmed',
                        acknowledged_warnings: acknowledgedWarnings
                      }
                    }
                  : {}),
                ...(challenge.compatibility
                  ? {
                      compatibility_override: {
                        reason: challenge.compatibility.reason,
                        acknowledged_current_host_version:
                          challenge.compatibility.current_host_version,
                        acknowledged_minimum_host_version:
                          challenge.compatibility.minimum_host_version
                      }
                    }
                  : {})
              }
            })
        });
        return;
      }

      try {
        if (i18nActivation === 'failed') {
          message.error(
            t('auto.translation_catalog_activation_failed_after_install')
          );
        } else if (i18nActivation === 'activated') {
          message.success(t('auto.translation_catalog_activated'));
        } else if (result?.installation.category === 'host-extensions') {
          message.info(t('auto.extension_activation_requires_restart'));
        } else if (result?.installation.desired_state === 'disabled') {
          message.info(t('extension_market.installed_disabled'));
        } else {
          message.success(
            operation.entry.category === 'i18n' &&
              operation.activateI18nAfterInstall === false
              ? t('auto.translation_catalog_installed_not_activated')
              : t('auto.extension_operation_completed')
          );
        }
        await invalidateExtensionApplicationState();
        if (
          result &&
          ['import_agent_flow', 'import_mcp', 'activate_i18n'].includes(
            result.application_action
          ) &&
          !(
            result.application_action === 'activate_i18n' &&
            operation.activateI18nAfterInstall !== undefined
          )
        ) {
          setApplicationTarget({
            installationId: result.installation.id,
            action: result.application_action
          });
        }
      } finally {
        setActiveOperationKey(null);
      }
    },
    onError: async (error) => {
      try {
        await handleMutationError(error);
      } finally {
        setActiveOperationKey(null);
      }
    }
  });

  const familyFor = (installationId: string) =>
    installedEntries.find(
      (row) =>
        row.id === installationId ||
        row.installed_versions.some((version) => version.id === installationId)
    );
  type Removal = {
    installationId: string;
    catalog_id: string;
    task_kind: 'uninstall';
  };
  const deleteInstalledExtensionMutation = useMutation({
    mutationKey,
    mutationFn: async ({ installationId }: Removal) => {
      if (!csrfToken) throw new Error('csrf token required');
      return deleteSettingsInstalledExtension(installationId, csrfToken);
    },
    onSuccess: async () => {
      setSelected(null);
      message.success(t('auto.extension_operation_completed'));
      await invalidateExtensionApplicationState();
    },
    onError: handleMutationError
  });

  const deleteInstalledVersionMutation = useMutation({
    mutationKey,
    mutationFn: async ({ installationId }: Removal) => {
      if (!csrfToken) throw new Error('csrf token required');
      return deleteSettingsInstalledExtensionVersion(installationId, csrfToken);
    },
    onSuccess: async () => {
      message.success(t('auto.extension_operation_completed'));
      await invalidateExtensionApplicationState();
    },
    onError: handleMutationError
  });

  const activationMutation = useMutation({
    mutationKey,
    mutationFn: async ({
      installationId,
      enabled
    }: {
      installationId: string;
      catalog_id: string;
      task_kind: string;
      enabled: boolean;
    }) => {
      if (!csrfToken) throw new Error('csrf token required');
      return enabled
        ? enableSettingsInstalledExtension(installationId, csrfToken)
        : disableSettingsInstalledExtension(installationId, csrfToken);
    },
    onSuccess: async (task) => {
      if (task.status_message === 'pending_restart') {
        message.info(t('auto.extension_activation_requires_restart'));
      } else if (task.status === 'succeeded') {
        message.success(t('auto.extension_operation_completed'));
      } else if (['failed', 'canceled', 'timed_out'].includes(task.status)) {
        message.error(t('auto.extension_operation_failed'));
      }
      await invalidateExtensionApplicationState();
    },
    onError: handleMutationError
  });

  const removal = (installationId: string): Removal | undefined => {
    const family = familyFor(installationId);
    if (!family || activity.has(family.catalog_id)) return;
    return {
      installationId,
      catalog_id: family.catalog_id,
      task_kind: 'uninstall'
    };
  };
  const deleteInstalledExtension = (installationId: string) => {
    const request = removal(installationId);
    if (request) deleteInstalledExtensionMutation.mutate(request);
  };
  const deleteInstalledVersionAsync = async (installationId: string) => {
    const request = removal(installationId);
    if (request) return deleteInstalledVersionMutation.mutateAsync(request);
  };
  const deletingInstalledExtensionId =
    deleteInstalledExtensionMutation.isPending
      ? deleteInstalledExtensionMutation.variables.installationId
      : null;
  const deletingVersionId = deleteInstalledVersionMutation.isPending
    ? deleteInstalledVersionMutation.variables.installationId
    : null;
  const toggleInstalledExtensionActivation = (
    { installationId, enabled }: { installationId: string; enabled: boolean },
    options?: { onSuccess: () => void }
  ) => {
    const family = familyFor(installationId);
    if (!family || activity.has(family.catalog_id)) return;
    activationMutation.mutate(
      {
        installationId,
        enabled,
        catalog_id: family.catalog_id,
        task_kind: enabled ? 'enable' : 'disable'
      },
      options
    );
  };
  const runOperation = operationMutation.mutate;

  const submitOperation = useCallback(
    (operation: ExtensionOperation) => {
      setActiveOperationKey(operation.entry.id);
      runOperation({
        operation,
        catalog_id: operation.entry.id,
        task_kind: operation.update ? 'upgrade' : 'install'
      });
    },
    [runOperation]
  );

  const requestOperation = useCallback(
    (operation: ExtensionOperation) => {
      const upgradeMessage = extensionHostUpgradeMessage(operation.entry, t);
      if (upgradeMessage) {
        setActiveOperationKey(null);
        message.error(upgradeMessage);
        return;
      }
      if (operation.update && operation.entry.category === 'i18n') {
        setPendingI18nUpdate(operation);
        setActiveOperationKey(null);
        return;
      }
      submitOperation(operation);
    },
    [message, submitOperation, t]
  );

  const handleInstallOrUpdateCatalog = useCallback(
    (entry: SettingsExtensionCatalogEntry, update: boolean) => {
      requestOperation({ kind: 'catalog', entry, update });
    },
    [requestOperation]
  );

  const resolveInstalledUpdate = useCallback(
    async (row: SettingsInstalledExtension) => {
      const key = extensionKey(row);
      setActiveOperationKey(key);
      try {
        const entry = await fetchSettingsExtensionCatalogEntry(
          row.category,
          row.catalog_id
        );
        requestOperation({ kind: 'catalog', entry, update: true });
      } catch {
        setUpdateStates((current) => ({
          ...current,
          [key]: 'unknown_error'
        }));
        setActiveOperationKey(null);
        message.error(t('auto.extension_operation_failed'));
      }
    },
    [message, requestOperation, t]
  );

  const resolveInstalledReinstall = useCallback(
    async (row: SettingsInstalledExtension) => {
      const key = extensionKey(row);
      setActiveOperationKey(key);
      try {
        const entry = await fetchSettingsExtensionCatalogEntry(
          row.category,
          row.catalog_id
        );
        requestOperation({ kind: 'catalog', entry, update: false });
      } catch {
        setActiveOperationKey(null);
        message.error(t('auto.extension_operation_failed'));
      }
    },
    [message, requestOperation, t]
  );

  const refreshCatalog = useCallback(async () => {
    setRefreshingCatalog(true);
    try {
      if (isDiscoverAllMode) {
        const shelfCategories: SettingsExtensionCategory[] = [
          'runtime-extensions',
          'mcp',
          'agent-flow',
          'i18n'
        ];
        await Promise.allSettled(
          shelfCategories.map((cat) =>
            fetchSettingsExtensionCatalog(cat, {
              q,
              limit: 6,
              refresh: true
            })
          )
        );
        await Promise.all([
          queryClient.invalidateQueries({
            queryKey: ['settings', 'extension-center', 'catalog']
          }),
          queryClient.invalidateQueries({
            queryKey: ['settings', 'system-templates', 'catalog']
          })
        ]);
      } else if (backendCatalogCategory) {
        await fetchSettingsExtensionCatalog(backendCatalogCategory, {
          q,
          slot_code: effectiveCatalogSlotCode,
          refresh: true
        });
        await catalogQuery.refetch();
      }
      if (installedEntries.length > 0) {
        await checkVisibleUpdates(installedEntries);
      }
    } catch (error) {
      message.error(extensionOperationErrorText(error, t));
    } finally {
      setRefreshingCatalog(false);
    }
  }, [
    backendCatalogCategory,
    catalogQuery,
    checkVisibleUpdates,
    effectiveCatalogSlotCode,
    installedEntries,
    isDiscoverAllMode,
    message,
    q,
    queryClient,
    t
  ]);

  const loadMore = useCallback(async () => {
    if (isInstalledMode) {
      if (
        loadingNextInstalledRef.current ||
        installedQuery.isFetching ||
        !installedQuery.hasNextPage
      ) {
        return;
      }
      loadingNextInstalledRef.current = true;
      try {
        await installedQuery.fetchNextPage({ cancelRefetch: false });
      } finally {
        loadingNextInstalledRef.current = false;
      }
      return;
    }

    if (
      loadingNextCatalogRef.current ||
      catalogQuery.isFetching ||
      !catalogQuery.hasNextPage
    ) {
      return;
    }
    loadingNextCatalogRef.current = true;
    try {
      await catalogQuery.fetchNextPage({ cancelRefetch: false });
    } finally {
      loadingNextCatalogRef.current = false;
    }
  }, [catalogQuery, installedQuery, isInstalledMode]);

  const subscribeNavigationCache = useCallback(
    (onStoreChange: () => void) =>
      queryClient.getQueryCache().subscribe((event) => {
        if (
          event.query.queryKey[0] === 'settings' &&
          event.query.queryKey[1] === 'console-navigation'
        ) {
          onStoreChange();
        }
      }),
    [queryClient]
  );

  const accessiblePathsSnapshot = useSyncExternalStore(
    subscribeNavigationCache,
    () => readAccessibleSettingsPathsKey(queryClient),
    () => ''
  );

  const accessibleSettingsPaths = useMemo(
    () =>
      new Set(
        accessiblePathsSnapshot ? accessiblePathsSnapshot.split('\n') : []
      ),
    [accessiblePathsSnapshot]
  );

  const navigateSettingsPath = useCallback(
    (path: string) => {
      void navigate({ to: path as never });
    },
    [navigate]
  );

  const hasMore = isInstalledMode
    ? Boolean(installedQuery.hasNextPage)
    : Boolean(catalogQuery.hasNextPage);
  const loadingMore = isInstalledMode
    ? installedQuery.isFetchingNextPage
    : catalogQuery.isFetchingNextPage;
  const loadMoreFailed = isInstalledMode
    ? installedQuery.isFetchNextPageError
    : catalogQuery.isFetchNextPageError;

  const totalEntries = isInstalledMode
    ? (installedQuery.data?.pages[0]?.total_entries ?? installedEntries.length)
    : (catalogQuery.data?.pages[0]?.total_entries ??
      installedQuery.data?.pages[0]?.total_entries ??
      rows.length);

  const initialLoading = isInstalledMode
    ? installedQuery.isLoading
    : !isDiscoverAllMode &&
      (installedQuery.isLoading ||
        (catalogQuery.isLoading &&
          !catalogQuery.isError &&
          catalogEntries === null));

  const catalogFreshness = catalogQuery.data?.pages.at(-1)?.freshness ?? null;
  const catalogInitialError =
    !isInstalledMode &&
    !isDiscoverAllMode &&
    catalogQuery.isError &&
    !catalogQuery.isFetchNextPageError;

  const resolvedSelected = useMemo(() => {
    if (!selected) return null;
    const targetKey = extensionKey(selected);
    const targetInstalled = isInstalledRow(selected);
    const pool = targetInstalled ? installedEntries : rows;
    return (
      pool.find(
        (row) =>
          isInstalledRow(row) === targetInstalled &&
          extensionKey(row) === targetKey
      ) ?? selected
    );
  }, [installedEntries, rows, selected]);

  return {
    t,
    navigate,
    csrfToken,
    selected: resolvedSelected,
    setSelected,
    uploadOpen,
    setUploadOpen,
    updateStates,
    activeOperationKey,
    applicationTarget,
    setApplicationTarget,
    pendingI18nUpdate,
    setPendingI18nUpdate,
    searchText,
    setSearchText,
    installedScope,
    setInstalledScope,
    slotFilter,
    setSlotFilter,
    sourceFilter,
    setSourceFilter,
    refreshingCatalog,
    refreshCatalog,
    catalogQuery,
    catalogFreshness,
    catalogInitialError,
    rows,
    updateRows,
    checkVisibleUpdates,
    invalidateExtensionApplicationState,
    closeApplicationFlow,
    deleteInstalledExtension,
    deleteInstalledVersionAsync,
    deletingInstalledExtensionId,
    deletingVersionId,
    toggleInstalledExtensionActivation,
    activity,
    submitOperation,
    handleInstallOrUpdateCatalog,
    resolveInstalledUpdate,
    resolveInstalledReinstall,
    accessibleSettingsPaths,
    navigateSettingsPath,
    loadMore,
    hasMore,
    loadingMore,
    loadMoreFailed,
    totalEntries,
    initialLoading,
    isInstalledMode,
    isDiscoverAllMode
  };
}
