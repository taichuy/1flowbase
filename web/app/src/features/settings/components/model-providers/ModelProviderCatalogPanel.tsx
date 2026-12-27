import { useTranslation } from 'react-i18next';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import {
  Badge,
  Button,
  Empty,
  Space,
  Table,
  Tag,
  Tooltip,
  Typography
} from 'antd';

import { ScrollableSurface } from '../../../../shared/ui/scrollable-surface/ScrollableSurface';
import type { SettingsPluginFamilyEntry } from '../../api/extensions/plugins';
import type { SettingsModelProviderCatalogEntry } from '../../api/model-providers';
import { ModelProviderOverviewSummary } from '../../pages/settings-page/model-providers/ModelProviderOverviewSummary';
import {
  isPluginArtifactOperational,
  pluginQuarantineReasonText
} from '../../lib/plugin-quarantine';
import { CatalogVersionCell } from './catalog/CatalogVersionCell';
import { i18nText } from '../../../../shared/i18n/text';

function getCatalogDescription(
  family: SettingsPluginFamilyEntry,
  currentCatalogEntry: SettingsModelProviderCatalogEntry | null | undefined
) {
  return (
    family.description?.trim() ||
    currentCatalogEntry?.description_key?.trim() ||
    i18nText('settings', 'auto.no_description_provided')
  );
}

