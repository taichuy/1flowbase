import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, test, vi } from 'vitest';
import { useQueryClient } from '@tanstack/react-query';
const { fetchSettings, saveSettings } = vi.hoisted(() => ({
  fetchSettings: vi.fn(),
  saveSettings: vi.fn()
}));
vi.mock('../../../api/system/system-branding', () => ({
  fetchConsoleSystemSettings: fetchSettings,
  saveConsoleSystemSettings: saveSettings,
  systemSettingsQueryKey: ['settings', 'system-branding']
}));
import { AppProviders } from '../../../../../app/AppProviders';
import { SystemSettingsPanel } from '../SystemSettingsPanel';
import { useAuthStore } from '../../../../../state/auth-store';
import { systemMetadataQueryKey } from '../../../../../shared/api/system-metadata';
import { setSeededPublicSystemMetadata } from '../../../../../shared/api/system-metadata-seed';
const initial = {
  logo_url: '/icon.svg',
  system_name: '1flowbase',
  hide_login_tagline: false,
  system_description: '介绍',
  filing_html: ''
};
function PublicBrandObserver() {
  const queryClient = useQueryClient();
  return (
    <button
      onClick={() => {
        document.title =
          queryClient.getQueryData<typeof initial>(systemMetadataQueryKey)
            ?.system_name ?? '';
      }}
    >
      Read public cache
    </button>
  );
}
beforeEach(() => {
  setSeededPublicSystemMetadata({...initial, page_title: initial.system_name});
  fetchSettings.mockReset().mockResolvedValue(initial);
  saveSettings.mockReset().mockImplementation(async (value) => value);
  setOperations(['system.branding.get', 'system.branding.save']);
});
test('saves the entire form, preserves HTML and publishes updated public metadata', async () => {
  render(
    <AppProviders>
      <SystemSettingsPanel />
      <PublicBrandObserver />
    </AppProviders>
  );
  await screen.findByDisplayValue('1flowbase');
  expect(screen.getByRole('tab', { name: '系统设置' })).toHaveAttribute('aria-selected', 'true');
  expect(screen.getByRole('tab', { name: '移动端设置' })).toHaveAttribute('aria-selected', 'false');
  fireEvent.change(screen.getByLabelText('系统名称'), {
    target: { value: '新系统' }
  });
  expect(screen.queryByLabelText('登录页左侧标题')).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('switch', { name: '关闭登录左侧标语' }));
  const html =
    '<style>a{color:red}</style><a href="https://example.com" data-x="free">备案</a>';
  fireEvent.change(screen.getByLabelText('备案 HTML'), {
    target: { value: html }
  });
  fireEvent.click(screen.getByRole('button', { name: '保 存' }));
  await waitFor(() =>
    expect(saveSettings).toHaveBeenCalledWith(
      {
        ...initial,
        system_name: '新系统',
        hide_login_tagline: true,
        filing_html: html
      },
      'csrf-test'
    )
  );
  await screen.findByText('系统设置已保存');
  fireEvent.click(screen.getByText('Read public cache'));
  expect(document.title).toBe('新系统');
  fireEvent.change(screen.getByLabelText('系统名称'), {
    target: { value: '未保存' }
  });
  fireEvent.click(screen.getByRole('button', { name: '重 置' }));
  expect(screen.getByLabelText('系统名称')).toHaveValue('新系统');
  expect(
    screen.getByRole('switch', { name: '关闭登录左侧标语' })
  ).toBeChecked();
});
test('reset restores persisted values and a blank system name does not save', async () => {
  render(
    <AppProviders>
      <SystemSettingsPanel />
    </AppProviders>
  );
  await screen.findByDisplayValue('1flowbase');
  fireEvent.change(screen.getByLabelText('系统名称'), {
    target: { value: '草稿' }
  });
  fireEvent.click(screen.getByRole('button', { name: '重 置' }));
  expect(screen.getByLabelText('系统名称')).toHaveValue('1flowbase');
  fireEvent.change(screen.getByLabelText('系统名称'), {
    target: { value: '   ' }
  });
  fireEvent.click(screen.getByRole('button', { name: '保 存' }));
  await screen.findByText('请输入系统名称');
  expect(saveSettings).not.toHaveBeenCalled();
});

function setOperations(permissions: string[]) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-test',
    actor: { id: 'user-1', account: 'member', effective_display_role: 'member', current_workspace_id: 'workspace-1' },
    me: { id: 'user-1', account: 'member', email: '', phone: null, nickname: '', name: '', avatar_url: null, introduction: '', effective_display_role: 'member', policy_fingerprint: 'fixture-policy' }
  });
  seedAccessFixture(permissions);
}

