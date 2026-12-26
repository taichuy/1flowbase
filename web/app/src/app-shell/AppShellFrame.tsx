import { rendererFor } from '../shared/surface';
import { useSystemMetadata } from '../shared/api/system-metadata';
import { NotificationBell } from '../features/notifications/components/NotificationBell';
import { onlineManager } from '@tanstack/react-query';
import { useSyncExternalStore, useLayoutEffect, type PropsWithChildren } from 'react';

import { AppShell } from '@1flowbase/ui';
import { Link } from '@tanstack/react-router';
import { Space } from 'antd';
import { useTranslation } from 'react-i18next';

import { AccountMenu } from './AccountMenu';
import { ShellSurfaceRuntimeProvider } from './shell-surfaces/ShellSurfaceRuntimeProvider';
import { AssistantClientToolProvider } from './AssistantClientTools';
import { useAssistantClientTools } from './assistant-client-tools/context';
import { FrontstageDesignModeAction } from './FrontstageDesignModeAction';
import { HelpChromeMenu } from './HelpChromeMenu';
import { LanguageChromeMenu } from './LanguageChromeMenu';
import { Navigation } from './Navigation';
import { SettingsChromeMenu } from './SettingsChromeMenu';
import { getSecondaryChromeRoutes } from '../routes/route-helpers';
import { EmbeddedAgentAssistant } from '../features/agent-flow/components/embedded-assistant/EmbeddedAgentAssistant';
import './app-shell.css';
import { MobileNavigation } from './mobile/MobilePage';
import { MobileDock } from './mobile/MobileDock';

function renderActionLink(
  pathname: string,
  label: string,
  useRouterLinks: boolean,
  isCurrent: boolean
) {
  if (useRouterLinks) {
    return (
      <Link
        to={pathname}
        className="app-shell-menu-link"
        aria-current={isCurrent ? 'page' : undefined}
      >
        {label}
      </Link>
    );
  }

  return (
    <a
      href={pathname}
      className="app-shell-menu-link"
      aria-current={isCurrent ? 'page' : undefined}
    >
      {label}
    </a>
  );
}

function AppShellFrameContent({
  children,
  pathname = '/',
  useRouterLinks = false
}: PropsWithChildren<{ pathname?: string; useRouterLinks?: boolean }>) {
  const { t } = useTranslation('appShell');
  const { data: metadata } = useSystemMetadata();
  const secondaryActions = getSecondaryChromeRoutes();
  const assistantClientTools = useAssistantClientTools();

  useLayoutEffect(() => {
    if (performance.getEntriesByName('1flowbase:ShellReady').length === 0) {
      performance.mark('1flowbase:ShellReady');
    }
  }, []);

  // Only the matching native shell opts in. Narrow browsers keep the Web header.
  if (rendererFor('shell.frame') === 'mobile') {
    return (
      <MobileNavigation routed={useRouterLinks}>
        <MobileDock pathname={pathname} useRouterLinks={useRouterLinks}>
          {children}
        </MobileDock>
      </MobileNavigation>
    );
  }

  const tools = (
    <>
      {secondaryActions.map((route) => (
        <span key={route.id}>
          {route.id === 'settings' ? (
            <SettingsChromeMenu
              pathname={pathname}
              useRouterLinks={useRouterLinks}
            />
          ) : (
            renderActionLink(
              route.path,
              t(route.navLabelKey!),
              useRouterLinks,
              route.selectedMatchers.some((match) => match(pathname))
            )
          )}
        </span>
      ))}
      {metadata?.hide_help_menu ? null : <HelpChromeMenu />}
      <LanguageChromeMenu />
    </>
  );
  return (
    <AppShell
      title={metadata?.system_name ?? ''}
      logoUrl={metadata ? metadata.logo_url : ''}
      navigation={
        <Navigation pathname={pathname} useRouterLinks={useRouterLinks} />
      }
      actions={
        <Space className="app-shell-action-row" size={20}>
          <span className="app-shell-secondary-actions">
            <span className="app-shell-mode-actions">
              <FrontstageDesignModeAction />
              <EmbeddedAgentAssistant
                clientTools={assistantClientTools}
                pageKey={pathname}
              />
            </span>
            <NotificationBell />
            {tools}
          </span>
          <AccountMenu useRouterNavigation={useRouterLinks} />
        </Space>
      }
    >
      {children}
    </AppShell>
  );
}

const onNetworkChange = (notify: () => void) => onlineManager.subscribe(notify);
function NetworkNotice() {
  const { t } = useTranslation('appShell');
  const online = useSyncExternalStore(onNetworkChange, () => onlineManager.isOnline());
  return online ? null : <div className="app-shell-offline" role="status">{t('dock.offline_notice')}</div>;
}

export function AppShellFrame(
  props: PropsWithChildren<{
    pathname?: string;
    useRouterLinks?: boolean;
  }>
) {
  return (
    <AssistantClientToolProvider>
      <ShellSurfaceRuntimeProvider routed={props.useRouterLinks}>
        <NetworkNotice />
        <AppShellFrameContent {...props} />
      </ShellSurfaceRuntimeProvider>
    </AssistantClientToolProvider>
  );
}
