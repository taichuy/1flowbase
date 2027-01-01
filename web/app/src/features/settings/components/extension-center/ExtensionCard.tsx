import { extensionHostUpgradeMessage } from '../../lib/extension-risk-warning';
import { ExtensionProgress } from './ExtensionProgress';
import { useFamilyActivity } from '../../hooks/useExtensionActivity';
import { useState, type ReactNode } from 'react';
import { Badge, Button, Switch, Tooltip } from 'antd';
import { useTranslation } from 'react-i18next';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import type {
  SettingsExtensionCatalogEntry,
  SettingsInstalledExtension
} from '../../api/extensions/extensions';
import {
  isPluginQuarantinedState,
  pluginQuarantineReasonText
} from '../../lib/plugin-quarantine';
import {
  extensionApplicationStatusLabel,
  extensionCategoryLabel,
  extensionSourceLabel,
  extensionDescription,
  extensionIcon,
  extensionIdentifierLabel,
  extensionKey,
  extensionName,
  extensionSlotGroup,
  extensionSource,
  extensionVersion,
  isFamilyUninstallRow,
  isInstalledRow,
  isPluginFamilyCategory,
  type ExtensionRow,
  type UpdateState
} from '../../pages/settings-page/extension-center-presentation';

function monogramOf(name: string): string {
  const cleaned = name.trim();
  if (!cleaned) return 'P';
  const firstCode = Array.from(cleaned)[0] ?? 'P';
  return firstCode.toUpperCase();
}

function ExtensionCardPrimaryControl({
  row,
  name,
  rowKey,
  updateState,
  activeOperationKey,
  onToggleActivation,
  onOpenApplicationFlow,
  onInstallOrUpdateCatalog
}: {
  row: ExtensionRow;
  name: string;
  rowKey: string;
  updateState: UpdateState;
  activeOperationKey: string | null;
  onToggleActivation?: (installationId: string, enabled: boolean) => void;
  onOpenApplicationFlow?: (row: SettingsInstalledExtension) => void;
  onInstallOrUpdateCatalog?: (
    entry: SettingsExtensionCatalogEntry,
    update: boolean
  ) => void;
}) {
  const busy = useFamilyActivity(rowKey);
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');

  if (isInstalledRow(row)) {
    if (isPluginFamilyCategory(row.category)) {
      const checked =
        row.status !== 'uninstalled' && row.desired_state !== 'disabled';
      const disabled =
        Boolean(busy) ||
        row.status === 'uninstalled' ||
        !can(
          row.desired_state === 'disabled'
            ? 'extension_center.installed.enable'
            : 'extension_center.installed.disable'
        );
      const switchControl = (
        <Switch
          size="small"
          aria-label={`${name} ${t('auto.enabled')}`}
          checked={checked}
          disabled={disabled}
          loading={busy === 'enable' || busy === 'disable'}
          onChange={(enabled) => onToggleActivation?.(row.id, enabled)}
        />
      );
      return row.category === 'host-extensions' ? (
        <Tooltip title={t('auto.extension_activation_requires_restart')}>
          {switchControl}
        </Tooltip>
      ) : (
        switchControl
      );
    }

    if (row.application_action !== 'none') {
      const applied = row.application_status === 'applied';
      const requiredOp =
        row.application_action === 'import_mcp'
          ? 'import_official_mcp_bundle'
          : row.application_action === 'activate_i18n'
            ? 'i18n_catalog.update.activate'
            : 'applications.orchestration.template.import';
      return (
        <Button
          size="small"
          autoInsertSpace={false}
          type={applied ? 'default' : 'primary'}
          disabled={applied || !can(requiredOp)}
          onClick={() => onOpenApplicationFlow?.(row)}
        >
          {applied
            ? t('auto.extension_application_applied')
            : row.application_action === 'activate_i18n'
              ? t('auto.activate')
              : t('auto.apply_to_workspace')}
        </Button>
      );
    }
    return null;
  }

  if (row.catalog_source === 'builtin') {
    return null;
  }

  const isCatalogInstalled = row.installation_status === 'installed';
  const isAlreadyUpToDate =
    isCatalogInstalled &&
    row.current_version !== null &&
    row.current_version === row.version &&
    updateState !== 'update_available' &&
    updateState !== 'checking' &&
    updateState !== 'unknown_error';
  const dataState = !isCatalogInstalled ? row.installation_status : updateState;

  if (isAlreadyUpToDate) {
    return (
      <span data-update-state={dataState}>
        <Button size="small" autoInsertSpace={false} disabled>
          {t('auto.network_center_proxy_plugin_installed')}
        </Button>
      </span>
    );
  }

  const upgradeMessage = extensionHostUpgradeMessage(row, t);
  if (upgradeMessage) {
    return (
      <Tooltip title={upgradeMessage}>
        <Button
          size="small"
          data-update-state={dataState}
          aria-disabled="true"
          aria-description={upgradeMessage}
          className="ext-card__upgrade-required"
        >
          {t('auto.extension_host_upgrade_required')}
        </Button>
      </Tooltip>
    );
  }

  const dotColor = !isCatalogInstalled
    ? 'transparent'
    : updateState === 'update_available'
      ? 'var(--status-waiting)'
      : updateState === 'unknown_error'
        ? 'var(--status-failed)'
        : 'transparent';

  return (
    <span data-update-state={dataState}>
      <Badge dot color={dotColor}>
        <Button
          size="small"
          autoInsertSpace={false}
          type={
            !isCatalogInstalled || updateState === 'update_available'
              ? 'primary'
              : 'default'
          }
          loading={busy === 'install' || busy === 'upgrade'}
          disabled={
            Boolean(busy) ||
            !can(
              isCatalogInstalled
                ? 'extension_center.update'
                : 'extension_center.install'
            ) ||
            (activeOperationKey !== null && activeOperationKey !== rowKey)
          }
          onClick={() => onInstallOrUpdateCatalog?.(row, isCatalogInstalled)}
        >
          {isCatalogInstalled
            ? t('auto.update')
            : row.installation_status === 'uninstalled'
              ? t('auto.reinstall')
              : t('auto.install')}
        </Button>
      </Badge>
    </span>
  );
}

