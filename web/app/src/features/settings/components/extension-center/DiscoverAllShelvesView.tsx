import { useMemo, useState } from 'react';
import type {
  ApplicationTemplateCatalogItem,
  ApplicationTemplateReference
} from '@1flowbase/api-client';
import { useQuery } from '@tanstack/react-query';
import { Button, Empty } from 'antd';
import { useTranslation } from 'react-i18next';
import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import {
  fetchSettingsExtensionCatalog,
  settingsExtensionCatalogQueryKey,
  type SettingsExtensionCatalogEntry,
  type SettingsExtensionCategory,
  type SettingsExtensionCenterCategory
} from '../../api/extensions/extensions';
import { useApplicationTemplateCatalog } from '../../api/system-templates/useSystemTemplates';
import type {
  ExtensionRow,
  UpdateState
} from '../../pages/settings-page/extension-center-presentation';
import { extensionKey } from '../../pages/settings-page/extension-center-presentation';
import { SystemTemplateDialog } from '../system-templates/SystemTemplateDialog';
import { ExtensionCard } from './ExtensionCard';

const SHELF_LIMIT = 6;

const EXTENSION_SHELVES: Array<{
  backendCategory: SettingsExtensionCategory;
  targetCategory: SettingsExtensionCenterCategory;
  titleKey: string;
}> = [
  {
    backendCategory: 'runtime-extensions',
    targetCategory: 'plugins',
    titleKey: 'auto.plugin_permissions'
  },
  {
    backendCategory: 'mcp',
    targetCategory: 'mcp',
    titleKey: 'extension_market.tab_mcp'
  },
  {
    backendCategory: 'agent-flow',
    targetCategory: 'agent-flow',
    titleKey: 'extension_market.tab_agent_flow'
  },
  {
    backendCategory: 'i18n',
    targetCategory: 'i18n',
    titleKey: 'auto.translation_catalog_title'
  }
];

function monogramOfTemplate(name: string): string {
  const cleaned = name.trim();
  if (!cleaned) return 'T';
  return (Array.from(cleaned)[0] ?? 'T').toUpperCase();
}

function ExtensionShelfSection({
  title,
  total,
  entries,
  updateStates,
  activeOperationKey,
  onViewAll,
  onSelectExtension,
  onInstallOrUpdateCatalog,
  onNavigateSettingsPath
}: {
  title: string;
  total: number;
  entries: SettingsExtensionCatalogEntry[];
  updateStates: Record<string, UpdateState>;
  activeOperationKey: string | null;
  onViewAll: () => void;
  onSelectExtension: (row: ExtensionRow) => void;
  onInstallOrUpdateCatalog: (
    entry: SettingsExtensionCatalogEntry,
    update: boolean
  ) => void;
  onNavigateSettingsPath: (path: string) => void;
}) {
  const { t } = useTranslation('settings');
  if (entries.length === 0) return null;

  return (
    <section className="ext-shelf" aria-label={title}>
      <div className="ext-shelf__head">
        <div className="ext-shelf__title-group">
          <h3 className="ext-shelf__title">{title}</h3>
          <span className="ext-shelf__count">{total}</span>
        </div>
        <button type="button" className="ext-card__text-btn" onClick={onViewAll}>
          {t('extension_market.view_all_category')} &gt;
        </button>
      </div>
      <div className="ext-center__grid">
        {entries.map((entry) => (
          <ExtensionCard
            key={extensionKey(entry)}
            row={entry}
            updateState={updateStates[extensionKey(entry)] ?? 'unchecked'}
            activeOperationKey={activeOperationKey}
            activatingInstallationId={null}
            deletingInstalledExtensionId={null}
            onSelect={onSelectExtension}
            onInstallOrUpdateCatalog={onInstallOrUpdateCatalog}
            onNavigateSettingsPath={onNavigateSettingsPath}
          />
        ))}
      </div>
    </section>
  );
}

