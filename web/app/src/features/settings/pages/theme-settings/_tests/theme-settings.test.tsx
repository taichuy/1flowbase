import { ThemeSettingsPanel } from '../ThemeSettingsPanel';
import { AppThemeProvider } from '@1flowbase/ui/app-theme-provider';
import type {
  ActiveSystemTheme,
  SystemThemePreset
} from '@1flowbase/api-client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { I18nextProvider } from 'react-i18next';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { systemMetadataQueryKey } from '../../../../../shared/api/system-metadata';
import { appI18n } from '../../../../../shared/i18n/app-i18n';
import { useAuthStore } from '../../../../../state/auth-store';
import { useSystemThemeStore } from '../../../../../state/system-theme-store';
import * as api from '../../../api/system/system-theme';

const access = vi.hoisted(() => ({ denied: new Set<string>() }));
vi.mock('../../../../../state/console-operation-access', () => ({
  useConsoleOperationAccess: () => (operation: string) =>
    !access.denied.has(operation)
}));
vi.mock('../../../api/system/system-theme', () => ({
  systemThemesQueryKey: ['settings', 'system-themes'],
  listConsoleSystemThemes: vi.fn(),
  activateConsoleSystemTheme: vi.fn(),
  createConsoleSystemTheme: vi.fn(),
  updateConsoleSystemTheme: vi.fn(),
  deleteConsoleSystemTheme: vi.fn()
}));

const builtin: SystemThemePreset = {
  id: 'default',
  name: 'Default',
  is_builtin: true,
  is_active: true,
  primary_color: '#00ab73',
  accent_color: '#1677ff',
  surface_tint_mode: 'auto',
  bg_page: null,
  button_style: 'soft',
  description: '',
  created_at: null,
  updated_at: null
};
const custom: SystemThemePreset = {
  ...builtin,
  id: 'custom-a',
  name: 'Violet dusk',
  is_builtin: false,
  is_active: false,
  primary_color: '#7c3aed',
  description: 'A custom preset'
};
const activeSnapshot = ({
  id, name, is_builtin, primary_color, accent_color, surface_tint_mode, bg_page, button_style
}: SystemThemePreset): ActiveSystemTheme => ({
  id, name, is_builtin, primary_color, accent_color, surface_tint_mode, bg_page, button_style
});

function ThemedPanel() {
  const seed = useSystemThemeStore(
    (state) => state.previewTheme ?? state.activeTheme
  );
  return (
    <AppThemeProvider themeSeed={seed}>
      <ThemeSettingsPanel />
    </AppThemeProvider>
  );
}

async function showThemes() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } }
  });
  client.setQueryData(systemMetadataQueryKey, { system_name: 'Workspace' });
  const view = render(
    <I18nextProvider i18n={appI18n}>
      <QueryClientProvider client={client}>
        <ThemedPanel />
      </QueryClientProvider>
    </I18nextProvider>
  );
  await screen.findByRole('row', { name: /Violet dusk/ });
  return { ...view, client };
}

const violetRow = () =>
  within(screen.getByRole('row', { name: /Violet dusk/ }));
const primary = () =>
  document.documentElement.style.getPropertyValue('--color-primary');

beforeEach(async () => {
  await appI18n.changeLanguage('en_US');
  vi.clearAllMocks();
  access.denied.clear();
  localStorage.clear();
  sessionStorage.clear();
  useAuthStore.setState({ csrfToken: 'theme-csrf' });
  useSystemThemeStore.setState({
    activeTheme: activeSnapshot(builtin),
    previewTheme: null
  });
  vi.mocked(api.listConsoleSystemThemes).mockResolvedValue([builtin, custom]);
});