export function WorkerIsolationStatus({
  row
}: {
  row: SettingsInstalledExtension;
}) {
  const { t } = useTranslation('settings');
  if (row.status === 'uninstalled') return null;
  const label =
    row.os_isolation_mode === 'process_hardened'
      ? t('extension_market.worker_process_hardened')
      : row.os_isolation_mode === 'portable_env_only'
        ? t('extension_market.worker_portable_env_only')
        : null;
  return label ? <span className="ext-card__status">{label}</span> : null;
}

function ExtensionCardRuntimeStatus({ row }: { row: ExtensionRow }) {
  const { t } = useTranslation('settings');

  if (!isInstalledRow(row)) {
    if (row.installation_status === 'installed') {
      return (
        <span className="ext-card__status">
          <span className="ext-card__dot ext-card__dot--active" />
          {row.current_version
            ? `${t('auto.current')} v${row.current_version}`
            : t('auto.network_center_proxy_plugin_installed')}
        </span>
      );
    }
    return row.host_version_requirement ? (
      <span>{row.host_version_requirement}</span>
    ) : null;
  }

  if (row.status === 'uninstalled') {
    return (
      <span className="ext-card__status">
        <span className="ext-card__dot" />
        {t('auto.uninstalled')}
      </span>
    );
  }

  const quarantineReason = pluginQuarantineReasonText(
    row.quarantine_reason_code,
    t,
    row.host_version_requirement
  );
  const quarantined = isPluginQuarantinedState(row);

  const statusNodes: ReactNode[] = [];
  if (row.runtime_status) {
    const isFailedState =
      row.runtime_status === 'load_failed' ||
      (quarantined && row.runtime_status !== 'active');
    const dotClass =
      row.runtime_status === 'active'
        ? 'ext-card__dot ext-card__dot--active'
        : isFailedState
          ? 'ext-card__dot ext-card__dot--failed'
          : 'ext-card__dot';
    const label =
      row.runtime_status === 'active'
        ? t('auto.running')
        : row.runtime_status === 'load_failed'
          ? t('auto.plugin_runtime_load_failed')
          : isFailedState && row.availability_status === 'install_incomplete'
            ? t('auto.incomplete_installation')
            : row.runtime_status === 'inactive'
              ? t('auto.plugin_runtime_inactive')
              : row.runtime_status;
    const statusNode = (
      <span
        key="runtime"
        className="ext-card__status"
        data-testid="plugin-runtime-status"
        data-runtime-status={row.runtime_status}
        data-quarantine-reason={row.quarantine_reason_code ?? undefined}
      >
        <span className={dotClass} />
        {label}
      </span>
    );
    statusNodes.push(
      quarantineReason && isFailedState ? (
        <Tooltip key="runtime" title={quarantineReason}>
          {statusNode}
        </Tooltip>
      ) : (
        statusNode
      )
    );
  } else if (quarantined) {
    const fallbackStatus = (
      <span
        key="quarantine"
        className="ext-card__status"
        data-testid="plugin-runtime-status"
        data-quarantine-reason={row.quarantine_reason_code ?? undefined}
      >
        <span className="ext-card__dot ext-card__dot--failed" />
        {row.availability_status === 'install_incomplete'
          ? t('auto.incomplete_installation')
          : t('auto.plugin_runtime_load_failed')}
      </span>
    );
    statusNodes.push(
      quarantineReason ? (
        <Tooltip key="quarantine" title={quarantineReason}>
          {fallbackStatus}
        </Tooltip>
      ) : (
        fallbackStatus
      )
    );
  }

  if (row.availability_status === 'pending_restart') {
    statusNodes.push(
      <span
        key="availability"
        className="ext-card__status"
        data-testid="plugin-availability-status"
        data-availability-status="pending_restart"
      >
        <span className="ext-card__dot ext-card__dot--warning" />
        {t('auto.plugin_pending_restart')}
      </span>
    );
  }

  if (statusNodes.length > 0) {
    return <>{statusNodes}</>;
  }

  return (
    <span>{extensionApplicationStatusLabel(row.application_status, t)}</span>
  );
}

