import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { useAuthStore } from '../../../../../state/auth-store';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { beforeEach, expect, test, vi } from 'vitest';
import { App } from 'antd';
import { ApiClientError } from '@1flowbase/api-client';
import { AppI18nProvider } from '../../../../../app/AppI18nProvider';
import { ExtensionUploadModal } from '../ExtensionUploadModal';

const api = vi.hoisted(() => ({
  uploadSettingsExtension: vi.fn(),
  getSettingsExtensionRiskChallenge: vi.fn()
}));
vi.mock('../../../api/extensions/extensions', () => api);
beforeEach(() => {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf',
    actor: {
      id: 'member',
      account: 'member',
      effective_display_role: 'member',
      current_workspace_id: 'workspace'
    },
    me: null
  });
  seedAccessFixture(['extension_center.install.upload']);
  vi.clearAllMocks();
  api.getSettingsExtensionRiskChallenge.mockReturnValue(null);
});

async function mount() {
  const onClose = vi.fn(),
    refresh = vi.fn().mockResolvedValue(undefined);
  render(
    <AppI18nProvider>
      <App>
        <ExtensionUploadModal
          csrfToken="csrf"
          onClose={onClose}
          onInstalled={refresh}
        />
      </App>
    </AppI18nProvider>
  );
  const input = document.querySelector('input[type=file]') as HTMLInputElement;
  const file = new File(['data'], 'ssh.1flowbasepkg');
  fireEvent.change(input, { target: { files: [file] } });
  await screen.findByText(file.name);
  return { onClose, refresh, file };
}

test('shows bytes/percentage, waits for install response and only then refreshes', async () => {
  let resolve!: (value: unknown) => void;
  api.uploadSettingsExtension.mockImplementation(
    () =>
      new Promise((done) => {
        resolve = done;
      })
  );
  const { file, refresh } = await mount();
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  await waitFor(() => expect(api.uploadSettingsExtension).toHaveBeenCalled());
  const args = api.uploadSettingsExtension.mock.calls[0];
  expect(args.slice(0, 4)).toEqual([file, {}, 'csrf', {}]);
  act(() => args[4]({ loaded: 50, total: 100 }));
  const fileRow = screen.getByRole('row', { name: new RegExp(file.name) });
  const status = within(fileRow).getByRole('status');
  expect(status).toHaveAttribute('aria-live', 'polite');
  expect(status).toHaveTextContent('50%');
  expect(screen.getByText('正在上传文件')).toBeInTheDocument();
  act(() => args[4]({ loaded: 100, total: 100, complete: true }));
  expect(screen.getByText('文件已上传，正在校验和安装')).toBeInTheDocument();
  expect(refresh).not.toHaveBeenCalled();
  expect(screen.getByRole('button', { name: /取\s*消/ })).toBeDisabled();
  await act(async () => resolve({ installation: { id: 'installed' } }));
  await waitFor(() => expect(refresh).toHaveBeenCalledOnce());
  expect(screen.getAllByText('扩展包已安装').length).toBeGreaterThan(0);
});

test('backend risk requires a second explicit action and transmits exact overrides', async () => {
  const challenge = {
    warnings: [
      {
        code: 'signature_missing',
        message: 'Missing signature',
        overridable: true
      }
    ],
    compatibility: null
  };
  api.uploadSettingsExtension
    .mockRejectedValueOnce(new Error('risk'))
    .mockResolvedValueOnce({});
  api.getSettingsExtensionRiskChallenge.mockReturnValue(challenge);
  const { refresh } = await mount();
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  await screen.findByText('该扩展包没有可验证的发布者签名。');
  expect(api.uploadSettingsExtension).toHaveBeenCalledOnce();
  expect(refresh).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: '确认风险并安装' }));
  await waitFor(() => expect(refresh).toHaveBeenCalledOnce());
  expect(api.uploadSettingsExtension.mock.calls[1][3]).toEqual({
    risk_override: {
      reason: 'user_confirmed',
      acknowledged_warnings: ['signature_missing']
    }
  });
});

const compatibility = {
  reason: 'below_minimum_host_version',
  current_host_version: '0.6.9',
  minimum_host_version: '0.7.0'
};

test.each([true, undefined])(
  'host warning with overridable=%s retains explicit confirmation',
  async (overridable) => {
    api.uploadSettingsExtension
      .mockRejectedValueOnce(new Error('risk'))
      .mockResolvedValueOnce({});
    api.getSettingsExtensionRiskChallenge.mockReturnValue({
      warnings: [
        {
          code: compatibility.reason,
          message: 'Version warning',
          ...(overridable === undefined ? {} : { overridable })
        }
      ],
      compatibility
    });
    const { refresh } = await mount();
    fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
    const confirm = await screen.findByRole('button', {
      name: '确认风险并安装'
    });
    await waitFor(() => expect(confirm).toBeEnabled());
    expect(api.uploadSettingsExtension).toHaveBeenCalledOnce();
    fireEvent.click(confirm);
    await waitFor(() => expect(refresh).toHaveBeenCalledOnce());
    expect(
      api.uploadSettingsExtension.mock.calls[1][3].compatibility_override
    ).toEqual({
      reason: compatibility.reason,
      acknowledged_current_host_version: '0.6.9',
      acknowledged_minimum_host_version: '0.7.0'
    });
  }
);

