import { useState, type ReactNode } from 'react';
import {
  Button,
  Descriptions,
  Flex,
  Modal,
  Space,
  Switch,
  Tabs,
  Tag,
  Tooltip,
  Typography
} from 'antd';
import { useTranslation } from 'react-i18next';
import type { TFunction } from 'i18next';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { i18nText } from '../../../../shared/i18n/text';
import type { SettingsInstalledExtension } from '../../api/extensions/extensions';
import {
  isPluginQuarantinedState,
  pluginFaultDomainLabel,
  pluginQuarantineReasonText
} from '../../lib/plugin-quarantine';
import {
  extensionCategoryLabel,
  extensionDescription,
  extensionHostRequirement,
  extensionIcon,
  extensionIdentifierLabel,
  extensionKey,
  extensionName,
  extensionSlotGroup,
  extensionSource,
  extensionSourceLabel,
  extensionVersion,
  isFamilyUninstallRow,
  isInstalledRow,
  isPluginFamilyCategory,
  mcpTemplateWorkspaceStatusLabel,
  supportsFamilyUninstall,
  type ExtensionRow
} from '../../pages/settings-page/extension-center-presentation';
import type { ExtensionApplicationTarget } from './ExtensionApplicationFlow';
import { InstalledExtensionVersionSwitch } from './InstalledExtensionVersionSwitch';

function monogramOf(name: string): string {
  const cleaned = name.trim();
  if (!cleaned) return 'P';
  const firstCode = Array.from(cleaned)[0] ?? 'P';
  return firstCode.toUpperCase();
}

function trustLabel(value: string, t: (key: string) => string) {
  switch (value) {
    case 'official':
      return t('auto.billing_source_official');
    case 'verified_official':
      return t('auto.officially_issued');
    case 'checksum_only':
      return t('auto.checksum_only');
    case 'unverified':
      return t('auto.not_verified');
    case 'unknown':
      return t('auto.unknown');
    case 'trusted':
      return t('extension_market.trusted');
    case 'trusted_host':
      return t('extension_market.trusted_host');
    default:
      return value;
  }
}

function signatureLabel(value: string, t: (key: string) => string) {
  switch (value) {
    case 'verified':
      return t('extension_market.verified');
    case 'valid':
      return t('extension_market.valid');
    case 'missing':
      return t('extension_market.missing');
    case 'unsigned':
      return t('extension_market.unsigned');
    case 'unknown_key':
      return t('extension_market.unknown_key');
    case 'invalid':
      return t('extension_market.invalid');
    default:
      return value;
  }
}

function installationLabel(value: string, t: (key: string) => string) {
  switch (value) {
    case 'installed':
      return t('auto.network_center_proxy_plugin_installed');
    case 'uninstalled':
      return t('auto.uninstalled');
    case 'not_installed':
      return t('extension_market.not_installed');
    default:
      return value;
  }
}

function deletionReasonLabel(value: string, t: (key: string) => string) {
  switch (value) {
    case 'current_version':
      return t('auto.current_version');
    case 'system_reserved':
      return t('extension_market.system_reserved');
    case 'workspace_assignment':
      return t('extension_market.workspace_assignment');
    case 'active_task':
      return t('extension_market.active_task');
    case 'active_worker':
      return t('extension_market.active_worker');
    case 'model_provider_instance':
      return t('extension_market.model_provider_instance');
    case 'model_provider_preview':
      return t('extension_market.model_provider_preview');
    case 'data_source_instance':
      return t('extension_market.data_source_instance');
    case 'network_egress_provider':
      return t('extension_market.network_egress_provider');
    case 'application_js_selection':
      return t('extension_market.application_js_selection');
    case 'application_source':
      return t('extension_market.application_source');
    case 'mcp_import':
      return t('extension_market.mcp_import');
    case 'managed_execution_references_or_backlog':
      return t('extension_market.managed_execution_references_or_backlog');
    default:
      return value;
  }
}

