import { useConsoleOperationAccess } from '../../../../../state/console-operation-access';
import { useMemo, useState } from 'react';

import QuestionCircleOutlined from '@ant-design/icons/es/icons/QuestionCircleOutlined';
import {
  Alert,
  Button,
  Empty,
  Modal,
  Select,
  Tag,
  Tooltip,
  Typography
} from 'antd';

import { ScrollableSurface } from '../../../../../shared/ui/scrollable-surface/ScrollableSurface';
import type {
  SettingsPluginCompatibilityOverride,
  SettingsOfficialPluginCatalogEntry,
  SettingsPluginFamilyEntry
} from '../../../api/extensions/plugins';
import { i18nText } from '../../../../../shared/i18n/text';
import { OfficialPluginInstallConfirmContent } from './OfficialPluginUpgradeConfirmation';
import { confirmOfficialPluginUpgrade } from './official-plugin-upgrade-confirmation';

type InstallState = 'idle' | 'installing' | 'success' | 'failed';
const BELOW_MINIMUM_HOST_VERSION = 'below_minimum_host_version';
const UPDATE_STATUS_UNKNOWN = 'update_status_unknown';

function isBelowMinimumHostVersion(entry: SettingsOfficialPluginCatalogEntry) {
  return entry.compatibility_status === BELOW_MINIMUM_HOST_VERSION;
}

function getInstallButtonLabel(
  entry: SettingsOfficialPluginCatalogEntry,
  installState: InstallState,
  activePluginId: string | null
) {
  if (activePluginId === entry.plugin_id && installState === 'installing') {
    return i18nText('settings', 'auto.installing');
  }

  if (
    entry.install_status === 'assigned' ||
    (activePluginId === entry.plugin_id && installState === 'success')
  ) {
    return i18nText('settings', 'auto.installed_workspace');
  }

  if (entry.install_status === 'uninstalled') {
    return i18nText('settings', 'auto.reinstall');
  }

  if (activePluginId === entry.plugin_id && installState === 'failed') {
    return i18nText('settings', 'auto.retry_installation');
  }

  if (isBelowMinimumHostVersion(entry)) {
    return i18nText('settings', 'auto.still_install');
  }

  return i18nText('settings', 'auto.install_workspace');
}

function compareOfficialVersion(left: string, right: string) {
  return left.localeCompare(right, undefined, {
    numeric: true,
    sensitivity: 'base'
  });
}

function pickPreferredOfficialEntry(
  current: SettingsOfficialPluginCatalogEntry,
  candidate: SettingsOfficialPluginCatalogEntry,
  family: SettingsPluginFamilyEntry | undefined
) {
  if (family?.latest_version) {
    const currentMatchesFamilyLatest =
      current.latest_version === family.latest_version;
    const candidateMatchesFamilyLatest =
      candidate.latest_version === family.latest_version;

    if (currentMatchesFamilyLatest !== candidateMatchesFamilyLatest) {
      return candidateMatchesFamilyLatest ? candidate : current;
    }
  }

  const versionComparison = compareOfficialVersion(
    candidate.latest_version,
    current.latest_version
  );
  if (versionComparison !== 0) {
    return versionComparison > 0 ? candidate : current;
  }

  const statusScore = {
    assigned: 2,
    installed: 1,
    uninstalled: 0,
    not_installed: 0
  } as const;
  const currentStatusScore = statusScore[current.install_status];
  const candidateStatusScore = statusScore[candidate.install_status];

  if (currentStatusScore !== candidateStatusScore) {
    return candidateStatusScore > currentStatusScore ? candidate : current;
  }

  return compareOfficialVersion(candidate.plugin_id, current.plugin_id) > 0
    ? candidate
    : current;
}

const OFFICIAL_PLUGIN_RELEASES_URL =
  'https://github.com/taichuy/1flowbase-official-plugins/releases';
const DEFAULT_PROVIDER_ICON_SRC = '/icon.svg';
const INSTALL_CONFIRM_MODAL_WIDTH = 640;

function openExternal(url: string) {
  window.open(url, '_blank', 'noopener,noreferrer');
}

function getOfficialPluginIconSrc(entry: SettingsOfficialPluginCatalogEntry) {
  return entry.icon?.trim() || DEFAULT_PROVIDER_ICON_SRC;
}

function getTagColor(tag: string) {
  switch (tag) {
    case 'latest':
      return 'gold';
    case 'active':
      return 'green';
    case 'installed':
      return 'blue';
    case 'installing':
      return 'processing';
    case 'failed':
      return 'red';
    case BELOW_MINIMUM_HOST_VERSION:
      return 'orange';
    case 'hybrid':
      return 'purple';
    case 'dynamic':
      return 'cyan';
    case 'static':
      return 'default';
    default:
      return 'default';
  }
}