function TemplateShelfSection({
  items,
  total,
  canInstallTemplates,
  onViewAll,
  onSelectTemplate
}: {
  items: ApplicationTemplateCatalogItem[];
  total: number;
  canInstallTemplates: boolean;
  onViewAll: () => void;
  onSelectTemplate: (item: ApplicationTemplateCatalogItem) => void;
}) {
  const { t } = useTranslation('settings');
  const { t: templatesT } = useTranslation('settingsSystemTemplates');
  if (items.length === 0) return null;

  const title = t('auto.application_templates');

  return (
    <section className="ext-shelf" aria-label={title}>
      <div className="ext-shelf__head">
        <div className="ext-shelf__title-group">
          <h3 className="ext-shelf__title">{title}</h3>
          <span className="ext-shelf__count">
            {Math.max(total, items.length)}
          </span>
        </div>
        <button type="button" className="ext-card__text-btn" onClick={onViewAll}>
          {t('extension_market.view_all_category')} &gt;
        </button>
      </div>
      <div className="ext-center__grid">
        {items.map((item) => (
          <article key={item.catalog_id} className="ext-card" aria-label={item.name}>
            <div className="ext-card__head">
              <div className="ext-card__identity">
                <span className="ext-card__icon" aria-hidden="true">
                  {monogramOfTemplate(item.name)}
                </span>
                <div className="ext-card__titles">
                  <h4 className="ext-card__name">
                    <button
                      type="button"
                      className="ext-card__name-btn"
                      title={item.name}
                      onClick={() => {
                        if (!canInstallTemplates) {
                          onViewAll();
                          return;
                        }
                        onSelectTemplate(item);
                      }}
                    >
                      {item.name}
                    </button>
                  </h4>
                  <div className="ext-card__publisher" title={item.catalog_id}>
                    <span>{item.catalog_id}</span>
                    {' · '}
                    <span className="ext-card__publisher-verified">
                      {item.source === 'builtin'
                        ? t('auto.built_in')
                        : t('auto.billing_source_official')}
                    </span>
                  </div>
                </div>
              </div>
              <div className="ext-card__action-slot">
                <Button
                  size="small"
                  autoInsertSpace={false}
                  type={
                    item.installed_release_version === null
                      ? 'primary'
                      : 'default'
                  }
                  disabled={!canInstallTemplates}
                  onClick={() => onSelectTemplate(item)}
                >
                  {templatesT('install')}
                </Button>
              </div>
            </div>
            <p className="ext-card__desc" title={item.description}>
              {item.description}
            </p>
            <div className="ext-card__foot">
              <div className="ext-card__meta">
                <span className="ext-card__kind">{title}</span>
                <span>v{item.release_version}</span>
                {item.installed_release_version !== null ? (
                  <span className="ext-card__status">
                    <span className="ext-card__dot ext-card__dot--active" />
                    {t('auto.current')} v{item.installed_release_version}
                  </span>
                ) : null}
              </div>
            </div>
          </article>
        ))}
      </div>
    </section>
  );
}