describe('theme management', () => {
  it('renders the built-in and custom themes, with a click-triggered overflow and confirmed delete', async () => {
    vi.mocked(api.deleteConsoleSystemTheme).mockResolvedValue(undefined);
    await showThemes();
    expect(
      screen.getByRole('row', { name: /Default theme/ })
    ).toHaveTextContent('Enabled');
    expect(violetRow().getByText('A custom preset')).toBeVisible();
    expect(violetRow().getByText('#7c3aed')).toBeVisible();
    expect(
      violetRow().queryByRole('button', { name: 'Delete' })
    ).not.toBeInTheDocument();
    fireEvent.click(violetRow().getByRole('button', { name: 'More' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    expect(api.deleteConsoleSystemTheme).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    await waitFor(() =>
      expect(api.deleteConsoleSystemTheme).toHaveBeenCalledWith(
        custom.id,
        'theme-csrf'
      )
    );
  });

  it('creates a preset using the real ColorPicker and keeps the server theme after save', async () => {
    useSystemThemeStore.setState({ activeTheme: activeSnapshot(custom) });
    vi.mocked(api.createConsoleSystemTheme).mockResolvedValue(custom);
    await showThemes();
    fireEvent.click(screen.getByRole('button', { name: 'New theme preset' }));
    const drawer = within(await screen.findByRole('dialog'));
    fireEvent.change(drawer.getByRole('textbox', { name: 'Theme name' }), {
      target: { value: 'Indigo' }
    });
    fireEvent.click(drawer.getByRole('button', { name: 'Primary color' }));
    fireEvent.change(await screen.findByDisplayValue('7c3aed'), {
      target: { value: '4F46E5' }
    });
    await waitFor(() => expect(primary()).toBe('#4f46e5'));
    fireEvent.click(drawer.getByRole('button', { name: 'save' }));
    await waitFor(() =>
      expect(api.createConsoleSystemTheme).toHaveBeenCalledWith(
        expect.objectContaining({
          name: 'Indigo',
          primary_color: '#4f46e5',
          bg_page: null
        }),
        'theme-csrf'
      )
    );
    await waitFor(() => expect(primary()).toBe(custom.primary_color));
  });

  it('rolls live preview back when switched off, cancelled, or unmounted', async () => {
    const view = await showThemes();
    fireEvent.click(violetRow().getByRole('button', { name: 'Edit' }));
    expect(primary()).toBe(custom.primary_color);
    const drawer = within(await screen.findByRole('dialog'));
    fireEvent.click(
      drawer.getByRole('switch', { name: 'Preview on the page' })
    );
    expect(primary()).toBe(builtin.primary_color);
    fireEvent.click(
      drawer.getByRole('switch', { name: 'Preview on the page' })
    );
    expect(primary()).toBe(custom.primary_color);
    fireEvent.click(drawer.getByRole('button', { name: 'Cancel' }));
    expect(primary()).toBe(builtin.primary_color);
    expect(useSystemThemeStore.getState().previewTheme).toBeNull();
    fireEvent.click(violetRow().getByRole('button', { name: 'Edit' }));
    view.unmount();
    expect(primary()).toBe(builtin.primary_color);
    expect(useSystemThemeStore.getState().previewTheme).toBeNull();
  });

  it('synchronizes activation and edits to the active theme without allowing deletion', async () => {
    const activated = activeSnapshot(custom);
    vi.mocked(api.activateConsoleSystemTheme).mockResolvedValue(activated);
    vi.mocked(api.listConsoleSystemThemes)
      .mockResolvedValueOnce([builtin, custom])
      .mockResolvedValue([
        { ...builtin, is_active: false },
        { ...custom, is_active: true }
      ]);
    const { client } = await showThemes();
    fireEvent.click(violetRow().getByRole('button', { name: 'enable' }));
    await waitFor(() =>
      expect(useSystemThemeStore.getState().activeTheme).toEqual(activated)
    );
    expect(client.getQueryData(systemMetadataQueryKey)).toEqual({
      system_name: 'Workspace',
      active_theme: activated
    });
    expect(
      JSON.parse(localStorage.getItem('1flowbase.ui.active_theme')!)
    ).toEqual(activated);
    await waitFor(() =>
      expect(violetRow().getByRole('button', { name: 'Delete' })).toBeDisabled()
    );

    const updated = {
      ...custom,
      is_active: true,
      name: 'Violet dusk updated',
      accent_color: '#db2777'
    };
    vi.mocked(api.updateConsoleSystemTheme).mockResolvedValue(updated);
    fireEvent.click(violetRow().getByRole('button', { name: 'Edit' }));
    const drawer = within(await screen.findByRole('dialog'));
    fireEvent.change(drawer.getByRole('textbox', { name: 'Theme name' }), {
      target: { value: updated.name }
    });
    fireEvent.click(drawer.getByRole('button', { name: 'Accent color' }));
    fireEvent.change(await screen.findByDisplayValue('1677ff'), {
      target: { value: 'DB2777' }
    });
    fireEvent.click(drawer.getByRole('button', { name: 'save' }));
    await waitFor(() =>
      expect(client.getQueryData(systemMetadataQueryKey)).toMatchObject({
        active_theme: { name: updated.name }
      })
    );
    expect(api.updateConsoleSystemTheme).toHaveBeenCalledWith(
      custom.id,
      expect.objectContaining({
        name: updated.name,
        accent_color: updated.accent_color
      }),
      'theme-csrf'
    );
    expect(useSystemThemeStore.getState().activeTheme?.name).toBe(updated.name);
  });

  it('hides unavailable write actions', async () => {
    ['create', 'update', 'delete', 'activate'].forEach((name) =>
      access.denied.add(`system.theme.${name}`)
    );
    await showThemes();
    expect(
      screen.queryByRole('button', { name: 'New theme preset' })
    ).not.toBeInTheDocument();
    expect(violetRow().queryByRole('button')).not.toBeInTheDocument();
  });
});

it('renders the scoped session snapshot while revalidating the theme list', async () => {
  const scope = JSON.stringify([null,null,null,null]);
  sessionStorage.setItem(`1fb:st:${scope}`, JSON.stringify([custom]));
  sessionStorage.setItem('1fb:st:previous', '[]');
  let finish!: (themes: SystemThemePreset[]) => void;
  vi.mocked(api.listConsoleSystemThemes).mockReturnValue(new Promise(resolve => { finish = resolve; }));
  await showThemes();
  expect(violetRow().getByText('A custom preset')).toBeVisible();
  finish([builtin]);
  await waitFor(() => expect(sessionStorage.getItem('1fb:st:previous')).toBeNull());
  expect(JSON.parse(sessionStorage.getItem(`1fb:st:${scope}`)!)).toEqual([builtin]);
});