function DetailRuntimeStatus({
  row,
  t
}: {
  row: SettingsInstalledExtension;
  t: TFunction<'settings'>;
}) {
  if (row.status === 'uninstalled') {
    return (
      <span className="ext-card__status">
        <span className="ext-card__dot" />
        {t('auto.uninstalled')}
      </span>
    );
  }

  const quarantined = isPluginQuarantinedState(row);
  const nodes: ReactNode[] = [];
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
    nodes.push(
      <span key="runtime" className="ext-card__status">
        <span className={dotClass} />
        {label}
      </span>
    );
  } else if (quarantined) {
    nodes.push(
      <span key="quarantine" className="ext-card__status">
        <span className="ext-card__dot ext-card__dot--failed" />
        {row.availability_status === 'install_incomplete'
          ? t('auto.incomplete_installation')
          : t('auto.plugin_runtime_load_failed')}
      </span>
    );
  }

  if (row.availability_status === 'pending_restart') {
    nodes.push(
      <span key="availability" className="ext-card__status">
        <span className="ext-card__dot ext-card__dot--warning" />
        {t('auto.plugin_pending_restart')}
      </span>
    );
  }

  if (nodes.length > 0) {
    return <>{nodes}</>;
  }

  return (
    <span className="ext-card__status">
      <span
        className={
          row.desired_state === 'disabled'
            ? 'ext-card__dot'
            : 'ext-card__dot ext-card__dot--active'
        }
      />
      {row.desired_state === 'disabled'
        ? t('auto.deactivated')
        : t('auto.enabled_alt')}
    </span>
  );
}

