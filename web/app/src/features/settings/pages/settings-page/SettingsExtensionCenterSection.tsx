import { Suspense, lazy, useRef, type RefObject } from 'react';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import UploadOutlined from '@ant-design/icons/es/icons/UploadOutlined';
import {
  Button,
  Empty,
  Input,
  Modal,
  Segmented,
  Select,
  Space,
  Typography
} from 'antd';
import '../../../../shared/ui/structured-list/structured-list.css';
import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import type {
  SettingsExtensionCatalogEntry,
  SettingsExtensionCenterCategory,
  SettingsInstalledExtension
} from '../../api/extensions/extensions';
import { SettingsSectionSurface } from '../../components/SettingsSectionSurface';
import { DiscoverAllShelvesView } from '../../components/extension-center/DiscoverAllShelvesView';
import { ExtensionCard } from '../../components/extension-center/ExtensionCard';
import { ExtensionCenterHeader } from '../../components/extension-center/ExtensionCenterHeader';
import { ExtensionDetailDrawer } from '../../components/extension-center/ExtensionDetailDrawer';
import { ExtensionInfiniteScrollFooter } from '../../components/extension-center/ExtensionInfiniteScrollFooter';
import { ExtensionUploadModal } from '../../components/extension-center/ExtensionUploadModal';
import '../../components/extension-center/extension-center.css';
import {
  PLUGIN_SLOT_FILTERS,
  extensionKey,
  isPluginFamilyCategory,
  type ExtensionOperation,
  type ExtensionRow,
  type PluginSlotFilterKey,
  type UpdateState
} from './extension-center-presentation';
import {
  useExtensionCenterController,
  type InstalledScopeKey,
  type InstalledSourceFilterKey
} from './useExtensionCenterController';

const PricingCatalogPanel = lazy(() =>
  import('../../components/billing/PricingCatalogPanel').then((module) => ({
    default: module.PricingCatalogPanel
  }))
);

const ApplicationTemplateCatalogPanel = lazy(() =>
  import(
    '../../components/extension-center/ApplicationTemplateCatalogPanel'
  ).then((module) => ({ default: module.ApplicationTemplateCatalogPanel }))
);

const UiComponentCatalogPanel = lazy(() =>
  import('../../components/extension-center/UiComponentCatalogPanel').then(
    (module) => ({ default: module.UiComponentCatalogPanel })
  )
);

const ExtensionApplicationFlow = lazy(() =>
  import('../../components/extension-center/ExtensionApplicationFlow').then(
    (module) => ({ default: module.ExtensionApplicationFlow })
  )
);

export function SettingsExtensionCenterSection(props: {
  category: SettingsExtensionCenterCategory;
  cursor?: string;
  q?: string;
  canManageUiComponents?: boolean;
}) {
  if (props.category === 'application-templates') {
    return (
      <Suspense fallback={<LoadingState compact />}>
        <ApplicationTemplateCatalogPanel cursor={props.cursor} q={props.q} />
      </Suspense>
    );
  }
  if (props.category === 'model-pricing') {
    return (
      <Suspense fallback={<LoadingState compact />}>
        <PricingCatalogPanel />
      </Suspense>
    );
  }
  if (props.category === 'ui-components') {
    return (
      <Suspense fallback={<LoadingState compact />}>
        <UiComponentCatalogPanel />
      </Suspense>
    );
  }
  return (
    <GenericExtensionCenterSection
      key={props.category}
      category={props.category}
      cursor={props.cursor}
      q={props.q}
    />
  );
}

function slotLabelKey(slot: PluginSlotFilterKey): string {
  switch (slot) {
    case 'all':
      return 'extension_market.slot_all';
    case 'model_provider':
      return 'extension_market.slot_model_provider';
    case 'gateway_network':
      return 'extension_market.slot_gateway_network';
    case 'managed_service':
      return 'extension_market.slot_managed_service';
    case 'client_collector':
      return 'extension_market.slot_client_collector';
  }
}