export function DiscoverAllShelvesView({
  q,
  csrfToken,
  updateStates,
  activeOperationKey,
  onSelectExtension,
  onInstallOrUpdateCatalog,
  onNavigateCategory,
  onNavigateSettingsPath,
  onClearSearch
}: {
  q?: string;
  csrfToken: string | null;
  updateStates: Record<string, UpdateState>;
  activeOperationKey: string | null;
  onSelectExtension: (row: ExtensionRow) => void;
  onInstallOrUpdateCatalog: (
    entry: SettingsExtensionCatalogEntry,
    update: boolean
  ) => void;
  onNavigateCategory: (category: SettingsExtensionCenterCategory) => void;
  onNavigateSettingsPath: (path: string) => void;
  onClearSearch: () => void;
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');
  const canViewTemplates = can('system_templates.catalog');
  const canInstallTemplates =
    can('system_templates.install') &&
    can('system_templates.preview') &&
    can('system_templates.download') &&
    Boolean(csrfToken);

  const [selectedTemplate, setSelectedTemplate] = useState<{
    name: string;
    body: ApplicationTemplateReference;
  }>();

  const pluginsShelf = useQuery({
    queryKey: settingsExtensionCatalogQueryKey('runtime-extensions', {
      q,
      slot_code: undefined,
      cursor: 'shelf'
    }),
    queryFn: () =>
      fetchSettingsExtensionCatalog('runtime-extensions', {
        q,
        limit: SHELF_LIMIT
      }),
    retry: false
  });
  const mcpShelf = useQuery({
    queryKey: settingsExtensionCatalogQueryKey('mcp', {
      q,
      slot_code: undefined,
      cursor: 'shelf'
    }),
    queryFn: () =>
      fetchSettingsExtensionCatalog('mcp', {
        q,
        limit: SHELF_LIMIT
      }),
    retry: false
  });
  const agentFlowShelf = useQuery({
    queryKey: settingsExtensionCatalogQueryKey('agent-flow', {
      q,
      slot_code: undefined,
      cursor: 'shelf'
    }),
    queryFn: () =>
      fetchSettingsExtensionCatalog('agent-flow', {
        q,
        limit: SHELF_LIMIT
      }),
    retry: false
  });
  const i18nShelf = useQuery({
    queryKey: settingsExtensionCatalogQueryKey('i18n', {
      q,
      slot_code: undefined,
      cursor: 'shelf'
    }),
    queryFn: () =>
      fetchSettingsExtensionCatalog('i18n', {
        q,
        limit: SHELF_LIMIT
      }),
    retry: false
  });
  const templatesShelf = useApplicationTemplateCatalog(canViewTemplates, { q });

  const shelfQueries = [pluginsShelf, mcpShelf, agentFlowShelf, i18nShelf];

  const templateItems = useMemo(
    () =>
      (
        templatesShelf.data?.pages.flatMap(
          (page) => page.application_templates
        ) ?? []
      ).slice(0, SHELF_LIMIT),
    [templatesShelf.data]
  );
  const templateTotal = templatesShelf.data?.pages[0]?.total ?? 0;

  const isInitialLoading =
    shelfQueries.every((query) => query.isLoading) &&
    (!canViewTemplates || templatesShelf.isLoading);

  const anyCatalogError = shelfQueries.some((query) => query.isError);
  const anyStale = shelfQueries.some(
    (query) => query.data?.freshness === 'stale'
  );
  const hasAnyVisibleShelf =
    shelfQueries.some((query) => (query.data?.entries.length ?? 0) > 0) ||
    templateItems.length > 0;

  const retryFailedShelves = () => {
    for (const query of shelfQueries) {
      if (query.isError) void query.refetch();
    }
    if (canViewTemplates && templatesShelf.isError) {
      void templatesShelf.refetch();
    }
  };

  if (isInitialLoading) {
    return <LoadingState compact />;
  }

  return (
    <>
      {anyCatalogError ? (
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
                onNavigateSettingsPath('/settings/network-center/routing-rules')
              }
            >
              {t('extension_market.configure_network_proxy')}
            </Button>
            <Button size="small" onClick={retryFailedShelves}>
              {t('auto.extension_catalog_retry')}
            </Button>
          </div>
        </div>
      ) : anyStale ? (
        <div className="ext-center__notice-line ext-center__notice-line--warning">
          <span>{t('auto.extension_catalog_stale')}</span>
        </div>
      ) : null}

      {!hasAnyVisibleShelf ? (
        q ? (
          <div className="ext-empty">
            <Empty description={t('extension_market.empty_filtered')} />
            <Button onClick={onClearSearch}>
              {t('extension_market.clear_filters')}
            </Button>
          </div>
        ) : (
          <Empty description={t('auto.no_extensions')} />
        )
      ) : (
        EXTENSION_SHELVES.map((shelf, index) => {
          const query = shelfQueries[index];
          const entries = query.data?.entries ?? [];
          const total = query.data?.total_entries ?? entries.length;
          return (
            <div key={shelf.backendCategory} style={{ display: 'contents' }}>
              <ExtensionShelfSection
                title={t(shelf.titleKey)}
                total={total}
                entries={entries}
                updateStates={updateStates}
                activeOperationKey={activeOperationKey}
                onViewAll={() => onNavigateCategory(shelf.targetCategory)}
                onSelectExtension={onSelectExtension}
                onInstallOrUpdateCatalog={onInstallOrUpdateCatalog}
                onNavigateSettingsPath={onNavigateSettingsPath}
              />
              {index === 0 ? (
                <TemplateShelfSection
                  items={templateItems}
                  total={templateTotal}
                  canInstallTemplates={canInstallTemplates}
                  onViewAll={() => onNavigateCategory('application-templates')}
                  onSelectTemplate={(item) =>
                    setSelectedTemplate({
                      name: item.name,
                      body: {
                        catalog_id: item.catalog_id,
                        release_version: item.release_version
                      }
                    })
                  }
                />
              ) : null}
            </div>
          );
        })
      )}

      {selectedTemplate && canViewTemplates ? (
        <SystemTemplateDialog
          mode="import"
          template={selectedTemplate}
          canInstall={canInstallTemplates}
          onClose={() => setSelectedTemplate(undefined)}
        />
      ) : null}
    </>
  );
}
