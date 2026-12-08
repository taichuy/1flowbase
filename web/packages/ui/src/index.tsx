import { Layout } from 'antd';
import type { PropsWithChildren, ReactNode } from 'react';

export { AppThemeProvider } from './app-theme-provider';

const { Header, Content } = Layout;

export interface AppShellProps extends PropsWithChildren {
  title: string;
  logoUrl?: string | null;
  navigation?: ReactNode;
  actions?: ReactNode;
}

export function AppShell({
  title,
  logoUrl = '/icon.svg',
  navigation,
  actions,
  children
}: AppShellProps) {
  const resolvedLogoUrl = logoUrl?.trim();

  return (
    <Layout className="app-shell">
      <Header
        className="app-shell-header"
        data-window-workspace-top-inset
        role="banner"
      >
        <div className="app-shell-header-main">
          <div className="app-shell-brand">
            {resolvedLogoUrl ? (
              <img
                className="app-shell-logo"
                src={resolvedLogoUrl}
                alt=""
                aria-hidden="true"
              />
            ) : null}
            <h4 className="ant-typography app-shell-title">{title}</h4>
          </div>
          <div className="app-shell-nav">{navigation}</div>
        </div>
        {actions ? <div className="app-shell-actions">{actions}</div> : null}
      </Header>
      <Content className="app-shell-content">{children}</Content>
    </Layout>
  );
}