function ExtensionCenterSubbar({
  isInstalledMode,
  showProtocolChips,
  installedScope,
  slotFilter,
  sourceFilter,
  onScopeChange,
  onSlotChange,
  onSourceChange,
  t
}: {
  isInstalledMode: boolean;
  showProtocolChips: boolean;
  installedScope: InstalledScopeKey;
  slotFilter: PluginSlotFilterKey;
  sourceFilter: InstalledSourceFilterKey;
  onScopeChange: (scope: InstalledScopeKey) => void;
  onSlotChange: (slot: PluginSlotFilterKey) => void;
  onSourceChange: (source: InstalledSourceFilterKey) => void;
  t: (key: string) => string;
}) {
  return (
    <>
      <div className="ext-center__chips">
        {isInstalledMode ? (
          <Segmented
            size="small"
            value={installedScope}
            options={[
              {
                value: 'plugins',
                label: t('extension_market.scope_plugins')
              },
              {
                value: 'resources',
                label: t('extension_market.scope_resources')
              }
            ]}
            onChange={(nextScope) =>
              onScopeChange(nextScope as InstalledScopeKey)
            }
          />
        ) : null}
        {showProtocolChips
          ? PLUGIN_SLOT_FILTERS.map((slot) => (
              <button
                key={slot}
                type="button"
                className="ext-center__chip"
                aria-pressed={slotFilter === slot}
                onClick={() => onSlotChange(slot)}
              >
                {t(slotLabelKey(slot))}
              </button>
            ))
          : null}
      </div>
      {isInstalledMode ? (
        <Select<InstalledSourceFilterKey>
          size="small"
          aria-label={t('auto.source')}
          value={sourceFilter}
          popupMatchSelectWidth={false}
          onChange={onSourceChange}
          options={[
            { value: 'all', label: t('extension_market.source_all') },
            {
              value: 'official',
              label: t('extension_market.source_official')
            },
            { value: 'mirror', label: t('extension_market.source_mirror') },
            {
              value: 'uploaded',
              label: t('extension_market.source_uploaded')
            }
          ]}
        />
      ) : null}
    </>
  );
}

function ExtensionCenterGridArea({
  activeTab,
  isInstalledMode,
  installedScope,
  hasActiveFilters,
  initialLoading,
  rows,
  updateStates,
  activeOperationKey,
  activatingInstallationId,
  deletingInstalledExtensionId,
  accessibleSettingsPaths,
  scrollRootRef,
  totalEntries,
  hasMore,
  loadingMore,
  loadMoreFailed,
  t,
  onClearAllFilters,
  onBrowseDiscover,
  onSelect,
  onToggleActivation,
  onInstallOrUpdateCatalog,
  onSyncInstalledUpdate,
  onReinstallInstalled,
  onUninstallInstalled,
  onOpenApplicationFlow,
  onNavigateSettingsPath,
  onLoadMore
}: {
  activeTab: string;
  isInstalledMode: boolean;
  installedScope: InstalledScopeKey;
  hasActiveFilters: boolean;
  initialLoading: boolean;
  rows: ExtensionRow[];
  updateStates: Record<string, UpdateState>;
  activeOperationKey: string | null;
  activatingInstallationId: string | null;
  deletingInstalledExtensionId: string | null;
  accessibleSettingsPaths: ReadonlySet<string>;
  scrollRootRef: RefObject<HTMLElement | null>;
  totalEntries: number;
  hasMore: boolean;
  loadingMore: boolean;
  loadMoreFailed: boolean;
  t: (key: string) => string;
  onClearAllFilters: () => void;
  onBrowseDiscover: () => void;
  onSelect: (row: ExtensionRow) => void;
  onToggleActivation: (installationId: string, enabled: boolean) => void;
  onInstallOrUpdateCatalog: (
    entry: SettingsExtensionCatalogEntry,
    update: boolean
  ) => void;
  onSyncInstalledUpdate: (row: SettingsInstalledExtension) => void;
  onReinstallInstalled: (row: SettingsInstalledExtension) => void;
  onUninstallInstalled: (installationId: string) => void;
  onOpenApplicationFlow: (row: SettingsInstalledExtension) => void;
  onNavigateSettingsPath: (path: string) => void;
  onLoadMore: () => void;
}) {
  if (initialLoading) {
    return <LoadingState compact />;
  }

  if (rows.length === 0) {
    if (hasActiveFilters) {
      return (
        <div className="ext-empty">
          <Empty description={t('extension_market.empty_filtered')} />
          <Button onClick={onClearAllFilters}>
            {t('extension_market.clear_filters')}
          </Button>
        </div>
      );
    }
    if (isInstalledMode) {
      return (
        <div className="ext-empty">
          <Empty
            description={
              installedScope === 'plugins'
                ? t('extension_market.empty_installed_plugins')
                : t('extension_market.empty_installed_resources')
            }
          />
          <p className="ext-empty__hint">
            {installedScope === 'plugins'
              ? t('extension_market.empty_installed_plugins_hint')
              : t('extension_market.empty_installed_resources_hint')}
          </p>
          <Button
            type={installedScope === 'plugins' ? 'primary' : 'default'}
            onClick={onBrowseDiscover}
          >
            {t('extension_market.browse_discover')}
          </Button>
        </div>
      );
    }
    return <Empty description={t('auto.no_extensions')} />;
  }

  return (
    <section
      aria-label={isInstalledMode ? t('auto.installed_extensions') : activeTab}
    >
      <div className="ext-center__grid">
        {rows.map((row) => (
          <ExtensionCard
            key={extensionKey(row)}
            row={row}
            updateState={updateStates[extensionKey(row)] ?? 'unchecked'}
            activeOperationKey={activeOperationKey}
            activatingInstallationId={activatingInstallationId}
            deletingInstalledExtensionId={deletingInstalledExtensionId}
            accessibleSettingsPaths={accessibleSettingsPaths}
            onSelect={onSelect}
            onToggleActivation={onToggleActivation}
            onInstallOrUpdateCatalog={onInstallOrUpdateCatalog}
            onSyncInstalledUpdate={onSyncInstalledUpdate}
            onReinstallInstalled={onReinstallInstalled}
            onUninstallInstalled={onUninstallInstalled}
            onOpenApplicationFlow={onOpenApplicationFlow}
            onNavigateSettingsPath={onNavigateSettingsPath}
          />
        ))}
      </div>
      <ExtensionInfiniteScrollFooter
        scrollRootRef={scrollRootRef}
        loadedCount={rows.length}
        totalCount={totalEntries}
        hasMore={hasMore}
        loadingMore={loadingMore}
        loadMoreFailed={loadMoreFailed}
        onLoadMore={onLoadMore}
      />
    </section>
  );
}

