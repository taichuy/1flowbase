import { RecoveringOperations } from '../../components/extension-center/ExtensionProgress';
import { ExtensionActivity } from '../../hooks/useExtensionActivity';
import { Suspense, lazy, useRef, type RefObject } from 'react';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import SearchOutlined from '@ant-design/icons/es/icons/SearchOutlined';
import SyncOutlined from '@ant-design/icons/es/icons/SyncOutlined';
import UploadOutlined from '@ant-design/icons/es/icons/UploadOutlined';
import {
  Button,
  Empty,
  Input,
  Modal,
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
import { ExtensionDetailModal } from '../../components/extension-center/ExtensionDetailModal';
import { ExtensionFilterSelect } from '../../components/extension-center/ExtensionFilterSelect';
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
    case 'other':
      return 'auto.others';
  }
}

const INSTALLED_PROTOCOL_SLOTS: ReadonlyArray<
  Exclude<PluginSlotFilterKey, 'all' | 'other'>
> = [
  'model_provider',
  'gateway_network',
  'managed_service',
  'client_collector'
];

function InstalledFilterChips({
  installedScope,
  slotFilter,
  onScopeChange,
  onSlotChange,
  t
}: {
  installedScope: InstalledScopeKey;
  slotFilter: PluginSlotFilterKey;
  onScopeChange: (scope: InstalledScopeKey) => void;
  onSlotChange: (slot: PluginSlotFilterKey) => void;
  t: (key: string) => string;
}) {
  return (
    <div className="ext-center__chips">
      <button
        type="button"
        className="ext-center__chip"
        aria-pressed={installedScope === 'plugins' && slotFilter === 'all'}
        onClick={() => {
          onScopeChange('plugins');
          onSlotChange('all');
        }}
      >
        {t('extension_market.scope_plugins')}
      </button>
      {INSTALLED_PROTOCOL_SLOTS.map((slot) => (
        <button
          key={slot}
          type="button"
          className="ext-center__chip"
          aria-pressed={installedScope === 'plugins' && slotFilter === slot}
          onClick={() => {
            onScopeChange('plugins');
            onSlotChange(slot);
          }}
        >
          {t(slotLabelKey(slot))}
        </button>
      ))}
      <span className="ext-center__chip-divider" aria-hidden="true" />
      <button
        type="button"
        className="ext-center__chip"
        aria-pressed={installedScope === 'resources'}
        onClick={() => onScopeChange('resources')}
      >
        {t('extension_market.scope_resources')}
      </button>
      <button
        type="button"
        className="ext-center__chip"
        aria-pressed={installedScope === 'other'}
        onClick={() => onScopeChange('other')}
      >
        {t('auto.others')}
      </button>
    </div>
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
      const emptyDescription =
        installedScope === 'plugins'
          ? t('extension_market.empty_installed_plugins')
          : installedScope === 'resources'
            ? t('extension_market.empty_installed_resources')
            : t('extension_market.empty_installed_other');
      const emptyHint =
        installedScope === 'plugins'
          ? t('extension_market.empty_installed_plugins_hint')
          : installedScope === 'resources'
            ? t('extension_market.empty_installed_resources_hint')
            : t('extension_market.empty_installed_other_hint');
      return (
        <div className="ext-empty">
          <Empty description={emptyDescription} />
          <p className="ext-empty__hint">{emptyHint}</p>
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

  const content = (
    <SettingsSectionSurface heightMode="fill">
      <div className="ext-center">
        <ExtensionCenterHeader
          activeCategory={activeTab}
          toolbar={
            <>
              <Input
                type="search"
                allowClear
                prefix={<SearchOutlined className="ext-center__search-icon" />}
                aria-label={searchPlaceholder}
                placeholder={searchPlaceholder}
                className="ext-center__search"
                value={searchText}
                onChange={(event) => setSearchText(event.target.value)}
                onClear={() => submitSearch('')}
                onPressEnter={(event) =>
                  submitSearch(event.currentTarget.value)
                }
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
                type="text"
                icon={<SyncOutlined />}
                aria-label={t('auto.check_updates')}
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
              <Button
                icon={<UploadOutlined />}
                aria-label={t('auto.upload_plugin')}
                disabled={!csrfToken || !can('extension_center.install.upload')}
                onClick={() => setUploadOpen(true)}
              >
                {t('auto.upload_plugin')}
              </Button>
            </>
          }
          subbar={
            isInstalledMode ? (
              <InstalledFilterChips
                installedScope={installedScope}
                slotFilter={slotFilter}
                onScopeChange={setInstalledScope}
                onSlotChange={setSlotFilter}
                t={t}
              />
            ) : undefined
          }
          subbarExtra={
            isInstalledMode ? (
              <ExtensionFilterSelect<InstalledSourceFilterKey>
                prefix={t('extension_market.filter_label_with_colon', {
                  label: t('auto.source')
                })}
                ariaLabel={t('auto.source')}
                value={sourceFilter}
                defaultValue="all"
                onChange={setSourceFilter}
                options={[
                  { value: 'all', label: t('auto.api_key_status_all') },
                  {
                    value: 'official',
                    label: t('auto.billing_source_official')
                  },
                  {
                    value: 'mirror',
                    label: t('extension_market.badge_mirror')
                  },
                  {
                    value: 'uploaded',
                    label: t('extension_market.badge_uploaded')
                  }
                ]}
              />
            ) : showProtocolChips ? (
              <ExtensionFilterSelect<PluginSlotFilterKey>
                prefix={t('extension_market.filter_label_with_colon', {
                  label: t('extension_market.protocol_label')
                })}
                ariaLabel={t('extension_market.slot_all')}
                value={slotFilter}
                defaultValue="all"
                onChange={setSlotFilter}
                options={PLUGIN_SLOT_FILTERS.map((slot) => ({
                  value: slot,
                  label:
                    slot === 'all'
                      ? t('auto.api_key_status_all')
                      : t(slotLabelKey(slot))
                }))}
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

          {initialLoading && activity.size > 0 ? (
            <RecoveringOperations />
          ) : isDiscoverAllMode ? (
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

      <ExtensionDetailModal
        selected={selected}
        csrfToken={csrfToken}
        deletingInstalledExtensionId={deletingInstalledExtensionId}
        deletingVersionId={deletingVersionId}
        onClose={() => setSelected(null)}
        onSetApplicationTarget={setApplicationTarget}
        onInvalidateState={invalidateExtensionApplicationState}
        onToggleActivation={(installationId, enabled, onDone) =>
          toggleInstalledExtensionActivation(
            { installationId, enabled },
            onDone ? { onSuccess: onDone } : undefined
          )
        }
        onDeleteVersion={deleteInstalledVersionAsync}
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
  return (
    <ExtensionActivity.Provider value={activity}>
      {content}
    </ExtensionActivity.Provider>
  );
}