function OfficialPluginTagLabel({ tag }: { tag: string }) {
  let label: string;
  let help: string;
  switch (tag) {
    case 'active': return i18nText('settings', 'auto.enabled_alt');
    case 'installed': return i18nText('settings', 'auto.network_center_proxy_plugin_installed');
    case 'installing': return i18nText('settings', 'auto.installing');
    case 'failed': return i18nText('settings', 'auto.request_log_failed');
    case BELOW_MINIMUM_HOST_VERSION: return i18nText('settings', 'auto.host_version_risk');
    case UPDATE_STATUS_UNKNOWN: return i18nText('settings', 'auto.update_check_failed');
    case 'artifact_missing': return i18nText('settings', 'auto.product_missing');
    case 'uninstalled': return i18nText('settings', 'auto.uninstalled');
    case 'latest':
      label = i18nText('settings', 'auto.latest_version');
      help = i18nText('settings', 'auto.indicates_version_already_latest_official_version');
      break;
    case 'hybrid':
      label = i18nText('settings', 'discovery.hybrid');
      help = i18nText('settings', 'auto.discovery_mode_preset_model_list_plus_dynamically_pull_model_list');
      break;
    case 'dynamic':
      label = i18nText('settings', 'discovery.dynamic');
      help = i18nText('settings', 'auto.discovery_mode_dynamically_pull_list_models_runtime');
      break;
    case 'static':
      label = i18nText('settings', 'discovery.static');
      help = i18nText('settings', 'auto.discovery_mode_use_preset_model_list_plug');
      break;
    default: return tag;
  }
  return (
    <span className="model-provider-panel__tag-label">
      {label}
      <Tooltip title={help}>
        <QuestionCircleOutlined className="model-provider-panel__tag-help" />
      </Tooltip>
    </span>
  );
}

function getStatusTags(
  entry: SettingsOfficialPluginCatalogEntry,
  family: SettingsPluginFamilyEntry | undefined,
  installState: InstallState,
  activePluginId: string | null
) {
  const tags: string[] = [];

  if (family && entry.install_status !== 'uninstalled') {
    tags.push(family.current_version);
    tags.push(
      family.latest_version === null
        ? UPDATE_STATUS_UNKNOWN
        : family.has_update
          ? family.latest_version
          : 'latest'
    );
    if (isBelowMinimumHostVersion(entry)) {
      tags.push(BELOW_MINIMUM_HOST_VERSION);
    }
    tags.push(entry.model_discovery_mode);
    return tags;
  }

  tags.push(entry.latest_version);

  if (activePluginId === entry.plugin_id && installState === 'installing') {
    tags.push('installing');
  } else if (entry.install_status === 'assigned') {
    tags.push('active');
  } else if (entry.install_status === 'installed') {
    tags.push('installed');
  } else if (entry.install_status === 'uninstalled') {
    tags.push(family?.installation_status === 'assigned' ? 'artifact_missing' : 'uninstalled');
  } else if (activePluginId === entry.plugin_id && installState === 'failed') {
    tags.push('failed');
  } else {
    tags.push('latest');
  }

  if (isBelowMinimumHostVersion(entry)) {
    tags.push(BELOW_MINIMUM_HOST_VERSION);
  }

  tags.push(entry.model_discovery_mode);
  return tags;
}

