import { useMobilePage } from './mobile/navigation-context';
import { useSystemMetadata } from '../shared/api/system-metadata';
import { useTranslation } from 'react-i18next';
import { useSurfaceMenu } from './shell-surfaces/menu-context';
import { surfaceMenuItems } from './shell-surfaces/shell-menu';
import { useNavigate } from '@tanstack/react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { App, Menu } from 'antd';
import { MobileProfile } from './mobile/MobileProfile';
import { useState } from 'react';

import { fetchCurrentMe } from '../features/auth/api/session';
import {
  fetchAccessibleWorkspaces,
  switchActiveRole,
  switchWorkspace
} from '../features/auth/api/session-actions';
import { i18nText } from '../shared/i18n/text';
import { useAuthStore } from '../state/auth-store';
import { navigationQueryStaleTime } from '../state/navigation-query-scope';
import {
  createAccountMenuClickHandler,
  selectAccountLabel
} from './account-menu-actions';
import { createAccountMenuItems } from './account-menu-items';

interface AccountMenuBaseProps {
  mobile?: { hideHelp?: boolean; routed: boolean };
  navigateTo: (path: '/me' | '/sign-in') => Promise<void> | void;
  navigateHome: () => Promise<void> | void;
}

function AccountMenuBase({
  navigateTo,
  navigateHome,
  mobile
}: AccountMenuBaseProps) {
  const { i18n } = useTranslation('appShell');
  const { surfaces, trigger } = useSurfaceMenu();
  const queryClient = useQueryClient();
  const { message } = App.useApp();
  const [switchingRoleCode, setSwitchingRoleCode] = useState<string | null>(
    null
  );
  const [switchingWorkspaceId, setSwitchingWorkspaceId] = useState<
    string | null
  >(null);
  const {
    csrfToken,
    actor,
    me,
    availableRoles,
    setAuthenticated,
    setAnonymous
  } = useAuthStore();
  const workspacesQuery = useQuery({
    queryKey: [
      'console-workspaces',
      actor?.id ?? 'anonymous',
      actor?.current_workspace_id ?? 'none'
    ],
    queryFn: () => fetchAccessibleWorkspaces(),
    enabled: Boolean(actor?.id && csrfToken),
    staleTime: navigationQueryStaleTime,
    retry: false
  });
  const accountLabel = selectAccountLabel({ me, actor });
  const handleClick = createAccountMenuClickHandler({
    csrfToken,
    setAnonymous,
    navigateTo
  });

  const handleMenuClick = (event: { key: string }) => {
    if (event.key.startsWith('surface:')) {
      trigger(event.key.slice('surface:'.length));
      return;
    }
    if (event.key.startsWith('workspace:')) {
      const workspaceId = event.key.slice('workspace:'.length);
      if (!csrfToken || workspaceId === actor?.current_workspace_id) return;
      void (async () => {
        setSwitchingWorkspaceId(workspaceId);
        try {
          const session = await switchWorkspace(workspaceId, csrfToken);
          const refreshedMe = await fetchCurrentMe().catch(() => null);
          setAuthenticated({
            csrfToken: session.csrf_token,
            actor: session.actor,
            me: refreshedMe,
            availableRoles: session.available_roles
          });
          queryClient.clear();
          await navigateHome();
        } catch {
          void message.error(
            i18nText('appShell', 'auto.switch_workspace_failed', {
              defaultValue: 'Failed to switch workspace'
            })
          );
        } finally {
          setSwitchingWorkspaceId(null);
        }
      })();
      return;
    }

    if (!event.key.startsWith('role:')) {
      handleClick?.(event);
      return;
    }
    const roleCode = event.key.slice('role:'.length);
    if (!csrfToken || !me || roleCode === actor?.effective_display_role) return;
    void (async () => {
      setSwitchingRoleCode(roleCode);
      try {
        const session = await switchActiveRole(roleCode, csrfToken);
        const refreshedMe = await fetchCurrentMe().catch(() => null);
        setAuthenticated({
          csrfToken: session.csrf_token,
          actor: session.actor,
          me: refreshedMe,
          availableRoles: session.available_roles
        });
        queryClient.clear();
        await navigateHome();
      } catch {
        void message.error(
          i18nText('appShell', 'auto.switch_role_failed', {
            defaultValue: 'Failed to switch role'
          })
        );
      } finally {
        setSwitchingRoleCode(null);
      }
    })();
  };

  const surfaceItems = surfaceMenuItems(
    surfaces,
    i18n.resolvedLanguage ?? i18n.language
  );
  if (mobile) {
    return (
      <MobileProfile
        {...mobile}
        label={accountLabel}
        workspaces={workspacesQuery.data ?? []}
        busy={Boolean(switchingWorkspaceId || switchingRoleCode)}
        surfaces={surfaceItems}
        select={(key) => handleMenuClick({ key })}
      />
    );
  }
  const items = createAccountMenuItems(
    accountLabel,
    availableRoles,
    actor?.effective_display_role,
    switchingRoleCode,
    workspacesQuery.data ?? [],
    actor?.current_workspace_id,
    switchingWorkspaceId,
    surfaceItems
  );
  return (
    <Menu
      data-guide-target="topbar-account-menu"
      className="app-shell-account-menu"
      mode="horizontal"
      selectable={false}
      items={items}
      onClick={handleMenuClick}
      disabledOverflow
    />
  );
}

type AccountActionProps = Pick<AccountMenuBaseProps, 'mobile'>;

function RoutedAccountMenu(props: AccountActionProps) {
  const navigate = useNavigate();

  return (
    <AccountMenuBase
      {...props}
      navigateTo={(path) => navigate({ to: path })}
      navigateHome={() => navigate({ to: '/' })}
    />
  );
}

function StaticAccountMenu(props: AccountActionProps) {
  return (
    <AccountMenuBase
      {...props}
      navigateTo={(path) => {
        window.history.pushState({}, '', path);
        window.dispatchEvent(new PopStateEvent('popstate'));
      }}
      navigateHome={() => {
        window.history.pushState({}, '', '/');
        window.dispatchEvent(new PopStateEvent('popstate'));
      }}
    />
  );
}

export function AccountMenu({
  useRouterNavigation = false,
  ...props
}: AccountActionProps & {
  useRouterNavigation?: boolean;
}) {
  return useRouterNavigation ? (
    <RoutedAccountMenu {...props} />
  ) : (
    <StaticAccountMenu {...props} />
  );
}

export function MobileAccountPage({ routed = true }: { routed?: boolean }) {
  const { data } = useSystemMetadata();
  const { tab } = useMobilePage();
  if (tab) return null;
  return (
    <AccountMenu
      useRouterNavigation={routed}
      mobile={{ hideHelp: data?.hide_help_menu, routed }}
    />
  );
}
