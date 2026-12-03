import type { QueryClient } from '@tanstack/react-query';
import type { Modal } from 'antd';

import { i18nText } from '../../../../../shared/i18n/text';
import { confirmOfficialPluginUpgrade } from '../../../components/model-providers/installation/official-plugin-upgrade-confirmation';
import {
  fetchSettingsOfficialPluginCatalog,
  settingsOfficialPluginsQueryKey,
  type SettingsPluginFamilyEntry
} from '../../../api/extensions/plugins';
import type { useModelProviderData } from './use-model-provider-data';
import type { useModelProviderMutations } from './use-model-provider-mutations';

export async function requestFamilyUpgrade({
  family,
  officialCatalogEntries,
  queryClient,
  upgradeModal,
  versionMutation
}: {
  family: SettingsPluginFamilyEntry;
  officialCatalogEntries: ReturnType<
    typeof useModelProviderData
  >['officialCatalogEntries'];
  queryClient: QueryClient;
  upgradeModal: ReturnType<typeof Modal.useModal>[0];
  versionMutation: ReturnType<
    typeof useModelProviderMutations
  >['versionMutation'];
}) {
  let officialEntry =
    officialCatalogEntries.find(
      (entry) =>
        entry.provider_code === family.provider_code &&
        entry.latest_version === family.latest_version
    ) ??
    officialCatalogEntries.find(
      (entry) => entry.provider_code === family.provider_code
    );

  if (!officialEntry) {
    try {
      const catalog = await queryClient.fetchQuery({
        queryKey: [
          ...settingsOfficialPluginsQueryKey,
          'upgrade-entry',
          family.provider_code
        ],
        queryFn: () =>
          fetchSettingsOfficialPluginCatalog({
            q: family.provider_code,
            limit: 20
          }),
        staleTime: 30_000
      });
      officialEntry =
        catalog.entries.find(
          (entry) =>
            entry.provider_code === family.provider_code &&
            entry.latest_version === family.latest_version
        ) ??
        catalog.entries.find(
          (entry) => entry.provider_code === family.provider_code
        );
    } catch {
      officialEntry = undefined;
    }
  }

  if (!officialEntry) {
    void upgradeModal.error({
      title: i18nText('settings', 'auto.official_supplier_catalog_unavailable')
    });
    return;
  }

  confirmOfficialPluginUpgrade({
    modal: upgradeModal,
    entry: officialEntry,
    family,
    upgrading:
      versionMutation.isPending &&
      versionMutation.variables?.mode === 'upgrade' &&
      versionMutation.variables.providerCode === family.provider_code,
    onUpgradeLatest: (entry, compatibilityOverride) => {
      versionMutation.mutate({
        mode: 'upgrade',
        providerCode: entry.provider_code,
        compatibilityOverride
      });
    }
  });
}