function OfficialPluginCard({
  entry,
  family,
  installState,
  activePluginId,
  upgradingProviderCode,
  modal,
  onInstall,
  onUpgradeLatest
}: {
  entry: SettingsOfficialPluginCatalogEntry;
  family: SettingsPluginFamilyEntry | undefined;
  canManage?: boolean;
  installState: InstallState;
  activePluginId: string | null;
  upgradingProviderCode: string | null;
  modal: ReturnType<typeof Modal.useModal>[0];
  onInstall: (
    entry: SettingsOfficialPluginCatalogEntry,
    compatibilityOverride?: SettingsPluginCompatibilityOverride
  ) => void;
  onUpgradeLatest: (
    entry: SettingsOfficialPluginCatalogEntry,
    compatibilityOverride?: SettingsPluginCompatibilityOverride
  ) => void;
}) {
  const can = useConsoleOperationAccess();
  const installing =
    activePluginId === entry.plugin_id && installState === 'installing';
  const installed =
    entry.install_status === 'assigned' ||
    (activePluginId === entry.plugin_id && installState === 'success');
  const upgrading = upgradingProviderCode === entry.provider_code;
  const belowMinimumHostVersion = isBelowMinimumHostVersion(entry);
  const activeFamily =
    entry.install_status === 'uninstalled' ? undefined : family;
  const buttonLabel = activeFamily
    ? activeFamily.latest_version === null
      ? i18nText('settings', 'auto.update_check_failed')
      : activeFamily.has_update
        ? upgrading
          ? i18nText('settings', 'auto.upgrading')
          : belowMinimumHostVersion
            ? i18nText('settings', 'auto.still_update')
            : i18nText('settings', 'auto.upgrade_latest_version')
        : i18nText('settings', 'auto.currently_latest_version')
    : getInstallButtonLabel(entry, installState, activePluginId);
  const canInstall = can(activeFamily ? 'model_provider_plugins.families.upgrade' : 'model_provider_plugins.install.official');
  const buttonDisabled = !canInstall || (activeFamily ? !activeFamily.has_update : installed);
  const installCompatibilityOverride = belowMinimumHostVersion
    ? ({
        reason: BELOW_MINIMUM_HOST_VERSION,
        acknowledged_current_host_version: entry.current_host_version,
        acknowledged_minimum_host_version: entry.minimum_host_version
      } satisfies SettingsPluginCompatibilityOverride)
    : undefined;

  function confirmInstall() {
    if (!canInstall) return;
    if (activeFamily) {
      confirmOfficialPluginUpgrade({
        modal,
        entry,
        family: activeFamily,
        upgrading,
        onUpgradeLatest
      });
      return;
    }

    void modal.confirm({
      title: i18nText('settings', 'auto.install_plugin'),
      icon: null,
      centered: true,
      width: INSTALL_CONFIRM_MODAL_WIDTH,
      okText: buttonLabel,
      cancelText: i18nText('settings', 'auto.cancel'),
      okButtonProps: {
        loading: installing || upgrading,
        disabled: buttonDisabled
      },
      content: (
        <OfficialPluginInstallConfirmContent
          entry={entry}
          family={activeFamily}
          belowMinimumHostVersion={belowMinimumHostVersion}
        />
      ),
      onOk: async () => {
        onInstall(entry, installCompatibilityOverride);
      }
    });
  }

  return (
    <article className="model-provider-panel__official-card">
      <div className="model-provider-panel__catalog-item-main">
        <div className="model-provider-panel__catalog-item-title-row">
          <img
            className="model-provider-panel__provider-icon"
            src={getOfficialPluginIconSrc(entry)}
            alt=""
            aria-hidden="true"
            loading="lazy"
            onError={(event) => {
              const image = event.currentTarget;
              if (image.src.endsWith(DEFAULT_PROVIDER_ICON_SRC)) {
                return;
              }
              image.src = DEFAULT_PROVIDER_ICON_SRC;
            }}
          />
          <Typography.Title level={5}>{entry.display_name}</Typography.Title>
        </div>
        <div className="model-provider-panel__catalog-item-tag-row">
          {getStatusTags(entry, family, installState, activePluginId).map(
            (tag) => (
              <Tag key={`${entry.plugin_id}-${tag}`} color={getTagColor(tag)}>
                <OfficialPluginTagLabel tag={tag} />
              </Tag>
            )
          )}
        </div>
        {entry.description ? (
          <Typography.Paragraph className="model-provider-panel__official-card-description">
            {entry.description}
          </Typography.Paragraph>
        ) : null}
      </div>

      {(
        <div className="model-provider-panel__catalog-item-actions">
          {entry.help_url ? (
            <Button onClick={() => openExternal(entry.help_url!)}>
              {i18nText('settings', 'auto.documentation')}
            </Button>
          ) : null}
          <Button
            type={buttonDisabled ? 'default' : 'primary'}
            loading={installing || upgrading}
            disabled={buttonDisabled}
            onClick={confirmInstall}
          >
            {buttonLabel}
          </Button>
        </div>
      )}
    </article>
  );
}