test.each(['challenge', 'conflict'])(
  'host upgrade required by %s is not confirmable or retryable',
  async (source) => {
    if (source === 'challenge') {
      api.getSettingsExtensionRiskChallenge.mockReturnValue({
        warnings: [
          { code: 'signature_missing', overridable: true },
          {
            code: compatibility.reason,
            message: 'Version warning',
            overridable: false
          }
        ],
        compatibility
      });
      api.uploadSettingsExtension.mockRejectedValueOnce(new Error('risk'));
    } else {
      api.uploadSettingsExtension.mockRejectedValueOnce(
        new ApiClientError({
          status: 409,
          code: 'plugin_host_version_below_minimum',
          message:
            'This plugin requires 1flowbase 0.7.0 or later (current: 0.6.9).'
        })
      );
    }
    const { refresh } = await mount();
    fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
    const status = within(
      screen.getByRole('row', { name: /ssh\.1flowbasepkg/ })
    ).getByRole('status');
    await waitFor(() => expect(status).toHaveTextContent('需升级 1flowbase'));
    expect(status).toHaveTextContent('0.7.0');
    expect(status).toHaveTextContent('0.6.9');
    expect(screen.queryByRole('button', { name: '确认风险并安装' })).not.toBeInTheDocument();
    expect(await screen.findByRole('button', { name: '开始上传' })).toBeDisabled();
    expect(api.uploadSettingsExtension).toHaveBeenCalledOnce();
    expect(refresh).not.toHaveBeenCalled();
  }
);

test('non-overridable warning blocks retries and cancelling does not upload again', async () => {
  api.uploadSettingsExtension.mockRejectedValue(new Error('risk'));
  api.getSettingsExtensionRiskChallenge.mockReturnValue({
    warnings: [
      {
        code: 'signature_invalid',
        message: 'Invalid signature',
        overridable: false
      }
    ],
    compatibility: null
  });
  const { onClose } = await mount();
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  await screen.findByText('Invalid signature');
  expect(screen.getByRole('button', { name: '确认风险并安装' })).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: /取\s*消/ }));
  expect(onClose).toHaveBeenCalledOnce();
  expect(api.uploadSettingsExtension).toHaveBeenCalledOnce();
});

test('failure permits explicit retry without reporting success', async () => {
  api.uploadSettingsExtension
    .mockRejectedValueOnce(new Error('Disconnected'))
    .mockResolvedValueOnce({});
  const { refresh } = await mount();
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  await screen.findByText('上传或安装失败');
  // Installation may have committed before disconnect; refresh is not success.
  expect(refresh).toHaveBeenCalledOnce();
  expect(screen.queryByText('扩展包已安装')).not.toBeInTheDocument();
  // Ant Design's loading indicator exits after the failure status is rendered.
  const retry = await screen.findByRole('button', { name: '开始上传' });
  await waitFor(() => expect(retry).toBeEnabled());
  fireEvent.click(retry);
  await screen.findAllByText('扩展包已安装');
  expect(refresh).toHaveBeenCalledTimes(2);
});

test('uploads the file list sequentially and never reuploads successful rows', async () => {
  let firstDone!: (value: unknown) => void;
  api.uploadSettingsExtension
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          firstDone = resolve;
        })
    )
    .mockResolvedValue({});
  const { refresh } = await mount();
  const second = new File(['second'], 'second.1flowbasepkg');
  fireEvent.change(document.querySelector('input[type=file]')!, {
    target: { files: [second] }
  });
  await screen.findByText(second.name);
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  await waitFor(() =>
    expect(api.uploadSettingsExtension).toHaveBeenCalledOnce()
  );
  expect(screen.getByRole('button', { name: '清空列表' })).toBeDisabled();
  expect(
    screen
      .getAllByRole('button', { name: /移\s*除/ })
      .every((button) => (button as HTMLButtonElement).disabled)
  ).toBe(true);
  await act(async () => firstDone({}));
  await waitFor(() => expect(refresh).toHaveBeenCalledOnce());
  expect(
    api.uploadSettingsExtension.mock.calls.map((args) => args[0].name)
  ).toEqual(['ssh.1flowbasepkg', 'second.1flowbasepkg']);
  const third = new File(['third'], 'third.1flowbasepkg');
  fireEvent.change(document.querySelector('input[type=file]')!, {
    target: { files: [third] }
  });
  await screen.findByText(third.name);
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  await waitFor(() => expect(refresh).toHaveBeenCalledTimes(2));
  expect(
    api.uploadSettingsExtension.mock.calls.map((args) => args[0].name)
  ).toEqual(['ssh.1flowbasepkg', 'second.1flowbasepkg', 'third.1flowbasepkg']);
});

test('keeps the backend installation failure reason visible', async () => {
  api.uploadSettingsExtension.mockRejectedValue(
    new ApiClientError({
      status: 400,
      code: 'plugin_runtime_target_mismatch',
      message:
        'plugin runtime target linux-arm64 is incompatible with host linux-amd64'
    })
  );
  const { refresh } = await mount();
  fireEvent.click(screen.getByRole('button', { name: '开始上传' }));
  expect(
    await screen.findByText(
      'plugin runtime target linux-arm64 is incompatible with host linux-amd64'
    )
  ).toBeInTheDocument();
  expect(refresh).toHaveBeenCalledOnce();
  expect(screen.queryByText('扩展包已安装')).not.toBeInTheDocument();
});
