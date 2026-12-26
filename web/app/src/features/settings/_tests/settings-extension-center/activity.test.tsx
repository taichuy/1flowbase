import { screen, within, waitFor } from '@testing-library/react';
import { test, expect } from 'vitest';
import {
  click,
  deferred,
  extensionsApi,
  installedEntry,
  renderSection,
  setupExtensionCenterFixture
} from './fixture';

setupExtensionCenterFixture();

test('a restored switch blocks the whole family and reconciles when the task ends', async () => {
  extensionsApi.fetchSettingsActiveTasks.mockResolvedValueOnce({
    [installedEntry.catalog_id]: 'switch_version'
  });
  const { queryClient } = await renderSection();
  const row = await screen.findByRole('article', { name: /openai/ });
  expect(await within(row).findByText('正在切换版本…')).toBeInTheDocument();
  expect(within(row).getByRole('switch')).toBeDisabled();
  expect(within(row).getByRole('button', { name: '卸载' })).toBeDisabled();
  await queryClient.invalidateQueries({
    queryKey: ['settings', 'extension-center', 'active-tasks']
  });
  await waitFor(() => expect(within(row).getByRole('switch')).toBeEnabled());
  expect(
    extensionsApi.fetchSettingsInstalledExtensions.mock.calls.length
  ).toBeGreaterThan(1);
});

test('independent activations retain both indicators and prevent conflicting history changes', async () => {
  const a = deferred<unknown>();
  const b = deferred<unknown>();
  const other = {
    ...installedEntry,
    id: 'b',
    artifact_id: 'other',
    catalog_id: 'runtime-extensions:taichuy/other',
    installed_versions: []
  };
  extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValue({
    entries: [installedEntry, other],
    total_entries: 2,
    next_cursor: null
  });
  extensionsApi.disableSettingsInstalledExtension
    .mockReturnValueOnce(a.promise)
    .mockReturnValueOnce(b.promise);
  await renderSection();
  const first = await screen.findByRole('article', { name: /openai/ });
  const second = screen.getByRole('article', { name: /other/ });
  await click(within(first).getByRole('switch'));
  await click(within(second).getByRole('switch'));
  expect(await screen.findAllByText('正在停用…')).toHaveLength(2);
  await click(within(first).getByRole('button', { name: '查看' }));
  const detail = await screen.findByRole('dialog');
  expect(within(detail).getByRole('switch')).toBeDisabled();
  await click(within(detail).getByRole('tab', { name: /安装历史/ }));
  const previous = within(detail).getByText('0.9.0').closest('li')!;
  expect(within(previous).getByRole('button', { name: '切换' })).toBeDisabled();
  expect(within(previous).getByRole('button', { name: '删除' })).toBeDisabled();
  await b.resolve({ status: 'succeeded' });
  await waitFor(() => expect(within(second).getByRole('switch')).toBeEnabled());
  expect(within(first).getByRole('switch')).toBeDisabled();
  await a.resolve({ status: 'succeeded' });
});

test('lost waiter rechecks server state instead of declaring failure or replaying a write', async () => {
  extensionsApi.disableSettingsInstalledExtension.mockRejectedValueOnce(
    new TypeError('Failed to fetch')
  );
  await renderSection();
  extensionsApi.fetchSettingsActiveTasks.mockResolvedValue({
    [installedEntry.catalog_id]: 'disable'
  });
  await click(await screen.findByRole('switch'));
  expect(
    await screen.findByText('连接中断，正在核对插件状态')
  ).toBeInTheDocument();
  await waitFor(() =>
    expect(
      extensionsApi.fetchSettingsInstalledExtensions.mock.calls.length
    ).toBeGreaterThan(1)
  );
  expect(screen.getByRole('switch')).toBeDisabled();
  expect(extensionsApi.disableSettingsInstalledExtension).toHaveBeenCalledTimes(
    1
  );
});

test('reload shows the recovered task before a slow installed inventory arrives', async () => {
  const inventory = deferred<unknown>();
  extensionsApi.fetchSettingsInstalledExtensions.mockReturnValueOnce(
    inventory.promise
  );
  extensionsApi.fetchSettingsActiveTasks.mockResolvedValue({
    [installedEntry.catalog_id]: 'switch_version'
  });
  await renderSection();
  expect(await screen.findByText('正在切换版本…')).toBeVisible();
  expect(screen.queryByText('thinking')).not.toBeInTheDocument();
  await inventory.resolve({
    entries: [installedEntry],
    total_entries: 1,
    next_cursor: null
  });
  expect(await screen.findByRole('switch')).toBeDisabled();
});

test('a pre-switch inventory response cannot overwrite the version after the task ends', async () => {
  const stale = deferred<unknown>();
  extensionsApi.fetchSettingsInstalledExtensions
    .mockReturnValueOnce(stale.promise)
    .mockResolvedValue({
      entries: [{ ...installedEntry, version: '2.0.0' }],
      total_entries: 1,
      next_cursor: null
    });
  extensionsApi.fetchSettingsActiveTasks.mockResolvedValueOnce({
    [installedEntry.catalog_id]: 'switch_version'
  });
  const { queryClient } = await renderSection();
  expect(await screen.findByText('正在切换版本…')).toBeVisible();
  await queryClient.invalidateQueries({
    queryKey: ['settings', 'extension-center', 'active-tasks']
  });
  await waitFor(() =>
    expect(
      extensionsApi.fetchSettingsInstalledExtensions
    ).toHaveBeenCalledTimes(2)
  );
  await stale.resolve({
    entries: [installedEntry],
    total_entries: 1,
    next_cursor: null
  });
  expect(await screen.findByText('v2.0.0')).toBeVisible();
  expect(screen.queryByText('v1.0.0')).not.toBeInTheDocument();
});

test('uninstall locks the family immediately, before the next inventory read', async () => {
  const pending = deferred<unknown>();
  extensionsApi.deleteSettingsInstalledExtension.mockReturnValueOnce(
    pending.promise
  );
  await renderSection();
  const row = await screen.findByRole('article', { name: /openai/ });
  await click(within(row).getByRole('button', { name: '卸载' }));
  expect(await within(row).findByText('正在卸载…')).toBeVisible();
  expect(within(row).getByRole('switch')).toBeDisabled();
  await pending.resolve(undefined);
});
