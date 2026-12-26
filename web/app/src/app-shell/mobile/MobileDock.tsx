import { pageActivation } from '../../features/frontstage/lib/runtime-cache/page-activation';
import { useQueryClient } from '@tanstack/react-query';
import { Component, useState, type ErrorInfo } from 'react';
import { useHostBack } from './host-back';
import { accountPresentation } from '../../shared/surface';
import { Link } from '@tanstack/react-router';
import HomeOutlined from '@ant-design/icons/es/icons/HomeOutlined';
import { PageTreeIcon } from '../../features/frontstage/lib/page-tree-icons/registry';
import { useMobilePages } from '../../features/frontstage/api/use-mobile-pages';
import { MobileHomePath } from '../../routes/MobileFrontstage';
import { useContext, type PropsWithChildren, type ReactNode } from 'react';
import { App, Button, Layout, Dropdown } from 'antd';
import UserOutlined from '@ant-design/icons/es/icons/UserOutlined';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import ShareAltOutlined from '@ant-design/icons/es/icons/ShareAltOutlined';
import EllipsisOutlined from '@ant-design/icons/es/icons/EllipsisOutlined';
import { MobilePage, useMobilePage } from './MobilePage';
import { useTranslation } from 'react-i18next';
import { Badge } from 'antd';
import RobotOutlined from '@ant-design/icons/es/icons/RobotOutlined';
import BellOutlined from '@ant-design/icons/es/icons/BellOutlined';
import { useNotificationInbox } from '../../features/notifications/hooks/use-notification-inbox';
import { useAuthStore } from '../../state/auth-store';
import { selectNavigationQueryScope } from '../../state/navigation-query-scope';
import { MobileTabPage } from './MobileTabs';
import { mobile } from '../../features/frontstage/lib/native-modules/mobile/runtime';
import { Navigation } from '../Navigation';
import './mobile-dock.css';

class MobileViewportErrorBoundary extends Component<
  {
    resetKey: string;
    message: string;
    retryLabel: string;
    children: ReactNode;
  },
  { hasError: boolean }
> {
  override state = { hasError: false };

  static getDerivedStateFromError() {
    return { hasError: true };
  }

  override componentDidUpdate(prevProps: { resetKey: string }) {
    if (prevProps.resetKey !== this.props.resetKey && this.state.hasError) {
      this.setState({ hasError: false });
    }
  }

  override componentDidCatch(_error: Error, _info: ErrorInfo) {
    // Error is isolated to the page viewport so the mobile dock stays usable.
  }

  override render() {
    if (this.state.hasError) {
      return (
        <div
          role="alert"
          style={{
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 12,
            padding: '48px 20px',
            textAlign: 'center',
            color: 'var(--text-secondary)'
          }}
        >
          <span>{this.props.message}</span>
          <Button
            type="primary"
            onClick={() => this.setState({ hasError: false })}
          >
            {this.props.retryLabel}
          </Button>
        </div>
      );
    }
    return this.props.children;
  }
}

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
  const { panel, tab } = useMobilePage();
  const client = useQueryClient();
  const [more, setMore] = useState(false);
  useHostBack(more, () => setMore(false));
  const home = useContext(MobileHomePath);
  const scope = useAuthStore(selectNavigationQueryScope);
  const inbox = useNotificationInbox(tab === 'inbox');
  const profile = pathname === '/me' || pathname === '/me/';
  const detail =
    !profile &&
    (pathname.startsWith('/me/') ||
      pathname === '/settings' ||
      pathname.startsWith('/settings/'));
  const { query, pages, title } = useMobilePages();
  function link(
    path: string,
    content: ReactNode,
    className: string,
    ariaLabel?: string,
    target?: 'ai' | 'inbox'
  ) {
    const props = {
      className,
      'aria-label': ariaLabel,
      'aria-current': (
        target
          ? tab === target
          : !tab && (pathname === path || (path === '/me' && profile))
      )
        ? ('page' as const)
        : undefined
    };
    return useRouterLinks ? (
      <Link
        key={target ?? path}
        to={path}
        search={target ? { tab: target } : {}}
        {...props}
      >
        {content}
      </Link>
    ) : (
      <a
        key={target ?? path}
        href={target ? `${path}?tab=${target}` : path}
        {...props}
      >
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
    <Layout
      className="app-shell app-shell-handset"
      data-tab={tab}
      data-page-host={!profile || undefined}
    >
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
            open={more}
            onOpenChange={setMore}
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
                setMore(false);
                if (key === 'refresh') {
                  if (!pageActivation.get(client)?.refresh()) location.reload();
                } else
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
      <Layout.Content
        className="app-shell-content"
        data-flowbase-page-viewport={!profile ? '' : undefined}
      >
        <MobileViewportErrorBoundary
          resetKey={`${pathname}:${tab ?? ''}`}
          message={t('dock.unavailable')}
          retryLabel={t('dock.refresh')}
        >
          {children}
        </MobileViewportErrorBoundary>
        {inbox.authenticated && <MobileTabPage key={scope} inbox={inbox} />}
      </Layout.Content>
      {!(profile && panel && accountPresentation[panel] === 'page') && (
        <footer
          data-personal={profile && !tab}
          className="app-dock"
          data-window-workspace-bottom-inset
        >
          {link(
            home,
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
          {link(
            '/me',
            <>
              <RobotOutlined />
              AI
            </>,
            'app-dock-item app-dock-tab',
            t('auto.assistant'),
            'ai'
          )}
          {inbox.authenticated &&
            link(
              '/me',
              <>
                <Badge count={inbox.unread.data?.unread_count} size="small">
                  <BellOutlined />
                </Badge>
                {t('dock.inbox')}
              </>,
              'app-dock-item app-dock-tab',
              t('dock.inbox'),
              'inbox'
            )}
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
