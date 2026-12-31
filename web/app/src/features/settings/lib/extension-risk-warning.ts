import type { TFunction } from 'i18next';
import type { SettingsExtensionCatalogEntry } from '../api/extensions/extensions';

const BELOW_MINIMUM_HOST_VERSION = 'below_minimum_host_version';

export function blocksUploadConfirmation(
  warning: SettingsExtensionCatalogEntry['warnings'][number]
) {
  // Only legacy host warnings may omit the override policy.
  return warning.code === BELOW_MINIMUM_HOST_VERSION
    ? warning.overridable === false
    : !warning.overridable;
}

export function extensionHostUpgradeMessage(
  {
    warnings,
    compatibility
  }: Pick<SettingsExtensionCatalogEntry, 'warnings' | 'compatibility'>,
  t: TFunction<'settings'>
) {
  const blocked = warnings?.find(
    (warning) =>
      warning.code === BELOW_MINIMUM_HOST_VERSION &&
      warning.overridable === false
  );
  if (!blocked) return null;
  return compatibility
    ? t('auto.extension_host_upgrade_detail', {
        current: compatibility.current_host_version,
        minimum: compatibility.minimum_host_version
      })
    : blocked.message || t('auto.extension_host_upgrade_required');
}

function extensionRiskWarningKey(code: string) {
  switch (code) {
    case 'checksum_missing':
      return 'auto.extension_warning_checksum_missing';
    case 'signature_missing':
      return 'auto.extension_warning_signature_missing';
    case 'signing_key_unknown':
      return 'auto.extension_warning_signing_key_unknown';
    default:
      return null;
  }
}

export function extensionRiskWarningText(
  code: string,
  message: string,
  t: (key: string) => string
) {
  const key = extensionRiskWarningKey(code);
  return key ? t(key) : message;
}
