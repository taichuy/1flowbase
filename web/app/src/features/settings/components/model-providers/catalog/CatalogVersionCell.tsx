import { Select, Space, Typography } from 'antd';
import { i18nText } from '../../../../../shared/i18n/text';
import type { SettingsPluginFamilyEntry } from '../../../api/extensions/plugins';

function compareVersions(left: string, right: string) {
  return right.localeCompare(left, undefined, {
    numeric: true,
    sensitivity: 'base'
  });
}

function sortInstalledVersions(
  versions: SettingsPluginFamilyEntry['installed_versions']
) {
  return Array.from(versions).sort((left, right) =>
    compareVersions(left.plugin_version, right.plugin_version)
  );
}

export function CatalogVersionCell({
  entry,
  canSwitch,
  switching,
  uninstalling,
  quarantineReason,
  onSwitchVersion
}: {
  entry: SettingsPluginFamilyEntry;
  canSwitch: boolean;
  switching: boolean;
  uninstalling: boolean;
  quarantineReason: string | null;
  onSwitchVersion: (
    entry: SettingsPluginFamilyEntry,
    installationId: string
  ) => void;
}) {
  const localArtifactVersion = entry.current_local_artifact.local_version;
  const shouldShowLocalArtifactVersion =
    Boolean(localArtifactVersion) &&
    localArtifactVersion !== entry.current_version;
  const versionOptions = sortInstalledVersions(entry.installed_versions).map(
    (version) => ({
      value: version.installation_id,
      label: version.plugin_version
    })
  );

  const lastError = entry.current_local_artifact.last_error;
  const errorText =
    quarantineReason ||
    (lastError === 'artifact_missing'
      ? i18nText('settings', 'auto.current_node_plugin_files_missing')
      : lastError && !lastError.startsWith('plugin_fault:')
        ? i18nText('settings', 'auto.current_node_error', { value1: lastError })
        : null);
  return (
    <div className="model-provider-panel__catalog-version">
      {canSwitch ? (
        <Space size={8} wrap className="model-provider-panel__version-inline">
          <Select
            size="small"
            value={entry.current_installation_id}
            className="model-provider-panel__version-select"
            classNames={{
              popup: {
                root: 'model-provider-panel__version-dropdown'
              }
            }}
            aria-label={i18nText('settings', 'auto.switch_version', {
              value1: entry.display_name
            })}
            loading={switching}
            disabled={uninstalling}
            options={versionOptions}
            onChange={(installationId) => {
              if (installationId === entry.current_installation_id) {
                return;
              }

              onSwitchVersion(entry, installationId);
            }}
          />
        </Space>
      ) : (
        <Typography.Text strong>{entry.current_version}</Typography.Text>
      )}
      {shouldShowLocalArtifactVersion ? (
        <Typography.Text
          type="secondary"
          className="model-provider-panel__version-detail"
        >
          {i18nText('settings', 'auto.current_node_version', {
            value1: localArtifactVersion
          })}
        </Typography.Text>
      ) : null}
      {errorText ? (
        <Typography.Text
          type="danger"
          className="model-provider-panel__version-detail"
        >
          {errorText}
        </Typography.Text>
      ) : null}
    </div>
  );
}
