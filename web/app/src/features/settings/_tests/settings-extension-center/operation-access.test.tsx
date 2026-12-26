import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { screen, within } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import { useAuthStore } from '../../../../state/auth-store';
import { setupExtensionCenterFixture, extensionsApi, installableCatalogEntry, renderSection, click } from './fixture';

function grant(permissions: string[]) {
  const state = useAuthStore.getState();
  useAuthStore.setState({ actor: { ...state.actor!, effective_display_role: 'readonly.audit.20261102' }, me: { ...state.me!, effective_display_role: 'readonly.audit.20261102', policy_fingerprint: 'fixture-policy' } });
  seedAccessFixture(permissions);
}

describe('Extension center exact operations', () => {
  setupExtensionCenterFixture();

  test('readonly can inspect installed metadata without activation, upload or update requests', async () => {
    grant(['extension_center.installed.view', 'extension_center.catalog.view', 'extension_center.catalog.detail']);
    await renderSection();
    expect(screen.getByRole('button', { name: '上传插件' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '检查更新' })).toBeDisabled();
    const activation = await screen.findByRole('switch');
    expect(activation).toBeDisabled();
    await click(screen.getByRole('button', { name: /查\s*看/ }));
    const modal = await screen.findByRole('dialog');
    expect(within(modal).getByRole('switch')).toBeDisabled();
    await click(within(modal).getByRole('tab', { name: /安装历史/ }));
    const previous = within(modal).getByText('0.9.0').closest('li')!;
    expect(within(previous).getByRole('button', { name: '切换' })).toBeDisabled();
    expect(within(previous).getByRole('button', { name: '删除' })).toBeDisabled();
    await click(within(previous).getByRole('button', { name: '查看' }));
    expect(await screen.findByText('sha256:previous')).toBeInTheDocument();
    expect(extensionsApi.checkSettingsExtensionUpdates).not.toHaveBeenCalled();
    expect(extensionsApi.installSettingsExtension).not.toHaveBeenCalled();
  });

  test.each([
    ['plugins.families.switch', true],
    ['model_provider_plugins.families.switch', false]
  ] as const)('version switch checks the actual route grant: %s', async (operation, allowed) => {
    grant(['extension_center.installed.view', operation]);
    await renderSection();
    await click(await screen.findByRole('button', { name: /查\s*看/ }));
    const detail = await screen.findByRole('dialog');
    await click(within(detail).getByRole('tab', { name: /安装历史/ }));
    const previous = within(detail).getByText('0.9.0').closest('li')!;
    const button = within(previous).getByRole('button', { name: '切换' });
    if (allowed) expect(button).toBeEnabled();
    else expect(button).toBeDisabled();
  });

  test('one install grant leaves upload and update-check disabled', async () => {
    // Catalog inspection is a read prerequisite; install is the only write grant.
    grant(['extension_center.installed.view', 'extension_center.catalog.view', 'extension_center.catalog.detail', 'extension_center.install']);
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({ category: 'runtime-extensions', limit: 20, next_cursor: null, total_entries: 1, entries: [installableCatalogEntry] });
    await renderSection('runtime-extensions');
    expect(await screen.findByRole('button', { name: /^安\s*装$/ })).toBeEnabled();
    expect(screen.getByRole('button', { name: '上传插件' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '检查更新' })).toBeDisabled();
    await click(screen.getByRole('button', { name: '上传插件' }));
    await click(screen.getByRole('button', { name: '检查更新' }));
    expect(extensionsApi.uploadSettingsExtension).not.toHaveBeenCalled();
    expect(extensionsApi.checkSettingsExtensionUpdates).not.toHaveBeenCalled();
  });
});
