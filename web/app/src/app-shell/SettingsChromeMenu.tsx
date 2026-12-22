import { useAuthStore } from '../state/auth-store';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../state/navigation-query-scope';
import { Menu } from 'antd';
import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore
} from 'react';
import { useTranslation } from 'react-i18next';
import { useQuery } from '@tanstack/react-query';

import {
  fetchSettingsConsoleNavigation,
  settingsConsoleNavigationQueryKey
} from '../features/settings/api/console-navigation';
import { settingsSectionItemsFromConsoleNavigation } from '../features/settings/lib/settings-sections';
import { appI18n, applicationI18nLoader } from '../shared/i18n/app-i18n';
import { resolveAppLocale } from '../shared/i18n/locales';
import { createSettingsChromeMenuItems } from './settings-chrome-menu-items';

function subscribeToBundles(notify: () => void) {
  appI18n.store.on('added', notify);
  return () => appI18n.store.off('added', notify);
}

export function SettingsChromeMenu({
  pathname,
  useRouterLinks
}: {
  pathname: string;
  useRouterLinks: boolean;
}) {
  const navigationScope = useAuthStore(selectNavigationQueryScope);
  const { i18n } = useTranslation('appShell');
  const locale = resolveAppLocale(i18n.resolvedLanguage ?? i18n.language);
  const ready = useSyncExternalStore(subscribeToBundles, () =>
    applicationI18nLoader.readyPrimary(locale, ['settings'])
  );
  const [failedLocale, setFailedLocale] = useState<string | null>(null);
  const ensureSettingsNamespace = useCallback(() => {
    if (ready) return;
    setFailedLocale(null);
    // Opening the menu must not supersede an in-flight language switch.
    void applicationI18nLoader
      .demandPrimary(locale, ['settings'])
      .catch(() => setFailedLocale(locale));
  }, [locale, ready]);

  useEffect(() => {
    if (import.meta.env.VITEST) return undefined;
    const timer = setTimeout(ensureSettingsNamespace, 2_500);
    return () => clearTimeout(timer);
  }, [ensureSettingsNamespace]);

  const consoleNavigationQuery = useQuery({
    queryKey: [...settingsConsoleNavigationQueryKey, navigationScope],
    staleTime: navigationQueryStaleTime,
    queryFn: fetchSettingsConsoleNavigation
  });
  const sections = useMemo(() => {
    if (consoleNavigationQuery.data) {
      return settingsSectionItemsFromConsoleNavigation(
        consoleNavigationQuery.data
      );
    }

    return [];
  }, [consoleNavigationQuery.data]);
  const registryState =
    consoleNavigationQuery.data !== undefined && ready
      ? 'ready'
      : consoleNavigationQuery.isLoadingError ||
          (!ready && failedLocale === locale)
        ? 'error'
        : 'loading';

  return (
    <span
      onPointerEnter={ensureSettingsNamespace}
      onFocus={ensureSettingsNamespace}
    >
      <Menu
        className="app-shell-settings-menu"
        mode="horizontal"
        selectable={false}
        onOpenChange={(keys) => {
          if (keys.includes('settings')) ensureSettingsNamespace();
        }}
        selectedKeys={
          pathname === '/settings' || pathname.startsWith('/settings/')
            ? ['settings']
            : []
        }
        items={createSettingsChromeMenuItems({
          pathname,
          useRouterLinks,
          sections,
          registryState
        })}
        disabledOverflow
      />
    </span>
  );
}
