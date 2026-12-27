import { seedAccessFixture } from '../../test/fixtures/console-access';
import { seedConsoleOperationAccessForTests } from '../../state/console-operation-access';
const { publicMetadataMock } = vi.hoisted(() => ({
  publicMetadataMock: vi.fn()
}));

vi.mock('@1flowbase/api-client/auth', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@1flowbase/api-client/auth')>()),
  fetchPublicSystemMetadata: publicMetadataMock
}));
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import fs from 'node:fs';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

const { getConsoleNavigation, patchUserPreferences, preloadDesignModeDemand } =
  vi.hoisted(() => ({
    getConsoleNavigation: vi.fn(),
    patchUserPreferences: vi.fn(),
    preloadDesignModeDemand: vi.fn(() => Promise.resolve())
  }));

vi.mock('../design-mode-demand', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../design-mode-demand')>();
  return { ...actual, preloadDesignModeDemand };
});

vi.mock('@1flowbase/api-client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@1flowbase/api-client')>();
  return {
    ...actual,
    getConsoleNavigation,
    fetchConsoleShellSurfaces: vi.fn().mockResolvedValue({ items: [] }),
    getNotificationUnreadCount: vi.fn().mockResolvedValue({ unread_count: 0 })
  };
});

vi.mock('../../shared/user-preferences/user-preferences', async () => {
  const actual = await vi.importActual<
    typeof import('../../shared/user-preferences/user-preferences')
  >('../../shared/user-preferences/user-preferences');

  return {
    ...actual,
    patchUserPreferences
  };
});

import { AppProviders } from '../../app/AppProviders';
import { resetSeededPublicSystemMetadataForTests } from '../../shared/api/system-metadata-seed';
import { resetAuthStore, useAuthStore } from '../../state/auth-store';
import {
  resetFrontstageDesignModeStore,
  useFrontstageDesignModeStore
} from '../../state/frontstage-design-mode-store';
import { MobileAccountPage } from '../AccountMenu';
import { AppShellFrame } from '../AppShellFrame';

async function renderShell(pathname: string, content = <main>Content</main>) {
  return await renderSettled(
    <AppProviders>
      <AppShellFrame pathname={pathname}>
        {content}
      </AppShellFrame>
    </AppProviders>
  );
}

