import { Link } from '@tanstack/react-router';
import HomeOutlined from '@ant-design/icons/es/icons/HomeOutlined';
import { PageTreeIcon } from '../../features/frontstage/lib/page-tree-icons/registry';
import { useMobilePages } from '../../features/frontstage/api/use-mobile-pages';
import { type PropsWithChildren, type ReactNode } from 'react';
import { App, Button, Layout, Dropdown } from 'antd';
import UserOutlined from '@ant-design/icons/es/icons/UserOutlined';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import ShareAltOutlined from '@ant-design/icons/es/icons/ShareAltOutlined';
import EllipsisOutlined from '@ant-design/icons/es/icons/EllipsisOutlined';
import { MobilePage, useMobilePage } from './MobilePage';
import { useTranslation } from 'react-i18next';
import { NotificationBell } from '../../features/notifications/components/NotificationBell';
import { EmbeddedAgentAssistant } from '../../features/agent-flow/components/embedded-assistant/EmbeddedAgentAssistant';
import { mobile } from '../../features/frontstage/lib/native-modules/mobile/runtime';
import { useAssistantClientTools } from '../assistant-client-tools/context';
import { Navigation } from '../Navigation';
import './mobile-dock.css';

export function MobileDock({
  children,
  pathname,
  useRouterLinks
}: PropsWithChildren<{
  pathname: string;
  useRouterLinks: boolean;
}>) {
  const { t } = useTranslation('appShell');
  const { message } = App.useApp();
  const { panel } = useMobilePage();
  const profile = pathname === '/me' || pathname === '/me/';
  const detail =
    !profile &&
    (pathname.startsWith('/me/') ||
      pathname === '/settings' ||
      pathname.startsWith('/settings/'));
  const clientTools = useAssistantClientTools();
  const { query, pages, title } = useMobilePages();
  function link(
    path: string,
    content: ReactNode,
    className: string,
    ariaLabel?: string
  ) {
    const props = {
      className,
      'aria-label': ariaLabel,
      'aria-current':
        pathname === path || (path === '/me' && profile)
          ? ('page' as const)
          : undefined
    };
    return useRouterLinks ? (
      <Link key={path} to={path} {...props}>
        {content}
      </Link>
    ) : (
      <a key={path} href={path} {...props}>
        {content}
      </a>
    );
  }
  function failed(error: unknown) {
    if (!(error instanceof Error && error.message === 'cancelled')) {
      void message.error(t('dock.unavailable'));
    }
  }
  if (detail) {
    const heading = pathname.startsWith('/settings')
      ? t('dock.settings')
      : pathname.startsWith('/me/security')
        ? t('dock.security')
        : t('dock.profile');
    return (
      <MobilePage title={heading}>
        <Layout className="app-shell app-shell-handset">
          <Layout.Content className="app-shell-content">
            {children}
          </Layout.Content>
        </Layout>
      </MobilePage>
    );
  }
  return (
    <Layout className="app-shell app-shell-handset">
      {!profile && (
        <header className="app-handset-header" data-window-workspace-top-inset>
          <Navigation
            pathname={pathname}
            useRouterLinks={useRouterLinks}
            dock
          />
          <div className="app-handset-shortcuts">
            {query.data?.shortcuts.map((item) => {
              const page = pages.get(item.page_id);
              if (!page) return null;
              return link(
                page.path,
                <>
                  <PageTreeIcon name={item.icon ?? page.node.icon} />
                  {item.label ?? title(page.node.title)}
                </>,
                'app-handset-shortcut'
              );
            })}
          </div>
          <Dropdown
            trigger={['click']}
            placement="bottomRight"
            menu={{
              items: [
                {
                  key: 'refresh',
                  icon: <ReloadOutlined />,
                  label: t('dock.refresh')
                },
                {
                  key: 'share',
                  icon: <ShareAltOutlined />,
                  label: t('dock.share')
                }
              ],
              onClick: ({ key }) => {
                if (key === 'refresh') location.reload();
                else
                  void mobile
                    .share({ text: location.origin + location.pathname })
                    .catch(failed);
              }
            }}
          >
            <Button
              type="text"
              className="app-handset-more"
              aria-label={t('dock.more')}
              icon={<EllipsisOutlined />}
            />
          </Dropdown>
        </header>
      )}
      <Layout.Content className="app-shell-content">{children}</Layout.Content>
      {!(profile && panel) && (
        <footer
          data-personal={profile}
          className="app-dock"
          data-window-workspace-bottom-inset
        >
          {link(
            '/',
            <>
              <PageTreeIcon
                name={query.data?.home_icon}
                fallback={<HomeOutlined />}
              />
              {t('dock.home')}
            </>,
            'app-dock-item app-dock-home',
            t('dock.home')
          )}
          <EmbeddedAgentAssistant
            clientTools={clientTools}
            pageKey={pathname}
            dock
          />
          <NotificationBell dockLabel={t('dock.inbox')} />
          {link(
            '/me',
            <>
              <UserOutlined />
              {t('dock.me')}
            </>,
            'app-dock-item app-dock-me',
            t('dock.me')
          )}
        </footer>
      )}
    </Layout>
  );
}