function ExtensionCardLinks({
  row,
  rowKey,
  updateState,
  activeOperationKey,
  deletingInstalledExtensionId,
  accessibleSettingsPaths,
  onSelect,
  onSyncInstalledUpdate,
  onReinstallInstalled,
  onUninstallInstalled,
  onNavigateSettingsPath
}: {
  row: ExtensionRow;
  rowKey: string;
  updateState: UpdateState;
  activeOperationKey: string | null;
  deletingInstalledExtensionId: string | null;
  accessibleSettingsPaths?: ReadonlySet<string>;
  onSelect: (row: ExtensionRow) => void;
  onSyncInstalledUpdate?: (row: SettingsInstalledExtension) => void;
  onReinstallInstalled?: (row: SettingsInstalledExtension) => void;
  onUninstallInstalled?: (installationId: string) => void;
  onNavigateSettingsPath?: (path: string) => void;
}) {
  const busy = useFamilyActivity(rowKey);
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');
  const installed = isInstalledRow(row);

  const canOpenSettingsPath =
    installed &&
    Boolean(row.settings_path) &&
    (row.settings_path === '/settings/network-center/proxy-types' ||
      !accessibleSettingsPaths ||
      accessibleSettingsPaths.size === 0 ||
      accessibleSettingsPaths.has(row.settings_path!));

  return (
    <div className="ext-card__links">
      {installed && row.status !== 'uninstalled' ? (
        <span data-update-state={updateState}>
          {(updateState === 'update_available' ||
            updateState === 'unknown_error' ||
            activeOperationKey === rowKey) && (
            <Tooltip
              title={
                updateState === 'unknown_error'
                  ? t('auto.update_check_failed')
                  : t('auto.update_available')
              }
            >
              <Button
                size="small"
                type="link"
                className="ext-card__link-btn"
                loading={busy === 'install' || busy === 'upgrade'}
                disabled={
                  Boolean(busy) ||
                  !can('extension_center.update') ||
                  updateState !== 'update_available' ||
                  (activeOperationKey !== null && activeOperationKey !== rowKey)
                }
                onClick={() => onSyncInstalledUpdate?.(row)}
              >
                {t('auto.sync_latest')}
              </Button>
            </Tooltip>
          )}
        </span>
      ) : null}

      {installed &&
      isFamilyUninstallRow(row) &&
      row.status === 'uninstalled' ? (
        <button
          type="button"
          className="ext-card__text-btn"
          disabled={Boolean(busy) || !can('extension_center.install')}
          onClick={() => onReinstallInstalled?.(row)}
        >
          {t('auto.reinstall')}
        </button>
      ) : null}

      {installed && row.application_action === 'configure_model_provider' ? (
        <button
          type="button"
          className="ext-card__text-btn"
          onClick={() => {
            if (onNavigateSettingsPath) {
              onNavigateSettingsPath('/settings/model-providers/providers');
            } else {
              window.location.assign('/settings/model-providers/providers');
            }
          }}
        >
          {t('auto.configure_provider')}
        </button>
      ) : canOpenSettingsPath && row.settings_path ? (
        <button
          type="button"
          className="ext-card__text-btn"
          onClick={() => onNavigateSettingsPath?.(row.settings_path!)}
        >
          {t('extension_market.open_plugin_settings')}
        </button>
      ) : null}

      {installed &&
      isFamilyUninstallRow(row) &&
      row.status !== 'uninstalled' &&
      onUninstallInstalled ? (
        <button
          type="button"
          className="ext-card__text-btn ext-card__text-btn--danger"
          disabled={
            Boolean(busy) ||
            !can('extension_center.installed.delete') ||
            (deletingInstalledExtensionId !== null &&
              deletingInstalledExtensionId !== row.id)
          }
          onClick={() => onUninstallInstalled(row.id)}
        >
          {t('auto.uninstall_plugin')}
        </button>
      ) : null}

      <button
        type="button"
        className="ext-card__text-btn"
        onClick={() => onSelect(row)}
      >
        {t('auto.view')}
      </button>
    </div>
  );
}