export function OfficialPluginInstallPanel({
  sourceMeta,
  entries,
  catalogErrorMessage,
  familiesByProviderCode,
  loading,
  searchQuery,
  activePluginId,
  installState,
  upgradingProviderCode,
  onInstall,
  onOpenUpload,
  onSearchQueryChange,
  onRetryCatalog,
  onUpgradeLatest
}: {
  sourceMeta: {
    sourceKind: string;
    sourceLabel: string;
    registryUrl: string;
    sourceFreshness: 'fresh' | 'stale';
  } | null;
  entries: SettingsOfficialPluginCatalogEntry[];
  catalogErrorMessage?: string | null;
  familiesByProviderCode: Record<string, SettingsPluginFamilyEntry | undefined>;
  loading?: boolean;
  canManage?: boolean;
  searchQuery: string;
  activePluginId: string | null;
  installState: InstallState;
  upgradingProviderCode: string | null;
  onInstall: (
    entry: SettingsOfficialPluginCatalogEntry,
    compatibilityOverride?: SettingsPluginCompatibilityOverride
  ) => void;
  onOpenUpload: () => void;
  onSearchQueryChange: (query: string) => void;
  onRetryCatalog: () => void;
  onUpgradeLatest: (
    entry: SettingsOfficialPluginCatalogEntry,
    compatibilityOverride?: SettingsPluginCompatibilityOverride
  ) => void;
}) {
  const can = useConsoleOperationAccess();
  const [modal, contextHolder] = Modal.useModal();
  const [selectedPluginId, setSelectedPluginId] = useState<string | null>(null);
  const normalizedEntries = useMemo(() => {
    const grouped = new Map<string, SettingsOfficialPluginCatalogEntry>();

    for (const entry of entries) {
      const existing = grouped.get(entry.provider_code);
      if (!existing) {
        grouped.set(entry.provider_code, entry);
        continue;
      }

      grouped.set(
        entry.provider_code,
        pickPreferredOfficialEntry(
          existing,
          entry,
          familiesByProviderCode[entry.provider_code]
        )
      );
    }

    return Array.from(grouped.values());
  }, [entries, familiesByProviderCode]);
  const visibleEntries = useMemo(() => {
    if (!selectedPluginId) {
      return normalizedEntries;
    }

    return normalizedEntries.filter(
      (entry) => entry.plugin_id === selectedPluginId
    );
  }, [normalizedEntries, selectedPluginId]);

  return (
    <ScrollableSurface className="model-provider-panel__official">
      {contextHolder}
      <div className="model-provider-panel__section-head">
        <div>
          <Typography.Title level={5}>
            {i18nText('settings', 'auto.model_providers')}
          </Typography.Title>
          {sourceMeta ? (
            <Typography.Text type="secondary">
              {i18nText('settings', 'auto.provider_catalog_source_description', {
                source: sourceMeta.sourceLabel
              })}
            </Typography.Text>
          ) : null}
          <div className="model-provider-panel__official-toolbar">
            {can('model_provider_plugins.install.upload') ? (
              <Button onClick={onOpenUpload}>
                {i18nText('settings', 'auto.upload_plugin')}
              </Button>
            ) : null}
            {sourceMeta ? (
              <Button onClick={() => openExternal(sourceMeta.registryUrl)}>
                {i18nText('settings', 'auto.source')}
              </Button>
            ) : null}
            <Button onClick={() => openExternal(OFFICIAL_PLUGIN_RELEASES_URL)}>
              {i18nText('settings', 'auto.go_warehouse_download')}
            </Button>
          </div>
        </div>
      </div>
      <Select
        allowClear
        showSearch
        className="model-provider-panel__official-select"
        placeholder={i18nText(
          'settings',
          'auto.drop_down_search_installable_vendors'
        )}
        optionFilterProp="label"
        filterOption={false}
        searchValue={searchQuery}
        value={selectedPluginId}
        onChange={(value) => setSelectedPluginId(value ?? null)}
        onSearch={(value) => {
          setSelectedPluginId(null);
          onSearchQueryChange(value);
        }}
        options={normalizedEntries.map((entry) => ({
          value: entry.plugin_id,
          label: `${entry.display_name} / ${entry.protocol}`
        }))}
      />

      {sourceMeta?.sourceFreshness === 'stale' ? (
        <Alert
          type="warning"
          showIcon
          title={i18nText('settings', 'auto.official_supplier_catalog_stale')}
        />
      ) : null}

      {catalogErrorMessage ? (
        <Alert
          type="error"
          showIcon
          title={catalogErrorMessage}
          action={
            <Button size="small" onClick={onRetryCatalog}>
              {i18nText('settings', 'auto.reload_official_supplier_catalog')}
            </Button>
          }
        />
      ) : null}

      {normalizedEntries.length === 0 ? (
        catalogErrorMessage ? null : (
          <div className="model-provider-panel__empty">
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={
                loading
                  ? i18nText(
                      'settings',
                      'auto.loading_official_supplier_catalog'
                    )
                  : i18nText(
                      'settings',
                      'auto.currently_official_supplier_install'
                    )
              }
            />
          </div>
        )
      ) : (
        <div className="model-provider-panel__official-grid">
          {visibleEntries.map((entry) => (
            <OfficialPluginCard
              key={entry.plugin_id}
              entry={entry}
              family={familiesByProviderCode[entry.provider_code]}
              installState={installState}
              activePluginId={activePluginId}
              upgradingProviderCode={upgradingProviderCode}
              modal={modal}
              onInstall={onInstall}
              onUpgradeLatest={onUpgradeLatest}
            />
          ))}
        </div>
      )}
    </ScrollableSurface>
  );
}
