import {
  Button,
  Descriptions,
  Drawer,
  Flex,
  Modal,
  Space,
  Tag,
  Tooltip,
  Typography
} from 'antd';
import { useTranslation } from 'react-i18next';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { i18nText } from '../../../../shared/i18n/text';
import {
  extensionDescription,
  extensionHostRequirement,
  extensionIdentifierLabel,
  extensionName,
  extensionSource,
  extensionVersion,
  isFamilyUninstallRow,
  isInstalledRow,
  mcpTemplateWorkspaceStatusLabel,
  supportsFamilyUninstall,
  type ExtensionRow
} from '../../pages/settings-page/extension-center-presentation';
import { extensionCategoryLabel, extensionSourceLabel } from './ExtensionCard';
import type { ExtensionApplicationTarget } from './ExtensionApplicationFlow';
import { InstalledExtensionVersionSwitch } from './InstalledExtensionVersionSwitch';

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
    default:
      return value;
  }
}

export function ExtensionDetailDrawer({
  selected,
  csrfToken,
  activatingInstallationId,
  deletingInstalledExtensionId,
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

  return (
    <Drawer
      open={Boolean(selected)}
      title={selected ? extensionName(selected) : undefined}
      size={560}
      onClose={onClose}
      footer={
        selected &&
        isFamilyUninstallRow(selected) &&
        selected.status !== 'uninstalled' ? (
          <Flex justify="flex-end" gap={8}>
            <Button onClick={onClose}>{t('auto.cancel')}</Button>
            <Button
              danger
              loading={deletingInstalledExtensionId === selected.id}
              disabled={
                !can('extension_center.installed.delete') ||
                (deletingInstalledExtensionId !== null &&
                  deletingInstalledExtensionId !== selected.id)
              }
              onClick={() => {
                onUninstallFamily(selected.id);
              }}
            >
              {t('auto.uninstall_plugin')}
            </Button>
          </Flex>
        ) : undefined
      }
    >
      {selected ? (
        <Flex vertical gap={16}>
          <Descriptions
            column={1}
            bordered
            size="small"
            styles={{ label: { width: 112, whiteSpace: 'nowrap' } }}
          >
            <Descriptions.Item label={t('auto.name')}>
              <Space size={8} wrap>
                <Typography.Text strong>
                  {extensionName(selected)}
                </Typography.Text>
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
              {installationLabel(isInstalledRow(selected) ? selected.status : selected.installation_status, t)}
            </Descriptions.Item>
            <Descriptions.Item label={t('auto.system_requirements')}>
              {extensionHostRequirement(selected) ?? '—'}
            </Descriptions.Item>
            <Descriptions.Item label={t('auto.source')}>
              {extensionSourceLabel(extensionSource(selected), t)}
            </Descriptions.Item>
            <Descriptions.Item label={t('auto.trust')}>
              {trustLabel(isInstalledRow(selected) ? selected.trust_level : selected.trust, t)}
            </Descriptions.Item>
          </Descriptions>

          {!isInstalledRow(selected) &&
          selected.category === 'mcp' &&
          selected.mcp_instances.length > 0 ? (
            <div className="structured-list structured-list--bordered">
              <div className="structured-list__header">
                <Typography.Text strong>
                  {t('auto.mcp_instances')}
                </Typography.Text>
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
                          <Typography.Text strong>
                            {instance.name}
                          </Typography.Text>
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

          {isInstalledRow(selected) ? (
            <div className="structured-list structured-list--bordered">
              <div className="structured-list__header">
                <Typography.Text strong>
                  {t('auto.installed_versions')}
                </Typography.Text>
              </div>
              <ul className="structured-list__items">
                {selected.installed_versions.map((installedVersion) => (
                  <li
                    className="structured-list__item"
                    key={installedVersion.id}
                    data-installation-id={installedVersion.id}
                  >
                    <div className="structured-list__content">
                      <Descriptions column={1} size="small">
                        <Descriptions.Item label={t('auto.version')}>
                          <Space>
                            {installedVersion.version}
                            {installedVersion.is_current && (
                              <Tag>{t('auto.current')}</Tag>
                            )}
                          </Space>
                        </Descriptions.Item>
                        <Descriptions.Item label={t('auto.source')}>
                          {extensionSourceLabel(installedVersion.source_kind, t)}
                        </Descriptions.Item>
                        <Descriptions.Item label={t('auto.trust')}>
                          {trustLabel(installedVersion.trust_level, t)}
                        </Descriptions.Item>
                        <Descriptions.Item label={t('auto.signature_status')}>
                          {signatureLabel(installedVersion.signature_status, t)}
                        </Descriptions.Item>
                        <Descriptions.Item label={t('auto.checksum')}>
                          <Typography.Text copyable ellipsis>
                            {installedVersion.local_checksum ??
                              installedVersion.expected_checksum ??
                              '—'}
                          </Typography.Text>
                        </Descriptions.Item>
                        <Descriptions.Item label={t('auto.local_path')}>
                          <Typography.Text copyable ellipsis>
                            {installedVersion.local_path ?? '—'}
                          </Typography.Text>
                        </Descriptions.Item>
                      </Descriptions>
                    </div>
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
                    ) : null}
                    {!supportsFamilyUninstall(selected.category) ? (
                      <div className="structured-list__actions">
                        {selected.category === 'host-extensions' ? (
                          <Button
                            type="link"
                            disabled={
                              !can('extension_center.installed.enable') ||
                              (installedVersion.is_current &&
                                selected.desired_state !== 'disabled')
                            }
                            loading={
                              activatingInstallationId === installedVersion.id
                            }
                            onClick={() =>
                              onToggleActivation(
                                installedVersion.id,
                                true,
                                onClose
                              )
                            }
                          >
                            {t('auto.select_installed_plugin_version')}
                          </Button>
                        ) : null}
                        <Tooltip
                          title={
                            installedVersion.deletable
                              ? undefined
                              : installedVersion.delete_reasons.map((reason) => deletionReasonLabel(reason, t)).join(', ')
                          }
                        >
                          <Button
                            type="link"
                            danger
                            disabled={
                              !installedVersion.deletable ||
                              !can('extension_center.installed.delete')
                            }
                            loading={
                              deletingInstalledExtensionId ===
                              installedVersion.id
                            }
                            onClick={() =>
                              Modal.confirm({
                                title: t('auto.confirm_delete'),
                                content: installedVersion.version,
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
                      </div>
                    ) : null}
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
        </Flex>
      ) : null}
    </Drawer>
  );
}