function InstalledActivationBar({
  selected,
  name,
  activatingInstallationId,
  onToggleActivation
}: {
  selected: SettingsInstalledExtension;
  name: string;
  activatingInstallationId: string | null;
  onToggleActivation: (
    installationId: string,
    enabled: boolean,
    onDone?: () => void
  ) => void;
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');
  const checked =
    selected.status !== 'uninstalled' && selected.desired_state !== 'disabled';
  const disabled =
    selected.status === 'uninstalled' ||
    !can(
      selected.desired_state === 'disabled'
        ? 'extension_center.installed.enable'
        : 'extension_center.installed.disable'
    );

  const switchControl = (
    <Switch
      size="small"
      aria-label={`${name} ${t('auto.enabled')}`}
      checked={checked}
      disabled={disabled}
      loading={activatingInstallationId === selected.id}
      onChange={(enabled) => onToggleActivation(selected.id, enabled)}
    />
  );

  return (
    <div className="ext-detail__status-bar">
      <div className="ext-detail__status-meta">
        <DetailRuntimeStatus row={selected} t={t} />
        <span className="ext-detail__version-pill">v{selected.version}</span>
      </div>
      <div className="ext-detail__switch-slot">
        <span className="ext-detail__switch-label">
          {checked ? t('auto.enabled_alt') : t('auto.deactivated')}
        </span>
        {selected.category === 'host-extensions' ? (
          <Tooltip title={t('auto.extension_activation_requires_restart')}>
            {switchControl}
          </Tooltip>
        ) : (
          switchControl
        )}
      </div>
    </div>
  );
}

function ExtensionDetailOverview({
  selected,
  name,
  activatingInstallationId,
  onToggleActivation,
  onSetApplicationTarget
}: {
  selected: ExtensionRow;
  name: string;
  activatingInstallationId: string | null;
  onToggleActivation: (
    installationId: string,
    enabled: boolean,
    onDone?: () => void
  ) => void;
  onSetApplicationTarget: (target: ExtensionApplicationTarget) => void;
}) {
  const { t } = useTranslation('settings');

  const quarantineReason =
    isInstalledRow(selected) && isPluginQuarantinedState(selected)
      ? pluginQuarantineReasonText(
          selected.quarantine_reason_code,
          t,
          selected.host_version_requirement
        )
      : null;
  const quarantineDomain =
    isInstalledRow(selected) && isPluginQuarantinedState(selected)
      ? pluginFaultDomainLabel(selected.quarantine_fault_domain, t)
      : null;

  return (
    <Flex vertical gap={14}>
      {isInstalledRow(selected) && isPluginFamilyCategory(selected.category) ? (
        <InstalledActivationBar
          selected={selected}
          name={name}
          activatingInstallationId={activatingInstallationId}
          onToggleActivation={onToggleActivation}
        />
      ) : null}

      {isInstalledRow(selected) &&
      isPluginQuarantinedState(selected) &&
      quarantineReason ? (
        <div
          className="ext-detail__quarantine-banner"
          role="status"
          data-testid="plugin-quarantine-banner"
          data-quarantine-reason={selected.quarantine_reason_code ?? undefined}
          data-quarantine-domain={selected.quarantine_fault_domain ?? undefined}
        >
          <div className="ext-detail__quarantine-head">
            <span className="ext-card__dot ext-card__dot--failed" />
            <span className="ext-detail__quarantine-title">
              {t('extension_market.quarantine_banner_title')}
            </span>
            {quarantineDomain ? (
              <span className="ext-detail__quarantine-domain">
                {quarantineDomain}
              </span>
            ) : null}
          </div>
          <p className="ext-detail__quarantine-desc">{quarantineReason}</p>
          <p className="ext-detail__quarantine-hint">
            {t('extension_market.quarantine_remediation_hint')}
          </p>
        </div>
      ) : null}

      <Descriptions
        column={1}
        bordered
        size="small"
        styles={{ label: { width: 112, whiteSpace: 'nowrap' } }}
      >
        <Descriptions.Item label={t('auto.name')}>
          <Space size={8} wrap>
            <Typography.Text strong>{name}</Typography.Text>
            <Typography.Text type="secondary">
              {extensionIdentifierLabel(selected)}
            </Typography.Text>
          </Space>
        </Descriptions.Item>
        <Descriptions.Item label={t('auto.kind')}>
          {extensionCategoryLabel(selected.category, t)}
        </Descriptions.Item>
        <Descriptions.Item label={t('auto.description')}>
          {extensionDescription(selected) ?? '—'}
        </Descriptions.Item>
        <Descriptions.Item
          label={
            isInstalledRow(selected)
              ? t('auto.current_version')
              : t('auto.latest_version')
          }
        >
          {extensionVersion(selected)}
        </Descriptions.Item>
        <Descriptions.Item label={t('auto.installation')}>
          {installationLabel(
            isInstalledRow(selected)
              ? selected.status
              : selected.installation_status,
            t
          )}
        </Descriptions.Item>
        <Descriptions.Item label={t('auto.system_requirements')}>
          {extensionHostRequirement(selected) ?? '—'}
        </Descriptions.Item>
        <Descriptions.Item label={t('auto.source')}>
          {extensionSourceLabel(extensionSource(selected), t)}
        </Descriptions.Item>
        <Descriptions.Item label={t('auto.trust')}>
          {trustLabel(
            isInstalledRow(selected) ? selected.trust_level : selected.trust,
            t
          )}
        </Descriptions.Item>
      </Descriptions>

      {!isInstalledRow(selected) &&
      selected.category === 'mcp' &&
      selected.mcp_instances.length > 0 ? (
        <div className="structured-list structured-list--bordered">
          <div className="structured-list__header">
            <Typography.Text strong>{t('auto.mcp_instances')}</Typography.Text>
          </div>
          <ul className="structured-list__items">
            {selected.mcp_instances.map((instance) => (
              <li
                className="structured-list__item"
                key={instance.instance_id}
              >
                <div className="structured-list__content">
                  <Flex vertical gap={4}>
                    <Space size={8} wrap>
                      <Typography.Text strong>{instance.name}</Typography.Text>
                      <Tag>
                        {mcpTemplateWorkspaceStatusLabel(
                          instance.workspace_status,
                          t
                        )}
                      </Tag>
                    </Space>
                    <Typography.Text type="secondary">
                      {instance.description_short ?? instance.instance_id}
                    </Typography.Text>
                  </Flex>
                </div>
                <div className="structured-list__actions">
                  <Button
                    type="link"
                    disabled={!selected.builtin_template_id}
                    onClick={() => {
                      if (!selected.builtin_template_id) return;
                      onSetApplicationTarget({
                        builtinTemplateId: selected.builtin_template_id,
                        instanceId: instance.instance_id,
                        action: 'import_mcp'
                      });
                    }}
                  >
                    {i18nText(
                      'settingsMcpManagement',
                      'auto.restore_instance_default'
                    )}
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </Flex>
  );
}

function ExtensionInstallHistoryTab({
  selected,
  csrfToken,
  activatingInstallationId,
  deletingVersionId,
  onClose,
  onInvalidateState,
  onToggleActivation,
  onDeleteVersion,
  onViewVersion
}: {
  selected: SettingsInstalledExtension;
  csrfToken: string | null;
  activatingInstallationId: string | null;
  deletingVersionId: string | null;
  onClose: () => void;
  onInvalidateState: () => Promise<void>;
  onToggleActivation: (
    installationId: string,
    enabled: boolean,
    onDone?: () => void
  ) => void;
  onDeleteVersion: (installationId: string) => Promise<unknown>;
  onViewVersion: (versionId: string) => void;
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');

  if (selected.installed_versions.length === 0) {
    return (
      <div className="ext-history__empty">
        {t('extension_market.empty_install_history')}
      </div>
    );
  }

  return (
    <ul
      className="ext-history__list"
      aria-label={t('auto.installed_versions')}
    >
      {selected.installed_versions.map((installedVersion) => {
        const isCurrent = installedVersion.is_current;
        const cannotDelete = isCurrent || !installedVersion.deletable;
        const rawReasons = isCurrent
          ? installedVersion.delete_reasons.includes('current_version')
            ? installedVersion.delete_reasons
            : ['current_version', ...installedVersion.delete_reasons]
          : installedVersion.delete_reasons;
        const deleteReasonText = cannotDelete
          ? rawReasons
              .map((reason) => deletionReasonLabel(reason, t))
              .join(', ')
          : undefined;
        const deleteDisabled =
          cannotDelete ||
          !can('extension_center.installed.delete') ||
          (deletingVersionId !== null &&
            deletingVersionId !== installedVersion.id);

        const versionQuarantined = isPluginQuarantinedState(installedVersion);
        const versionQuarantineReason = versionQuarantined
          ? pluginQuarantineReasonText(
              installedVersion.quarantine_reason_code,
              t,
              selected.host_version_requirement
            )
          : null;

        return (
          <li
            className="ext-history__row"
            key={installedVersion.id}
            data-installation-id={installedVersion.id}
          >
            <div className="ext-history__version">
              <span
                className={
                  isCurrent
                    ? 'ext-history__version-text ext-history__version-text--current'
                    : 'ext-history__version-text'
                }
              >
                {installedVersion.version}
              </span>
              {isCurrent ? (
                <span className="ext-detail__current-badge">
                  {t('auto.current')}
                </span>
              ) : null}
              {versionQuarantined ? (
                <Tooltip
                  title={
                    versionQuarantineReason ??
                    t('auto.plugin_runtime_load_failed')
                  }
                >
                  <span
                    className="ext-history__status-indicator"
                    data-quarantine-reason={
                      installedVersion.quarantine_reason_code ?? undefined
                    }
                  >
                    <span className="ext-card__dot ext-card__dot--failed" />
                    {t('auto.plugin_runtime_load_failed')}
                  </span>
                </Tooltip>
              ) : null}
            </div>

            <div className="ext-history__actions">
              {supportsFamilyUninstall(selected.category) && csrfToken ? (
                <InstalledExtensionVersionSwitch
                  installation={selected}
                  version={installedVersion}
                  csrfToken={csrfToken}
                  onChanged={async () => {
                    onClose();
                    await onInvalidateState();
                  }}
                />
              ) : selected.category === 'host-extensions' ? (
                <Tooltip title={t('auto.select_installed_plugin_version')}>
                  <Button
                    type="link"
                    size="small"
                    className="ext-history__action-btn"
                    disabled={
                      !can('extension_center.installed.enable') ||
                      (isCurrent && selected.desired_state !== 'disabled')
                    }
                    loading={activatingInstallationId === installedVersion.id}
                    onClick={() =>
                      onToggleActivation(installedVersion.id, true, onClose)
                    }
                  >
                    {t('extension_market.switch_version_short')}
                  </Button>
                </Tooltip>
              ) : null}

              <Tooltip title={deleteReasonText}>
                <Button
                  type="link"
                  size="small"
                  danger
                  className="ext-history__action-btn"
                  disabled={deleteDisabled}
                  loading={deletingVersionId === installedVersion.id}
                  onClick={() =>
                    Modal.confirm({
                      title: t('auto.confirm_delete'),
                      content: t(
                        'extension_market.delete_version_confirm_content',
                        { version: installedVersion.version }
                      ),
                      okText: t('auto.delete'),
                      cancelText: t('auto.cancel'),
                      okButtonProps: { danger: true },
                      onOk: () => onDeleteVersion(installedVersion.id)
                    })
                  }
                >
                  {t('auto.delete')}
                </Button>
              </Tooltip>

              <Button
                type="link"
                size="small"
                className="ext-history__action-btn"
                onClick={() => onViewVersion(installedVersion.id)}
              >
                {t('auto.view')}
              </Button>
            </div>
          </li>
        );
      })}
    </ul>
  );
}

function ExtensionVersionDetailModal({
  version,
  onClose
}: {
  version: SettingsInstalledExtension['installed_versions'][number] | null;
  onClose: () => void;
}) {
  const { t } = useTranslation('settings');

  return (
    <Modal
      open={Boolean(version)}
      centered
      width={500}
      destroyOnHidden
      onCancel={onClose}
      footer={null}
      title={
        version ? (
          <Space size={8} wrap>
            <span>
              {t('extension_market.version_detail_title', {
                version: version.version
              })}
            </span>
            {version.is_current ? (
              <span className="ext-detail__current-badge">
                {t('auto.current')}
              </span>
            ) : null}
          </Space>
        ) : undefined
      }
    >
      {version ? (
        <Descriptions
          column={1}
          bordered
          size="small"
          styles={{ label: { width: 108, whiteSpace: 'nowrap' } }}
        >
          <Descriptions.Item label={t('auto.version')}>
            <Space size={8}>
              <span>{version.version}</span>
              {version.is_current ? (
                <span className="ext-detail__current-badge">
                  {t('auto.current')}
                </span>
              ) : null}
            </Space>
          </Descriptions.Item>
          <Descriptions.Item label={t('auto.installation')}>
            {installationLabel(version.status, t)}
          </Descriptions.Item>
          {isPluginQuarantinedState(version) && version.quarantine_reason_code ? (
            <Descriptions.Item
              label={t('extension_market.quarantine_reason_label')}
            >
              <Space size={6} wrap>
                {pluginFaultDomainLabel(version.quarantine_fault_domain, t) ? (
                  <Tag color="red">
                    {pluginFaultDomainLabel(version.quarantine_fault_domain, t)}
                  </Tag>
                ) : null}
                <span>
                  {pluginQuarantineReasonText(
                    version.quarantine_reason_code,
                    t
                  )}
                </span>
              </Space>
            </Descriptions.Item>
          ) : null}
          <Descriptions.Item label={t('auto.source')}>
            {extensionSourceLabel(version.source_kind, t)}
          </Descriptions.Item>
          <Descriptions.Item label={t('auto.trust')}>
            {trustLabel(version.trust_level, t)}
          </Descriptions.Item>
          <Descriptions.Item label={t('auto.signature_status')}>
            {signatureLabel(version.signature_status, t)}
          </Descriptions.Item>
          <Descriptions.Item label={t('auto.checksum')}>
            <Typography.Text
              copyable={Boolean(
                version.local_checksum ?? version.expected_checksum
              )}
              ellipsis={{ tooltip: true }}
            >
              {version.local_checksum ?? version.expected_checksum ?? '—'}
            </Typography.Text>
          </Descriptions.Item>
          <Descriptions.Item label={t('auto.local_path')}>
            <Typography.Text
              copyable={Boolean(version.local_path)}
              ellipsis={{ tooltip: true }}
            >
              {version.local_path ?? '—'}
            </Typography.Text>
          </Descriptions.Item>
        </Descriptions>
      ) : null}
    </Modal>
  );
}

export function ExtensionDetailModal({
  selected,
  csrfToken,
  activatingInstallationId,
  deletingInstalledExtensionId,
  deletingVersionId,
  onClose,
  onSetApplicationTarget,
  onInvalidateState,
  onToggleActivation,
  onDeleteVersion,
  onUninstallFamily
}: {
  selected: ExtensionRow | null;
  csrfToken: string | null;
  activatingInstallationId: string | null;
  deletingInstalledExtensionId: string | null;
  deletingVersionId: string | null;
  onClose: () => void;
  onSetApplicationTarget: (target: ExtensionApplicationTarget) => void;
  onInvalidateState: () => Promise<void>;
  onToggleActivation: (
    installationId: string,
    enabled: boolean,
    onDone?: () => void
  ) => void;
  onDeleteVersion: (installationId: string) => Promise<unknown>;
  onUninstallFamily: (installationId: string) => void;
}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settings');
  const ownerKey = selected
    ? `${isInstalledRow(selected) ? 'installed' : 'catalog'}:${extensionKey(selected)}`
    : null;
  const [tabState, setTabState] = useState<{
    ownerKey: string;
    key: 'overview' | 'history';
  } | null>(null);
  const [viewingState, setViewingState] = useState<{
    ownerKey: string;
    versionId: string;
  } | null>(null);
  const [failedIconSrc, setFailedIconSrc] = useState<string | null>(null);

  const activeTabKey: 'overview' | 'history' =
    ownerKey && tabState?.ownerKey === ownerKey ? tabState.key : 'overview';

  const activeViewingVersion =
    selected &&
    isInstalledRow(selected) &&
    ownerKey &&
    viewingState?.ownerKey === ownerKey
      ? (selected.installed_versions.find(
          (item) => item.id === viewingState.versionId
        ) ?? null)
      : null;

  const handleClose = () => {
    setViewingState(null);
    setTabState(null);
    onClose();
  };

  const name = selected ? extensionName(selected) : '';
  const identifier = selected ? extensionIdentifierLabel(selected) : '';
  const iconSrc = selected ? extensionIcon(selected) : null;
  const iconFailed = Boolean(iconSrc && failedIconSrc === iconSrc);
  const slotGroup = selected ? extensionSlotGroup(selected) : null;
  const iconToneClass =
    slotGroup === 'gateway_network'
      ? 'ext-card__icon ext-card__icon--gateway'
      : slotGroup === 'client_collector'
        ? 'ext-card__icon ext-card__icon--collector'
        : 'ext-card__icon';

  const showFamilyUninstallFooter =
    selected !== null &&
    isFamilyUninstallRow(selected) &&
    selected.status !== 'uninstalled';

  return (
    <>
      <Modal
        open={Boolean(selected)}
        centered
        width={640}
        destroyOnHidden
        onCancel={handleClose}
        title={
          selected ? (
            <div className="ext-detail__header">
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
              <div className="ext-detail__header-titles">
                <span className="ext-detail__header-name">{name}</span>
                <span className="ext-detail__header-id">{identifier}</span>
              </div>
            </div>
          ) : undefined
        }
        footer={
          showFamilyUninstallFooter && selected ? (
            <Flex justify="flex-end" gap={8}>
              <Button onClick={handleClose}>{t('auto.cancel')}</Button>
              <Button
                danger
                loading={deletingInstalledExtensionId === selected.id}
                disabled={
                  !can('extension_center.installed.delete') ||
                  (deletingInstalledExtensionId !== null &&
                    deletingInstalledExtensionId !== selected.id)
                }
                onClick={() => onUninstallFamily(selected.id)}
              >
                {t('auto.uninstall_plugin')}
              </Button>
            </Flex>
          ) : null
        }
      >
        {selected ? (
          isInstalledRow(selected) ? (
            <Tabs
              className="ext-detail__tabs"
              activeKey={activeTabKey}
              onChange={(key) => {
                if (!ownerKey) return;
                setTabState({
                  ownerKey,
                  key: key === 'history' ? 'history' : 'overview'
                });
              }}
              items={[
                {
                  key: 'overview',
                  label: t('extension_market.detail_tab_overview'),
                  children: (
                    <ExtensionDetailOverview
                      selected={selected}
                      name={name}
                      activatingInstallationId={activatingInstallationId}
                      onToggleActivation={onToggleActivation}
                      onSetApplicationTarget={onSetApplicationTarget}
                    />
                  )
                },
                {
                  key: 'history',
                  label: (
                    <span className="ext-detail__tab-label">
                      <span>{t('extension_market.detail_tab_history')}</span>
                      <span className="ext-detail__tab-count">
                        {selected.installed_versions.length}
                      </span>
                    </span>
                  ),
                  children: (
                    <ExtensionInstallHistoryTab
                      selected={selected}
                      csrfToken={csrfToken}
                      activatingInstallationId={activatingInstallationId}
                      deletingVersionId={deletingVersionId}
                      onClose={handleClose}
                      onInvalidateState={onInvalidateState}
                      onToggleActivation={onToggleActivation}
                      onDeleteVersion={onDeleteVersion}
                      onViewVersion={(versionId) => {
                        if (!ownerKey) return;
                        setViewingState({ ownerKey, versionId });
                      }}
                    />
                  )
                }
              ]}
            />
          ) : (
            <div className="ext-detail__single">
              <ExtensionDetailOverview
                selected={selected}
                name={name}
                activatingInstallationId={activatingInstallationId}
                onToggleActivation={onToggleActivation}
                onSetApplicationTarget={onSetApplicationTarget}
              />
            </div>
          )
        ) : null}
      </Modal>

      <ExtensionVersionDetailModal
        version={activeViewingVersion}
        onClose={() => setViewingState(null)}
      />
    </>
  );
}
