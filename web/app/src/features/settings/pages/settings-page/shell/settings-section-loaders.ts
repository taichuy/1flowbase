import { lazyRetry as lazy } from '../../../../../app/bootstrap/lazy-retry';

import { retryRouteModule } from '../../../../../app/bootstrap/route-module';
import type { SettingsSectionKey } from '../../../lib/settings-sections';

import { settingsSections } from './settings-section-registry';

const loadSettingsPage = () =>
  import('../../SettingsPage')
    .catch(retryRouteModule(import.meta.url, '../../SettingsPage'))
    .then(({ SettingsPage }) => ({ default: SettingsPage }));

export const SettingsRoutePage = lazy(loadSettingsPage);

export async function preloadSettingsRouteByPathname(pathname: string) {
  const [, surface, key] = pathname.split('/');
  if (surface !== 'settings') return;

  await Promise.all([
    loadSettingsPage(),
    key && Object.hasOwn(settingsSections, key)
      ? settingsSections[key as SettingsSectionKey]()
      : undefined
  ]);
}