export function ModelProviderCatalogPanel({
  overviewRows,
  entries,
  retained,
  currentCatalogEntries,
  loading,
  switchingProviderCode,
  upgradingProviderCode,
  uninstallingProviderCode,
  onCreate,
  onViewInstances,
  onUpgradeLatest,
  onSwitchVersion,
  onUninstall
}: {
  overviewRows: { key: string; label: string; value: string }[];
  entries: SettingsPluginFamilyEntry[];
  retained?: SettingsPluginFamilyEntry[];
  currentCatalogEntries: Record<
    string,
    SettingsModelProviderCatalogEntry | null
  >;
  loading?: boolean;
  canManage?: boolean;
  switchingProviderCode?: string | null;
  upgradingProviderCode?: string | null;
  uninstallingProviderCode?: string | null;
  onCreate: (entry: SettingsPluginFamilyEntry) => void;
  onViewInstances: (entry: SettingsPluginFamilyEntry) => void;
  onUpgradeLatest: (entry: SettingsPluginFamilyEntry) => void;
  onSwitchVersion: (
    entry: SettingsPluginFamilyEntry,
    installationId: string
  ) => void;
  onUninstall: (entry: SettingsPluginFamilyEntry) => void;
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');
  return (
    <ScrollableSurface className="model-provider-panel__catalog">
      <div className="model-provider-panel__section-head">
        <ModelProviderOverviewSummary rows={overviewRows} />
      </div>

      <Table<SettingsPluginFamilyEntry>
        className="model-provider-panel__catalog-table"
        rowKey="provider_code"
        size="small"
        loading={loading}
        pagination={false}
        dataSource={entries}
        scroll={{ x: 980 }}
        locale={{
          emptyText: (
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={
                loading
                  ? i18nText('settings', 'auto.loading_supplier_catalog')
                  : i18nText('settings', 'auto.suppliers_available_yet')
              }
            />
          )
        }}
        columns={[
          {
            title: i18nText('settings', 'auto.operation'),
            key: 'actions',
            width: 280,
            render: (_: unknown, entry: SettingsPluginFamilyEntry) => {
              const upgrading = upgradingProviderCode === entry.provider_code;
              const uninstalling =
                uninstallingProviderCode === entry.provider_code;
              const currentNodeArtifactAvailable = isPluginArtifactOperational(
                entry.current_local_artifact
              );

              return (
                <Space
                  size={4}
                  className="model-provider-panel__catalog-actions"
                >
                  <Button type="link" onClick={() => onViewInstances(entry)}>
                    {i18nText('settings', 'auto.model_provider_manage_action')}
                  </Button>
                  <Button
                    type="link"
                    disabled={
                      !can('model_providers.instances.create') ||
                      uninstalling ||
                      !currentNodeArtifactAvailable
                    }
                    onClick={() => onCreate(entry)}
                  >
                    {i18nText('settings', 'auto.new')}
                  </Button>
                  <Tooltip
                    title={
                      entry.has_update
                        ? undefined
                        : entry.latest_version === null
                          ? i18nText('settings', 'auto.update_check_failed')
                          : i18nText(
                              'settings',
                              'auto.currently_latest_version'
                            )
                    }
                  >
                    <span>
                      <Badge
                        dot={entry.has_update && !upgrading}
                        color="gold"
                        title={
                          entry.has_update
                            ? i18nText('settings', 'auto.updates_available')
                            : undefined
                        }
                      >
                        <Button
                          type="link"
                          loading={upgrading}
                          disabled={
                            !can('model_provider_plugins.families.upgrade') ||
                            !entry.has_update ||
                            uninstalling
                          }
                          onClick={() => onUpgradeLatest(entry)}
                        >
                          {i18nText('settings', 'auto.update')}
                        </Button>
                      </Badge>
                    </span>
                  </Tooltip>
                  <Button
                    danger
                    type="link"
                    disabled={!can('model_provider_plugins.families.delete')}
                    loading={uninstalling}
                    onClick={() => onUninstall(entry)}
                  >
                    {i18nText('settings', 'auto.uninstall_plugin')}
                  </Button>
                </Space>
              );
            }
          },
          {
            title: i18nText('settings', 'auto.name'),
            key: 'provider',
            width: 180,
            render: (_, entry) => (
              <div className="model-provider-panel__catalog-name">
                <Typography.Text strong>{entry.display_name}</Typography.Text>
              </div>
            )
          },
          {
            title: i18nText('settings', 'auto.status'),
            key: 'status',
            width: 190,
            render: (_, entry) => (
              <Space
                wrap
                size={[6, 6]}
                className="model-provider-panel__catalog-status"
              >
                <Tag
                  color={
                    isPluginArtifactOperational(entry.current_local_artifact)
                      ? 'green'
                      : 'default'
                  }
                >
                  {isPluginArtifactOperational(entry.current_local_artifact)
                    ? i18nText('settings', 'auto.available')
                    : i18nText('settings', 'auto.unavailable')}
                </Tag>
                <Tag>{entry.model_discovery_mode}</Tag>
              </Space>
            )
          },
          {
            title: i18nText('settings', 'auto.version'),
            key: 'version',
            width: 220,
            render: (_, entry) => (
              <CatalogVersionCell
                entry={entry}
                canSwitch={can('model_provider_plugins.families.switch')}
                switching={switchingProviderCode === entry.provider_code}
                uninstalling={uninstallingProviderCode === entry.provider_code}
                quarantineReason={pluginQuarantineReasonText(
                  entry.current_local_artifact.quarantine_reason_code,
                  t
                )}
                onSwitchVersion={onSwitchVersion}
              />
            )
          },
          {
            title: i18nText('settings', 'auto.description'),
            key: 'summary',
            width: 200,
            render: (_, entry) => {
              const currentCatalogEntry =
                currentCatalogEntries[entry.provider_code];
              const description = getCatalogDescription(
                entry,
                currentCatalogEntry
              );

              return (
                <div className="model-provider-panel__catalog-description">
                  <Typography.Paragraph
                    className="model-provider-panel__catalog-description-text"
                    ellipsis={{ rows: 2, tooltip: description }}
                  >
                    {description}
                  </Typography.Paragraph>
                </div>
              );
            }
          }
        ]}
      />
      {retained && retained.length > 0 && (
        <details>
          <summary>
            {i18nText('settings', 'auto.uninstalled_provider_instances')} ({retained.length})
          </summary>
          <Space wrap>
            {retained.map((entry) => (
              <Button
                key={entry.provider_code}
                type="link"
                onClick={() => onViewInstances(entry)}
              >
                {entry.display_name}
              </Button>
            ))}
          </Space>
        </details>
      )}
    </ScrollableSurface>
  );
}
