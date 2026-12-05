import { useTranslation } from 'react-i18next';
import type { ReactNode } from 'react';

import type { SectionNavItem } from '../../../../../shared/ui/section-page-layout/SectionPageLayout';
import { SectionPageLayout } from '../../../../../shared/ui/section-page-layout/SectionPageLayout';
import { settingsDescriptionKey } from './settings-page-copy';

export function SettingsNavigation({
  activeKey,
  navItems,
  children,
  heightMode = 'natural'
}: {
  activeKey: string;
  navItems: SectionNavItem[];
  children: ReactNode;
  heightMode?: 'natural' | 'viewport';
}) {
  const { t } = useTranslation('settings');
  return (
    <SectionPageLayout
      pageDescription={t(settingsDescriptionKey)}
      navItems={navItems}
      activeKey={activeKey}
      contentWidth="wide"
      heightMode={heightMode}
      hideCompactNav
    >
      {children}
    </SectionPageLayout>
  );
}