describe('AppShellFrame', () => {
  beforeEach(() => {
    window.localStorage.clear();
    resetSeededPublicSystemMetadataForTests();
    publicMetadataMock.mockReset().mockResolvedValue({
      logo_url: '/custom-logo.svg',
      system_name: 'Configured system',
      hide_login_tagline: false,
      system_description: 'Description',
      filing_html: ''
    });
    patchUserPreferences.mockReset();
    preloadDesignModeDemand.mockClear();
    getConsoleNavigation.mockReset();
    getConsoleNavigation.mockResolvedValue({
      route_definitions: [
        {
          route_id: 'home',
          surface_key: 'home',
          path: '/',
          surface_kind: 'system'
        }
      ],
      navigation_items: [
        {
          item_id: 'home',
          route_id: 'home',
          parent_item_id: null,
          label_key: 'auto.settings',
          navigation_slot: 'primary',
          order: 1
        }
      ],
      permission_bindings: []
    });
    patchUserPreferences.mockResolvedValue({
      id: 'user-1',
      account: 'root',
      name: 'Root',
      nickname: 'Root',
      email: 'root@example.com',
      phone: null,
      avatar_url: null,
      introduction: '',
      preferred_locale: null,
      effective_display_role: 'root',
      policy_fingerprint: 'fixture-policy',

      meta: {
        ui: {
          locale: {
            preferred_locale: 'en_US'
          }
        }
      }
    });
    resetAuthStore();
    resetFrontstageDesignModeStore();
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf-token',
      actor: {
        id: 'user-1',
        account: 'root',
        effective_display_role: 'root',
        current_workspace_id: 'workspace-1'
      },
      me: {
        id: 'user-1',
        account: 'root',
        name: 'Root',
        nickname: 'Root',
        email: 'root@example.com',
        phone: null,
        avatar_url: null,
        introduction: '',
        effective_display_role: 'root',
        policy_fingerprint: 'fixture-policy'
      }
    });
  });

  test('keeps ordinary Web on the original header and hamburger', async () => {
    await renderShell('/');
    expect(screen.getByRole('banner').querySelector('.app-shell-mobile-navigation-trigger')).toBeInTheDocument();
    expect(document.querySelector('.app-dock')).toBeNull();
  });

  test('Android keeps the menu above and Home in the dock', async () => {
    const ua = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android FlowbaseAndroid/2');
    try {
      await renderShell('/');
      expect(screen.getByRole('banner').querySelector('.app-dock-nav button')).toBeInTheDocument();
      const dock = document.querySelector('.app-dock')!;
      expect(dock).toHaveTextContent('Home');
      expect(dock).not.toHaveTextContent('Navigation');
      expect(dock).toHaveTextContent('AI');
      expect(dock.querySelector('a[href="/me?tab=ai"]')).toBeInTheDocument();
      expect(dock.querySelector('a[href="/me?tab=inbox"]')).toBeInTheDocument();
      expect(dock.querySelector('[data-guide-target="topbar-ui-mode"]')).toBeNull();
      expect(dock).not.toHaveTextContent('Design');
      expect(screen.getByRole('link', { name: 'Me' })).toHaveAttribute('href','/me');
      await domEvents.click(screen.getByRole('button', { name: 'More' }));
      await waitFor(() => expect(screen.getByText('Share page')).toBeVisible());
      expect(screen.queryByText('Server settings')).not.toBeInTheDocument();
    } finally { ua.mockRestore(); }
  });

  test('Android Me is a page with account details, a bottom language sheet', async () => {
    const ua = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android FlowbaseAndroid/2');
    try {
      await renderShell('/me', <MobileAccountPage routed={false} />);
      expect(await screen.findByText('Server settings')).toBeVisible();
      expect(screen.getByText('Root')).toBeVisible();
      expect(document.querySelector('.mobile-identity')).toHaveTextContent('root');
      expect(screen.queryByText('Content')).not.toBeInTheDocument();
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
      expect(screen.getByRole('link',{name:'Me'})).toHaveAttribute('aria-current','page');
      await domEvents.click(screen.getByText('Language'));
      const sheet = await screen.findByRole('dialog');
      expect(sheet).toHaveTextContent('Language');
      expect(sheet.closest('.ant-drawer-bottom')).not.toBeNull();
      expect(document.querySelector('.app-dock')).not.toBeNull();
      expect(document.querySelector('.mobile-identity')).toHaveTextContent('root');
      await domEvents.click(within(sheet).getByRole('button', {name:'Close'}));
      await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
      expect(await screen.findByText('Server settings')).toBeVisible();
      await domEvents.click(screen.getByText('Language'));
      await domEvents.click(within(await screen.findByRole('dialog')).getByText('Chinese'));
      await waitFor(()=>expect(patchUserPreferences).toHaveBeenCalled());
    } finally { ua.mockRestore(); }
  });

  test('Android logout asks before ending the session', async () => {
    const ua = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android FlowbaseAndroid/2');
    try {
      await renderShell('/me', <MobileAccountPage routed={false} />);
      await domEvents.click(await screen.findByText('Log out'));
      expect(await screen.findByRole('dialog')).toHaveTextContent('Log out of this account?');
      await domEvents.click(screen.getByText('Cancel'));
      expect(useAuthStore.getState().actor?.account).toBe('root');
    } finally {
      ua.mockRestore();
    }
  });

  test('translates primary navigation labels at render time', async () => {
    await renderShell('/');

    expect(await screen.findByText('settings')).toBeInTheDocument();
    expect(screen.queryByText('auto.settings')).not.toBeInTheDocument();
  });

  test('places the account menu after the secondary top actions', async () => {
    await renderShell('/settings/data-models');

    await waitFor(() => {
      const accountLabel = screen.getByText('Root');
      const helpTrigger = screen.getByLabelText('help');

      expect(
        helpTrigger.compareDocumentPosition(accountLabel) &
          Node.DOCUMENT_POSITION_FOLLOWING
      ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    });
  });

  test('places the AI assistant action beside the UI action', async () => {
    await renderShell('/');

    expect(await screen.findByLabelText('AI assistant')).toBeInTheDocument();
  });

  test('places the language switcher between help and account', async () => {
    await renderShell('/settings/data-models');

    await waitFor(() => {
      const helpTrigger = screen.getByLabelText('help');
      const languageTrigger = screen.getByLabelText('Switch language');
      const accountLabel = screen.getByText('Root');

      expect(
        helpTrigger.compareDocumentPosition(languageTrigger) &
          Node.DOCUMENT_POSITION_FOLLOWING
      ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
      expect(
        languageTrigger.compareDocumentPosition(accountLabel) &
          Node.DOCUMENT_POSITION_FOLLOWING
      ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    });
  });

  test('does not mark the language switcher as a selected navigation item', async () => {
    const { container } = await renderShell('/settings/data-models');

    expect(await screen.findByLabelText('Switch language')).toBeInTheDocument();
    expect(
      // Ant Design exposes submenu selected state only through its own classes.

      container.querySelector(
        '.app-shell-language-menu .ant-menu-submenu-selected'
      )
    ).not.toBeInTheDocument();
  });

  test('updates the current session locale from the language switcher', async () => {
    await renderShell('/settings/data-models');

    await domEvents.mouseEnter(await screen.findByLabelText('Switch language'));
    await domEvents.click(await screen.findByText('English'));

    await waitFor(() => {
      expect(useAuthStore.getState().me?.preferred_locale).toBe('en_US');
    });
    expect(window.localStorage.getItem('1flowbase.ui.locale_preference')).toBe(
      'en_US'
    );
    expect(patchUserPreferences).toHaveBeenCalledWith(
      {
        ui: {
          locale: {
            preferred_locale: 'en_US'
          }
        }
      },
      'csrf-token'
    );
  });

  test('uses cached locale from localStorage when the profile has no locale preference', async () => {
    window.localStorage.setItem('1flowbase.ui.locale_preference', 'en_US');
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf-token',
      actor: {
        id: 'user-1',
        account: 'root',
        effective_display_role: 'root',
        current_workspace_id: 'workspace-1'
      },
      me: {
        id: 'user-1',
        account: 'root',
        name: 'Root',
        nickname: 'Root',
        email: 'root@example.com',
        phone: null,
        avatar_url: null,
        introduction: '',
        preferred_locale: null,
        meta: {},
        effective_display_role: 'root',
        policy_fingerprint: 'fixture-policy'
      }
    });

    await renderShell('/settings/data-models');

    expect(await screen.findByLabelText('Switch language')).toBeInTheDocument();
  });

  test('places frontstage design mode icon before settings and toggles shared state', async () => {
    await renderShell('/frontstage');

    await waitFor(() => {
      const settingsTrigger = screen.getByLabelText('settings');
      const designButton = screen.getByLabelText('Enter design mode');
      const helpTrigger = screen.getByLabelText('help');

      expect(
        designButton.compareDocumentPosition(settingsTrigger) &
          Node.DOCUMENT_POSITION_FOLLOWING
      ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
      expect(
        settingsTrigger.compareDocumentPosition(helpTrigger) &
          Node.DOCUMENT_POSITION_FOLLOWING
      ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
      expect(designButton).not.toBeChecked();
    });

    await domEvents.click(screen.getByLabelText('Enter design mode'));

    expect(useFrontstageDesignModeStore.getState().isDesignMode).toBe(true);
    expect(screen.getByLabelText('Exit design mode')).toBeChecked();
  });

  test('hides UI without backend design access and exits design mode when access is revoked', async () => {
    const me = { ...useAuthStore.getState().me!, effective_display_role: 'viewer', policy_fingerprint: 'fixture-policy' };
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf-token',
      actor: { id: 'user-1', account: 'viewer', effective_display_role: 'viewer', current_workspace_id: 'workspace-1' },
      me
    });
    await renderShell('/');
    expect(screen.queryByText('UI')).not.toBeInTheDocument();
    await act(async () => { useAuthStore.getState().setMe({ ...me, policy_fingerprint: 'granted-policy' }); seedAccessFixture(['frontstage.page.design']); });
    expect(screen.getByLabelText('Enter design mode')).toBeInTheDocument();
    await domEvents.click(screen.getByLabelText('Enter design mode'));
    expect(useFrontstageDesignModeStore.getState().isDesignMode).toBe(true);
    await act(async () => { useAuthStore.getState().setMe(me); seedConsoleOperationAccessForTests({ 'frontstage.page.design': false }); });
    expect(screen.queryByText('UI')).not.toBeInTheDocument();
    expect(useFrontstageDesignModeStore.getState().isDesignMode).toBe(false);
  });

  test('prepares authorized design demand on intent rather than a one-second background timer', async () => {
    await renderShell('/');
    expect(preloadDesignModeDemand).not.toHaveBeenCalled();
    const action = screen.getByLabelText('Enter design mode');
    await act(async () => { action.focus(); });
    expect(preloadDesignModeDemand).toHaveBeenCalledTimes(1);
    await domEvents.click(action);
    expect(useFrontstageDesignModeStore.getState().isDesignMode).toBe(true);
  });

  test('renders frontstage design mode button globally on non-frontstage pages without navigating', async () => {
    const locationSpy = vi.fn();
    const originalLocation = window.location;

    // Mock window.location
    const mutableWindow = window as unknown as { location?: Location };
    delete mutableWindow.location;
    Object.defineProperty(window, 'location', {
      configurable: true,
      writable: true,
      value: {
        ...originalLocation,
        assign: vi.fn(),
        replace: vi.fn(),
        get href() {
          return 'http://localhost/';
        },
        set href(val: string) {
          locationSpy(val);
        },
        search: ''
      } as Location
    });

    await renderShell('/');

    await waitFor(() => {
      const designButton = screen.getByLabelText('Enter design mode');
      expect(designButton).toBeInTheDocument();
    });

    await domEvents.click(screen.getByLabelText('Enter design mode'));

    expect(useFrontstageDesignModeStore.getState().isDesignMode).toBe(true);
    expect(locationSpy).not.toHaveBeenCalled();

    // restore
    Object.defineProperty(window, 'location', {
      configurable: true,
      writable: true,
      value: originalLocation
    });
  });

  test('AC-003 keeps the compact top actions in the horizontal mobile header', () => {
    const appShellCss = fs.readFileSync(
      path.resolve(import.meta.dirname, '../app-shell.css'),
      'utf8'
    );
    const headerRule = appShellCss.match(
      /\.app-shell-header\.ant-layout-header \{([\s\S]*?)\n\}/
    )?.[1];
    const actionRowRule = appShellCss.match(
      /\.app-shell-action-row\.ant-space \{([\s\S]*?)\n\}/
    )?.[1];
    const mobileActionsRule = appShellCss.match(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-actions \{([\s\S]*?)\n {2}\}/
    )?.[1];
    const mobileHeaderMainRule = appShellCss.match(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-header-main \{([\s\S]*?)\n {2}\}/
    )?.[1];
    const mobileNavigationRule = appShellCss.match(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-navigation \{([\s\S]*?)\n {2}\}/
    )?.[1];
    const mobileMenuRule = appShellCss.match(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-menu\.ant-menu-horizontal \{([\s\S]*?)\n {2}\}/
    )?.[1];
    const mobileTriggerRule = appShellCss.match(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-mobile-navigation-trigger\.ant-btn \{([\s\S]*?)\n {2}\}/
    )?.[1];

    expect(headerRule).toContain('flex-wrap: nowrap;');
    expect(headerRule).toContain('overflow-x: auto;');
    expect(headerRule).toContain('overflow-y: hidden;');
    expect(headerRule).toContain('white-space: nowrap;');
    expect(actionRowRule).toContain('flex-wrap: nowrap;');
    expect(headerRule).not.toContain('flex-direction: column;');
    expect(headerRule).toContain('height: 56px;');
    expect(mobileActionsRule).toContain('align-self: center;');
    expect(mobileActionsRule).toContain('width: auto;');
    expect(mobileActionsRule).toContain('max-width: none;');
    expect(mobileHeaderMainRule).toContain('flex: none;');
    expect(mobileHeaderMainRule).toContain('min-width: max-content;');
    expect(appShellCss).toMatch(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-brand \{[\s\S]*?display: none;/
    );
    expect(mobileNavigationRule).toContain('flex: none;');
    expect(mobileNavigationRule).toContain('min-width: 0;');
    expect(mobileMenuRule).toContain('display: none;');
    expect(mobileTriggerRule).toContain('display: inline-flex;');
    expect(appShellCss).not.toContain(
      '.app-shell-actions .app-shell-design-menu.ant-menu-horizontal'
    );
    expect(appShellCss).toMatch(
      /\.app-shell-language-label,\r?\n {2}\.app-shell-account-label,[\s\S]*?display: none;/
    );
    expect(appShellCss).toMatch(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-header\.ant-layout-header \{[\s\S]*?overflow-x: auto;/
    );
    expect(appShellCss).toMatch(
      /@media \(max-width: 991px\) \{[\s\S]*?\.app-shell-nav \{[\s\S]*?order: -1;/
    );
  });

  test('AC-001 lets the primary menu collect overflow before it reaches fixed header actions', () => {
    const navigationSource = fs.readFileSync(
      path.resolve(import.meta.dirname, '../Navigation.tsx'),
      'utf8'
    );
    const appShellCss = fs.readFileSync(
      path.resolve(import.meta.dirname, '../app-shell.css'),
      'utf8'
    );
    const menuRule = appShellCss.match(
      /\.app-shell-menu\.ant-menu-horizontal \{([\s\S]*?)\n\}/
    )?.[1];
    const menuItemRule = appShellCss.match(
      /\.app-shell-menu\.ant-menu-horizontal > \.ant-menu-item,\r?\n\.app-shell-menu\.ant-menu-horizontal > \.ant-menu-overflow-item \{([\s\S]*?)\n\}/
    )?.[1];

    expect(navigationSource).not.toContain('disabledOverflow');
    expect(menuRule).toContain('gap: 0;');
    expect(menuItemRule).toContain('padding-inline: 6px !important;');
  });

  test('system branding uses public metadata for the shell title and logo', async () => {
    window.localStorage.setItem('1flowbase.ui.locale_preference', 'en_US');
    publicMetadataMock.mockResolvedValue({
      logo_url: '/custom-logo.svg',
      system_name: 'Configured system',
      page_title: 'Commercial Browser Title',
      hide_login_tagline: false,
      system_description: 'Description',
      filing_html: '',
      hide_help_menu: false
    });
    await renderShell('/');
    expect(await screen.findByText('Configured system')).toBeVisible();
    expect(document.title).toBe('Commercial Browser Title');
    expect(screen.getByLabelText('help')).toBeInTheDocument();
    expect(document.querySelector('.app-shell-logo')).toHaveAttribute(
      'src',
      '/custom-logo.svg'
    );
  });

  test('system branding omits topbar logo element when logo_url is cleared', async () => {
    window.localStorage.setItem('1flowbase.ui.locale_preference', 'en_US');
    publicMetadataMock.mockResolvedValue({
      logo_url: '',
      system_name: 'Configured system',
      hide_login_tagline: false,
      system_description: 'Description',
      filing_html: '',
      hide_help_menu: false
    });
    await renderShell('/');
    expect(await screen.findByText('Configured system')).toBeVisible();
    expect(document.querySelector('.app-shell-logo')).not.toBeInTheDocument();
    expect(document.querySelector('.app-shell-brand')?.children).toHaveLength(1);
    await domEvents.click(
      document.querySelector('.app-shell-mobile-navigation-trigger')!
    );
    await waitFor(() =>
      expect(
        document.querySelector('.app-shell-mobile-navigation-brand')
      ).toBeInTheDocument()
    );
    expect(
      document.querySelector('.app-shell-mobile-navigation-brand img')
    ).not.toBeInTheDocument();
  });

  test('commercial hide_help_menu removes the topbar help button and github menu', async () => {
    window.localStorage.setItem('1flowbase.ui.locale_preference', 'en_US');
    publicMetadataMock.mockResolvedValue({
      logo_url: '/custom-logo.svg',
      system_name: 'Configured system',
      hide_login_tagline: false,
      system_description: 'Description',
      filing_html: '',
      hide_help_menu: true
    });
    await renderShell('/');
    expect(await screen.findByText('Configured system')).toBeVisible();
    expect(screen.queryByLabelText('help')).not.toBeInTheDocument();
  });
});

async function dispatch<T>(event: () => T) {
  let result!: T;
  await act(async () => { result = event(); });
  return result;
}

async function renderSettled(...args: Parameters<typeof render>) {
  let view!: ReturnType<typeof render>;
  await act(async () => { view = render(...args); });
  return view;
}

const domEvents = {
  mouseEnter: (...args: Parameters<typeof fireEvent.mouseEnter>) => dispatch(() => fireEvent.mouseEnter(...args)),
  click: (...args: Parameters<typeof fireEvent.click>) => dispatch(() => fireEvent.click(...args))
};

afterEach(async () => {
  cleanup();
  await act(async () => {
    resetAuthStore();
    resetFrontstageDesignModeStore();
  });
});