function ExtensionI18nUpdateModal({
  pendingI18nUpdate,
  onClose,
  onSubmit,
  t
}: {
  pendingI18nUpdate: ExtensionOperation | null;
  onClose: () => void;
  onSubmit: (operation: ExtensionOperation) => void;
  t: (key: string) => string;
}) {
  const can = useConsoleOperationAccess();
  return (
    <Modal
      open={Boolean(pendingI18nUpdate)}
      title={t('auto.update_translation_catalog')}
      onCancel={onClose}
      footer={
        <Space>
          <Button onClick={onClose}>{t('auto.cancel')}</Button>
          <Button
            disabled={!can('extension_center.update')}
            onClick={() => {
              if (!pendingI18nUpdate) return;
              const operation = pendingI18nUpdate;
              onClose();
              onSubmit({ ...operation, activateI18nAfterInstall: false });
            }}
          >
            {t('auto.install_new_version_only')}
          </Button>
          <Button
            type="primary"
            disabled={
              !can('extension_center.update') ||
              !can('i18n_catalog.update.activate')
            }
            onClick={() => {
              if (!pendingI18nUpdate) return;
              const operation = pendingI18nUpdate;
              onClose();
              onSubmit({ ...operation, activateI18nAfterInstall: true });
            }}
          >
            {t('auto.install_and_activate')}
          </Button>
        </Space>
      }
    >
      <Typography.Paragraph>
        {t('auto.translation_catalog_update_choice_description')}
      </Typography.Paragraph>
    </Modal>
  );
}

