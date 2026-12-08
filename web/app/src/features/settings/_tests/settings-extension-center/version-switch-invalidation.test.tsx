import { notifyManager } from '@tanstack/react-query';
import { act, screen, waitFor, within } from '@testing-library/react';
import { Modal } from 'antd';
import { expect, test, vi } from 'vitest';
import {
  click,
  extensionsApi,
  installedEntry,
  renderSection,
  setupExtensionCenterFixture
} from './fixture';

setupExtensionCenterFixture();

test('confirming a version switch invalidates previously cached instance and tool pages', async () => {
  extensionsApi.switchSettingsPluginFamilyVersion.mockResolvedValue(
    installedEntry
  );
  const mcpManagementApi = await vi.importActual<
    typeof import('../../api/mcp-management')
  >('../../api/mcp-management');
  const pages = [
    mcpManagementApi.settingsMcpInstancesQueryKey,
    mcpManagementApi.settingsMcpToolsQueryKey
  ].map((key) => [...key, 'page', { page: 2, page_size: 20 }]);
  const { queryClient } = await renderSection();
  const unrelated = ['settings', 'unrelated', 'page'];
  queryClient.setQueryData(unrelated, []);
  for (const page of pages) queryClient.setQueryData(page, []);
  const row = await screen.findByRole('article', { name: /openai/ });
  await click(within(row).getByRole('button', { name: '查看' }));
  const modal = await screen.findByRole('dialog');
  await click(within(modal).getByRole('tab', { name: /安装历史/ }));
  const previous = within(modal).getByText('0.9.0').closest('li');
  expect(previous).not.toBeNull();
  await click(within(previous!).getByRole('button', { name: '切换' }));
  for (const page of pages)
    expect(queryClient.getQueryState(page)?.isInvalidated).toBe(false);
  expect(
    extensionsApi.switchSettingsPluginFamilyVersion
  ).not.toHaveBeenCalled();
  await act(async () => {
    await vi.mocked(Modal.confirm).mock.calls.at(-1)?.[0].onOk?.();
    // mutateAsync awaits refetches, but observer notifications are scheduled separately.
    await new Promise<void>((resolve) => notifyManager.schedule(resolve));
  });
  expect(extensionsApi.switchSettingsPluginFamilyVersion).toHaveBeenCalledWith(
    'openai',
    'extension-installation-0',
    'csrf-123'
  );
  await waitFor(() => {
    for (const page of pages)
      expect(queryClient.getQueryState(page)?.isInvalidated).toBe(true);
  });
  expect(await screen.findByText('扩展操作已完成')).toBeVisible();
  expect(queryClient.getQueryState(unrelated)?.isInvalidated).toBe(false);
});
