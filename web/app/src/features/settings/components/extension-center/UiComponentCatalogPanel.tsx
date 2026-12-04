import { Flex } from 'antd';
import { useTranslation } from 'react-i18next';
import { SettingsSectionSurface } from '../SettingsSectionSurface';
import { UiComponentCatalogContent } from '../ui-management/UiComponentCatalogContent';
import { ExtensionCenterHeader } from './ExtensionCenterHeader';

export function UiComponentCatalogPanel(_props: { canManage?: boolean } = {}) {
  const { t } = useTranslation('settingsUiManagement');

  return (
    <SettingsSectionSurface heightMode="fill">
      <Flex vertical gap={16} aria-label={t('extension_center_tab')}>
        <ExtensionCenterHeader activeCategory="ui-components" />
        <UiComponentCatalogContent />
      </Flex>
    </SettingsSectionSurface>
  );
}