test('view access preserves branding data while save and upload stay disabled', async () => {
  setOperations(['system.branding.get']);
  const { container } = render(<AppProviders><SystemSettingsPanel /></AppProviders>);
  await screen.findByDisplayValue('1flowbase');
  expect(screen.getByLabelText('系统名称')).toBeDisabled();
  expect(screen.getByRole('button', { name: '保 存' })).toBeDisabled();
  expect(container.querySelector('input[type="file"]')).toBeDisabled();
  expect(screen.queryByRole('button', { name: '删除 Logo' })).not.toBeInTheDocument();
  fireEvent.submit(container.querySelector('form')!);
  expect(saveSettings).not.toHaveBeenCalled();
});

test('removes logo from preview, restores on reset, and persists empty logo_url on save', async () => {
  render(<AppProviders><SystemSettingsPanel /></AppProviders>);
  await screen.findByDisplayValue('1flowbase');
  expect(document.querySelector('.system-settings__logo')).toHaveAttribute('src', '/icon.svg');

  fireEvent.click(screen.getByRole('button', { name: '删除 Logo' }));
  expect(document.querySelector('.system-settings__logo')).not.toBeInTheDocument();
  expect(screen.queryByRole('button', { name: '删除 Logo' })).not.toBeInTheDocument();

  fireEvent.click(screen.getByRole('button', { name: '重 置' }));
  expect(document.querySelector('.system-settings__logo')).toHaveAttribute('src', '/icon.svg');

  fireEvent.click(screen.getByRole('button', { name: '删除 Logo' }));
  fireEvent.click(screen.getByRole('button', { name: '保 存' }));
  await waitFor(() =>
    expect(saveSettings).toHaveBeenCalledWith(
      { ...initial, logo_url: '' },
      'csrf-test'
    )
  );
  await screen.findByText('系统设置已保存');
  expect(document.querySelector('.system-settings__logo')).not.toBeInTheDocument();
  expect(JSON.parse(localStorage.getItem('1flowbase.ui.branding')!)).toMatchObject({
    logo_url: ''
  });
});

test('the exact branding save grant enables a member to save', async () => {
  setOperations(['system.branding.get', 'system.branding.save']);
  render(<AppProviders><SystemSettingsPanel /></AppProviders>);
  await screen.findByDisplayValue('1flowbase');
  fireEvent.change(screen.getByLabelText('系统名称'), { target: { value: 'Member brand' } });
  fireEvent.click(screen.getByRole('button', { name: '保 存' }));
  await waitFor(() => expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ system_name: 'Member brand' }), 'csrf-test'));
});

test('saving system settings preserves commercial white-label fields in public metadata cache', async () => {
  let latestPublicCache: Record<string, unknown> | undefined;
  function CacheSeedAndProbe() {
    const queryClient = useQueryClient();
    return (
      <>
        <button
          onClick={() => {
            queryClient.setQueryData(systemMetadataQueryKey, {
              ...initial,
              page_title: 'Custom Commercial Title',
              hide_help_menu: true,
              hide_powered_by: true,
              login_hero_title: 'Acme AI'
            });
          }}
        >
          Seed commercial
        </button>
        <button
          onClick={() => {
            latestPublicCache = queryClient.getQueryData(systemMetadataQueryKey);
          }}
        >
          Inspect cache
        </button>
      </>
    );
  }
  render(
    <AppProviders>
      <CacheSeedAndProbe />
      <SystemSettingsPanel />
    </AppProviders>
  );
  await screen.findByDisplayValue('1flowbase');
  fireEvent.click(screen.getByText('Seed commercial'));
  fireEvent.change(screen.getByLabelText('系统名称'), {
    target: { value: 'Updated Console Name' }
  });
  fireEvent.click(screen.getByRole('button', { name: '保 存' }));
  await screen.findByText('系统设置已保存');
  fireEvent.click(screen.getByText('Inspect cache'));
  expect(document.title).toBe('Custom Commercial Title');
  expect(JSON.parse(localStorage.getItem('1flowbase.ui.branding')!)).toMatchObject({ system_name: 'Updated Console Name' });
  expect(latestPublicCache).toMatchObject({
    system_name: 'Updated Console Name',
    page_title: 'Custom Commercial Title',
    hide_help_menu: true,
    hide_powered_by: true,
    login_hero_title: 'Acme AI'
  });
});

test('renders seeded branding before the settings response and preserves a dirty draft', async () => {
  let resolve!: (value: typeof initial) => void;
  fetchSettings.mockReturnValue(new Promise(done => { resolve = done; }));
  setSeededPublicSystemMetadata({ ...initial, system_name: 'Cached', logo_url: '/cached.png', hide_login_tagline: true });
  render(<AppProviders><SystemSettingsPanel /></AppProviders>);
  expect(screen.getByLabelText('系统名称')).toHaveValue('Cached');
  expect(document.querySelector('.system-settings__logo')).toHaveAttribute('src', '/cached.png');
  expect(screen.getByRole('switch')).toBeChecked();
  fireEvent.change(screen.getByLabelText('系统名称'), {target: {value: 'Draft'}});
  await act(async () => { resolve(initial); });
  expect(screen.getByLabelText('系统名称')).toHaveValue('Draft');
});