export function ExtensionCard({
  row,
  updateState,
  activeOperationKey,
  deletingInstalledExtensionId,
  accessibleSettingsPaths,
  onSelect,
  onToggleActivation,
  onInstallOrUpdateCatalog,
  onSyncInstalledUpdate,
  onReinstallInstalled,
  onUninstallInstalled,
  onOpenApplicationFlow,
  onNavigateSettingsPath
}: {
  row: ExtensionRow;
  updateState: UpdateState;
  activeOperationKey: string | null;
  deletingInstalledExtensionId: string | null;
  accessibleSettingsPaths?: ReadonlySet<string>;
  onSelect: (row: ExtensionRow) => void;
  onToggleActivation?: (installationId: string, enabled: boolean) => void;
  onInstallOrUpdateCatalog?: (
    entry: SettingsExtensionCatalogEntry,
    update: boolean
  ) => void;
  onSyncInstalledUpdate?: (row: SettingsInstalledExtension) => void;
  onReinstallInstalled?: (row: SettingsInstalledExtension) => void;
  onUninstallInstalled?: (installationId: string) => void;
  onOpenApplicationFlow?: (row: SettingsInstalledExtension) => void;
  onNavigateSettingsPath?: (path: string) => void;
}) {
  const { t } = useTranslation('settings');
  const [failedIconSrc, setFailedIconSrc] = useState<string | null>(null);

  const rowKey = extensionKey(row);
  const activity = useFamilyActivity(rowKey);
  const name = extensionName(row);
  const identifier = extensionIdentifierLabel(row);
  const description = extensionDescription(row);
  const iconSrc = extensionIcon(row);
  const iconFailed = Boolean(iconSrc && failedIconSrc === iconSrc);
  const source = extensionSource(row);
  const slotGroup = extensionSlotGroup(row);

  const sourceBadge = extensionSourceLabel(source, t);

  const isOfficialSource =
    source === 'builtin' ||
    source === 'official' ||
    source === 'official_repository' ||
    source === 'official_registry';

  const kindLabel = slotGroup
    ? slotGroup === 'model_provider'
      ? t('extension_market.slot_model_provider')
      : slotGroup === 'gateway_network'
        ? t('extension_market.slot_gateway_network')
        : slotGroup === 'client_collector'
          ? t('extension_market.slot_client_collector')
          : slotGroup === 'other'
            ? t('auto.others')
            : t('extension_market.slot_managed_service')
    : extensionCategoryLabel(row.category, t);

  const iconToneClass =
    slotGroup === 'gateway_network'
      ? 'ext-card__icon ext-card__icon--gateway'
      : slotGroup === 'client_collector'
        ? 'ext-card__icon ext-card__icon--collector'
        : 'ext-card__icon';

  return (
    <article className="ext-card" aria-label={name}>
      <div className="ext-card__head">
        <div className="ext-card__identity">
          <span className={iconToneClass} aria-hidden="true">
            {iconSrc && !iconFailed ? (
              <img
                className="ext-card__icon-img"
                src={iconSrc}
                alt=""
                decoding="async"
                onError={() => setFailedIconSrc(iconSrc)}
              />
            ) : (
              monogramOf(name)
            )}
          </span>
          <div className="ext-card__titles">
            <h4 className="ext-card__name">
              <button
                type="button"
                className="ext-card__name-btn"
                title={name}
                onClick={() => onSelect(row)}
              >
                {name}
              </button>
            </h4>
            <div className="ext-card__publisher" title={identifier}>
              <span>{identifier}</span>
              {' · '}
              <span
                className={
                  isOfficialSource ? 'ext-card__publisher-verified' : undefined
                }
              >
                {sourceBadge}
              </span>
            </div>
          </div>
        </div>
        <div className="ext-card__action-slot">
          <ExtensionCardPrimaryControl
            row={row}
            name={name}
            rowKey={rowKey}
            updateState={updateState}
            activeOperationKey={activeOperationKey}
            onToggleActivation={onToggleActivation}
            onOpenApplicationFlow={onOpenApplicationFlow}
            onInstallOrUpdateCatalog={onInstallOrUpdateCatalog}
          />
        </div>
      </div>

      <p className="ext-card__desc" title={description ?? identifier}>
        {description ?? identifier}
      </p>

      <div className="ext-card__foot">
        <div className="ext-card__meta">
          <span className="ext-card__kind">{kindLabel}</span>
          <span>v{extensionVersion(row)}</span>
          {activity ? (
            <ExtensionProgress kind={activity} />
          ) : (
            <>
              <ExtensionCardRuntimeStatus row={row} />
              {isInstalledRow(row) && <WorkerIsolationStatus row={row} />}
            </>
          )}
        </div>

        <ExtensionCardLinks
          row={row}
          rowKey={rowKey}
          updateState={updateState}
          activeOperationKey={activeOperationKey}
          deletingInstalledExtensionId={deletingInstalledExtensionId}
          accessibleSettingsPaths={accessibleSettingsPaths}
          onSelect={onSelect}
          onSyncInstalledUpdate={onSyncInstalledUpdate}
          onReinstallInstalled={onReinstallInstalled}
          onUninstallInstalled={onUninstallInstalled}
          onNavigateSettingsPath={onNavigateSettingsPath}
        />
      </div>
    </article>
  );
}