function GenericExtensionCenterSection({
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
  const scrollRootRef = useRef<HTMLDivElement | null>(null);
  const {
    t,
    navigate,
    csrfToken,
    selected,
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
    deleteInstalledExtensionAsync,
    deletingInstalledExtensionId,
    toggleInstalledExtensionActivation,
    activatingInstallationId,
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
  } = useExtensionCenterController({ category: activeTab, cursor, q });

  const navigateCategory = (
    target: SettingsExtensionCenterCategory,
    nextQuery?: string
  ) => {
    void navigate({
      to: '/settings/extension-center/$category',
      params: { category: target },
      search: { q: nextQuery || undefined, cursor: undefined }
    });
  };

  const submitSearch = (rawValue: string) => {
    const normalized = rawValue.trim();
    void navigate({
      to: '/settings/extension-center/$category',
      params: { category: activeTab },
      search: { q: normalized || undefined, cursor: undefined }
    });
  };

  const clearAllFilters = () => {
    setSlotFilter('all');
    setSourceFilter('all');
    setSearchText('');
    if (q || cursor) {
      void navigate({
        to: '/settings/extension-center/$category',
        params: { category: activeTab },
        search: { q: undefined, cursor: undefined }
      });
    }
  };

  const showProtocolChips =
    (isInstalledMode && installedScope === 'plugins') ||
    (!isInstalledMode &&
      !isDiscoverAllMode &&
      isPluginFamilyCategory(activeTab));

  const hasActiveFilters =
    Boolean(q?.trim()) ||
    (showProtocolChips && slotFilter !== 'all') ||
    (isInstalledMode && sourceFilter !== 'all');

  const searchPlaceholder = isInstalledMode
    ? t('extension_market.search_installed_placeholder')
    : t('extension_market.search_discover_placeholder');

  return (
    <SettingsSectionSurface heightMode="fill">
      <div className="ext-center">
        <ExtensionCenterHeader
          activeCategory={activeTab}
          toolbar={
            <>
              <Input.Search
                allowClear
                aria-label={searchPlaceholder}
                placeholder={searchPlaceholder}
                className="ext-center__search"
                value={searchText}
                onChange={(event) => setSearchText(event.target.value)}
                onClear={() => submitSearch('')}
                onSearch={submitSearch}
              />
              {!isInstalledMode ? (
                <Button
                  type="text"
                  icon={<ReloadOutlined />}
                  aria-label={t('extension_market.refresh_catalog')}
                  loading={refreshingCatalog}
                  onClick={() => void refreshCatalog()}
                >
                  {t('extension_market.refresh_catalog')}
                </Button>
              ) : null}
              <Button
                icon={<UploadOutlined />}
                aria-label={t('auto.upload_plugin')}
                disabled={!csrfToken || !can('extension_center.install.upload')}
                onClick={() => setUploadOpen(true)}
              >
                {t('auto.upload_plugin')}
              </Button>
              <Button
                disabled={
                  updateRows.length === 0 ||
                  !can('extension_center.update_check')
                }
                loading={Object.values(updateStates).some(
                  (state) => state === 'checking'
                )}
                onClick={() => void checkVisibleUpdates(updateRows)}
              >
                {t('auto.check_updates')}
              </Button>
            </>
          }
          subbar={
            isInstalledMode || showProtocolChips ? (
              <ExtensionCenterSubbar
                isInstalledMode={isInstalledMode}
                showProtocolChips={showProtocolChips}
                installedScope={installedScope}
                slotFilter={slotFilter}
                sourceFilter={sourceFilter}
                onScopeChange={setInstalledScope}
                onSlotChange={setSlotFilter}
                onSourceChange={setSourceFilter}
                t={t}
              />
            ) : undefined
          }
        />

        <div ref={scrollRootRef} className="ext-center__viewport">
          {catalogInitialError ? (
            <div
              className="ext-center__notice-line ext-center__notice-line--error"
              role="alert"
            >
              <span title={t('auto.extension_catalog_load_failed_description')}>
                {t('auto.extension_catalog_load_failed')}
              </span>
              <div className="ext-card__links">
                <Button
                  size="small"
                  type="link"
                  onClick={() =>
                    navigateSettingsPath(
                      '/settings/network-center/routing-rules'
                    )
                  }
                >
                  {t('extension_market.configure_network_proxy')}
                </Button>
                <Button size="small" onClick={() => void catalogQuery.refetch()}>
                  {t('auto.extension_catalog_retry')}
                </Button>
              </div>
            </div>
          ) : !isInstalledMode &&
            !isDiscoverAllMode &&
            catalogFreshness === 'stale' ? (
            <div className="ext-center__notice-line ext-center__notice-line--warning">
              <span>{t('auto.extension_catalog_stale')}</span>
            </div>
          ) : null}

          {isDiscoverAllMode ? (
            <DiscoverAllShelvesView
              q={q}
              csrfToken={csrfToken}
              updateStates={updateStates}
              activeOperationKey={activeOperationKey}
              onSelectExtension={setSelected}
              onInstallOrUpdateCatalog={handleInstallOrUpdateCatalog}
              onNavigateCategory={(target) => navigateCategory(target, q)}
              onNavigateSettingsPath={navigateSettingsPath}
              onClearSearch={clearAllFilters}
            />
          ) : (
            <ExtensionCenterGridArea
              activeTab={activeTab}
              isInstalledMode={isInstalledMode}
              installedScope={installedScope}
              hasActiveFilters={hasActiveFilters}
              initialLoading={initialLoading}
              rows={rows}
              updateStates={updateStates}
              activeOperationKey={activeOperationKey}
              activatingInstallationId={activatingInstallationId}
              deletingInstalledExtensionId={deletingInstalledExtensionId}
              accessibleSettingsPaths={accessibleSettingsPaths}
              scrollRootRef={scrollRootRef}
              totalEntries={totalEntries}
              hasMore={hasMore}
              loadingMore={loadingMore}
              loadMoreFailed={loadMoreFailed}
              t={t}
              onClearAllFilters={clearAllFilters}
              onBrowseDiscover={() => navigateCategory('discover')}
              onSelect={setSelected}
              onToggleActivation={(installationId, enabled) =>
                toggleInstalledExtensionActivation({ installationId, enabled })
              }
              onInstallOrUpdateCatalog={handleInstallOrUpdateCatalog}
              onSyncInstalledUpdate={(installedRow) =>
                void resolveInstalledUpdate(installedRow)
              }
              onReinstallInstalled={(installedRow) =>
                void resolveInstalledReinstall(installedRow)
              }
              onUninstallInstalled={deleteInstalledExtension}
              onOpenApplicationFlow={(installedRow) => {
                if (installedRow.application_action === 'none') return;
                setApplicationTarget({
                  installationId: installedRow.id,
                  action: installedRow.application_action
                });
              }}
              onNavigateSettingsPath={navigateSettingsPath}
              onLoadMore={() => void loadMore()}
            />
          )}

          {activeTab === 'installed' || activeTab === 'host-extensions' ? (
            <p
              className="ext-center__footnote"
              data-testid="plugin-settings-upgrade-warning"
            >
              {t('auto.plugin_settings_upgrade_warning')}
            </p>
          ) : null}
        </div>
      </div>

      {uploadOpen && csrfToken ? (
        <ExtensionUploadModal
          csrfToken={csrfToken}
          onClose={() => setUploadOpen(false)}
          onInstalled={invalidateExtensionApplicationState}
        />
      ) : null}

      <ExtensionDetailDrawer
        selected={selected}
        csrfToken={csrfToken}
        activatingInstallationId={activatingInstallationId}
        deletingInstalledExtensionId={deletingInstalledExtensionId}
        onClose={() => setSelected(null)}
        onSetApplicationTarget={setApplicationTarget}
        onInvalidateState={invalidateExtensionApplicationState}
        onToggleActivation={(installationId, enabled, onDone) =>
          toggleInstalledExtensionActivation(
            { installationId, enabled },
            onDone ? { onSuccess: onDone } : undefined
          )
        }
        onDeleteVersion={deleteInstalledExtensionAsync}
        onUninstallFamily={deleteInstalledExtension}
      />

      <ExtensionI18nUpdateModal
        pendingI18nUpdate={pendingI18nUpdate}
        onClose={() => setPendingI18nUpdate(null)}
        onSubmit={submitOperation}
        t={t}
      />

      {applicationTarget ? (
        <Suspense fallback={null}>
          <ExtensionApplicationFlow
            target={applicationTarget}
            csrfToken={csrfToken ?? ''}
            onClose={closeApplicationFlow}
            onApplied={invalidateExtensionApplicationState}
          />
        </Suspense>
      ) : null}
    </SettingsSectionSurface>
  );
}
