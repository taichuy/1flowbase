import { useTranslation } from 'react-i18next';
import type { ReactNode } from 'react';

import { SectionPageLayout } from '../../../../../shared/ui/section-page-layout/SectionPageLayout';
import type { SettingsSectionNavItem } from '../../../lib/settings-sections';
import { SettingsEmptyState } from './SettingsEmptyState';
import { settingsDescriptionKey } from './settings-page-copy';
import { SettingsNavigation } from './SettingsNavigation';

export function SettingsRouteShell({
  visibleSections,
  activeSectionKey,
  emptyState,
  children
}: {
  visibleSections: SettingsSectionNavItem[];
  activeSectionKey: string;
  emptyState?: ReactNode;
  children: ReactNode;
}) {
  const { t } = useTranslation('settings');
  if (visibleSections.length === 0) {
    return (
      <SectionPageLayout
        pageTitle={t('auto.settings')}
        pageDescription={t(settingsDescriptionKey)}
        navItems={[]}
        activeKey=""
        contentWidth="wide"
        emptyState={emptyState ?? <SettingsEmptyState />}
      >
        {null}
      </SectionPageLayout>
    );
  }

  return (
    <SettingsNavigation
      activeKey={activeSectionKey}
      navItems={visibleSections}
      heightMode="viewport"
    >
      {children}
    </SettingsNavigation>
  );
}
