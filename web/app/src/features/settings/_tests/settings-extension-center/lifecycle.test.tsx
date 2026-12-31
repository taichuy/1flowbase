import {
  setupExtensionCenterFixture,
  extensionsApi,
  i18nCatalogApi,
  installedEntry,
  catalogEntry,
  installableCatalogEntry,
  renderSection,
  deferred,
  renderSettled,
  click
} from './fixture';
import { act, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, test, vi } from 'vitest';
import { Modal } from 'antd';
import type { ReactNode } from 'react';
import { shellSurfacesQueryKey } from '../../../../shared/api/shell-surfaces';
import { ApiClientError } from '@1flowbase/api-client';

describe('SettingsExtensionCenterSection', () => {
  setupExtensionCenterFixture();

  test.each([
    ['process_hardened', '节点进程加固'],
    ['portable_env_only', '节点仅环境隔离'],
    [null, null]
  ] as const)(
    'shows the observed worker launch mode %s separately from runtime status',
    async (mode, label) => {
      extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValueOnce({
        limit: 20,
        total_entries: 1,
        next_cursor: null,
        entries: [
          { ...installedEntry, runtime_status: 'active', os_isolation_mode: mode }
        ]
      });
      await renderSection();
      const row = await screen.findByRole('article', { name: /openai/ });
      expect(within(row).getByTestId('plugin-runtime-status')).toHaveAttribute(
        'data-runtime-status',
        'active'
      );
      if (label) {
        expect(within(row).getByText(label)).toBeVisible();
        await click(within(row).getByRole('button', { name: '查看' }));
        const dialog = await screen.findByRole('dialog');
        await waitFor(() =>
          expect(within(dialog).getByText(label)).toBeVisible()
        );
      } else {
        expect(within(row).queryByText(/节点进程加固|节点仅环境隔离/)).not.toBeInTheDocument();
      }
    }
  );

  test('publisher_cutover shows the dedicated artifact download failure message', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'runtime-extensions',
      catalog_page: 'page-1',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:page-1',
      catalog_page_locator: 'runtime-extensions/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 1,
      entries: [installableCatalogEntry]
    });
    extensionsApi.installSettingsExtension.mockRejectedValue(
      new ApiClientError({
        status: 502,
        code: 'extension_artifact_not_published',
        message: 'release asset was not found'
      })
    );
    await renderSection('runtime-extensions');
    const row = await screen.findByRole(
      'article',
      { name: /OpenAI Provider/ },
      { timeout: 5000 }
    );

    await click(within(row).getByRole('button', { name: '安装' }));

    expect(
      await screen.findByText('发布方尚未完成该版本发布，请稍后重试')
    ).toBeInTheDocument();
  });

  test('publisher_cutover keeps the generic message for unknown mutation errors', async () => {
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'runtime-extensions',
      catalog_page: 'page-1',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:page-1',
      catalog_page_locator: 'runtime-extensions/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 1,
      entries: [installableCatalogEntry]
    });
    extensionsApi.installSettingsExtension.mockRejectedValue(
      new Error('unknown failure')
    );
    await renderSection('runtime-extensions');
    const row = await screen.findByRole(
      'article',
      { name: /OpenAI Provider/ },
      { timeout: 5000 }
    );

    await click(within(row).getByRole('button', { name: '安装' }));

    expect(await screen.findByText('扩展操作失败')).toBeInTheDocument();
  });

  test('Root-AC-003 manages executable plugin activation from the installed card store', async () => {
    const { queryClient } = await renderSection('installed');
    const surfaceKey = [...shellSurfacesQueryKey, 'fixture-scope'];
    queryClient.setQueryData(surfaceKey, { items: [] });

    const row = await screen.findByRole('article', { name: /openai/ });
    const activation = within(row).getByRole('switch', {
      name: 'openai 启用'
    });
    expect(activation).toBeChecked();

    await click(activation);
    await waitFor(() => {
      expect(
        extensionsApi.disableSettingsInstalledExtension
      ).toHaveBeenCalledWith('extension-installation-1', 'csrf-123');
    });
    await waitFor(() =>
      expect(queryClient.getQueryState(surfaceKey)?.isInvalidated).toBe(true)
    );
  });

  test('AC-001 supports detail modal activation switch, single-version history delete, version detail sub-modal, and family uninstall', async () => {
    await renderSection();

    const row = await screen.findByRole('article', { name: /openai/ });
    await click(within(row).getByRole('button', { name: '卸载' }));
    await waitFor(() => {
      expect(
        extensionsApi.deleteSettingsInstalledExtension
      ).toHaveBeenCalledWith('extension-installation-1', 'csrf-123');
    });

    await click(within(row).getByRole('button', { name: '查看' }));
    const modal = await screen.findByRole('dialog');
    expect(
      within(modal).getByRole('tab', { name: '插件详情' })
    ).toBeInTheDocument();
    expect(
      within(modal).getByRole('tab', { name: /安装历史/ })
    ).toBeInTheDocument();

    const modalSwitch = within(modal).getByRole('switch');
    expect(modalSwitch).toBeChecked();
    await click(modalSwitch);
    await waitFor(() => {
      expect(
        extensionsApi.disableSettingsInstalledExtension
      ).toHaveBeenCalledWith('extension-installation-1', 'csrf-123');
    });

    await click(within(modal).getByRole('tab', { name: /安装历史/ }));
    const historyList = within(modal).getByRole('list', { name: '已安装版本' });
    const activeRow = within(historyList).getByText('1.0.0').closest('li')!;
    const oldRow = within(historyList).getByText('0.9.0').closest('li')!;
    expect(within(activeRow).getByRole('button', { name: '删除' })).toBeDisabled();
    expect(within(oldRow).getByRole('button', { name: '删除' })).toBeEnabled();

    await click(within(oldRow).getByRole('button', { name: '查看' }));
    const dialogs = await screen.findAllByRole('dialog');
    const detailSubModal = dialogs.at(-1)!;
    expect(
      within(detailSubModal).getByText('/api/plugins/openai/0.9.0')
    ).toBeInTheDocument();
    expect(
      within(detailSubModal).getByText('sha256:previous')
    ).toBeInTheDocument();
    await click(
      within(detailSubModal).getByRole('button', { name: /关闭|Close/i })
    );

    await click(within(oldRow).getByRole('button', { name: '删除' }));
    const confirm = vi.mocked(Modal.confirm).mock.calls.at(-1)?.[0];
    await act(async () => {
      await confirm?.onOk?.();
    });
    expect(
      extensionsApi.deleteSettingsInstalledExtensionVersion
    ).toHaveBeenCalledWith('extension-installation-0', 'csrf-123');
    expect(modal).toBeInTheDocument();
  });

  test('switches an installed runtime version from the install history tab', async () => {
    extensionsApi.switchSettingsPluginFamilyVersion.mockResolvedValue({status: 'succeeded'});
    await renderSection();
    const row = await screen.findByRole('article', { name: /openai/ });
    await click(within(row).getByRole('button', { name: '查看' }));
    const modal = await screen.findByRole('dialog');
    await click(within(modal).getByRole('tab', { name: /安装历史/ }));
    const buttons = within(modal).getAllByRole('button', {
      name: '切换'
    });
    expect(buttons[0]).toBeDisabled();
    await click(buttons[1]);
    await act(async () => {
      await vi.mocked(Modal.confirm).mock.calls.at(-1)?.[0].onOk?.();
    });
    await waitFor(() =>
      expect(
        extensionsApi.switchSettingsPluginFamilyVersion
      ).toHaveBeenCalledWith('openai', 'extension-installation-0', 'csrf-123')
    );
  });

  test('routes disabled managed version switching through the backend family switch contract', async () => {
    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValue({
      limit: 20,
      total_entries: 1,
      next_cursor: null,
      entries: [
        {
          ...installedEntry,
          contract_version: '1flowbase.extension-bus/v1',
          desired_state: 'disabled'
        }
      ]
    });
    await renderSection();
    const row = await screen.findByRole('article', { name: /openai/ });
    await click(within(row).getByRole('button', { name: '查看' }));
    const modal = await screen.findByRole('dialog');
    await click(within(modal).getByRole('tab', { name: /安装历史/ }));
    await click(within(modal).getAllByRole('button', { name: '切换' })[1]);
    await act(async () => {
      await vi.mocked(Modal.confirm).mock.calls.at(-1)?.[0].onOk?.();
    });
    await waitFor(() =>
      expect(
        extensionsApi.switchSettingsPluginFamilyVersion
      ).toHaveBeenCalledWith('openai', 'extension-installation-0', 'csrf-123')
    );
    expect(
      extensionsApi.enableSettingsInstalledExtension
    ).not.toHaveBeenCalled();
  });

  test('shows backend activation errors instead of a generic failure', async () => {
    extensionsApi.disableSettingsInstalledExtension.mockRejectedValueOnce(
      new ApiClientError({
        status: 409,
        code: 'managed_conflict',
        message: 'Plugin has in-progress operations'
      })
    );
    await renderSection();
    const row = await screen.findByRole('article', { name: /openai/ });
    await click(within(row).getByRole('switch'));
    expect(
      await screen.findByText('Plugin has in-progress operations')
    ).toBeInTheDocument();
  });

  test('AC-001 exposes direct uninstall for a capability plugin', async () => {
    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValueOnce({
      limit: 20,
      total_entries: 1,
      next_cursor: null,
      entries: [
        {
          ...installedEntry,
          id: 'capability-installation-1',
          category: 'capability-plugins',
          catalog_id: 'capability-plugins:taichuy/openai',
          application_action: 'none',
          application_status: 'not_required'
        }
      ]
    });
    extensionsApi.fetchSettingsExtensionCatalog.mockRejectedValueOnce(
      new Error('catalog unavailable')
    );
    await renderSection('capability-plugins');

    const row = await screen.findByRole('article', { name: /openai/ });
    await click(within(row).getByRole('button', { name: '卸载' }));
    await waitFor(() => {
      expect(
        extensionsApi.deleteSettingsInstalledExtension
      ).toHaveBeenCalledWith('capability-installation-1', 'csrf-123');
    });
  });

  test('AC-1785 projects a missing runtime artifact as uninstalled and reinstalls through the install path', async () => {
    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValueOnce({
      limit: 20,
      total_entries: 1,
      next_cursor: null,
      entries: [
        {
          ...installedEntry,
          status: 'uninstalled',
          availability_status: 'artifact_missing'
        }
      ]
    });
    extensionsApi.fetchSettingsExtensionCatalogEntry.mockResolvedValueOnce({
      ...catalogEntry,
      installation_status: 'uninstalled'
    });
    await renderSection();

    const row = await screen.findByRole('article', { name: /openai/ });
    expect(within(row).getByText('已卸载')).toBeInTheDocument();
    expect(
      within(row).queryByRole('button', { name: '卸载' })
    ).not.toBeInTheDocument();
    expect(
      within(row).queryByRole('button', { name: '同步最新版本' })
    ).not.toBeInTheDocument();

    await click(screen.getByRole('button', { name: '检查更新' }));
    expect(extensionsApi.checkSettingsExtensionUpdates).not.toHaveBeenCalled();

    await click(within(row).getByRole('button', { name: '重新安装' }));
    await waitFor(() => {
      expect(
        extensionsApi.fetchSettingsExtensionCatalogEntry
      ).toHaveBeenCalledWith(
        'runtime-extensions',
        'runtime-extensions:taichuy/openai'
      );
      expect(extensionsApi.installSettingsExtension).toHaveBeenCalledWith(
        expect.objectContaining({ id: 'runtime-extensions:taichuy/openai' }),
        'csrf-123',
        {},
        false
      );
    });
  });

  test('D4-AC-013 keeps single-version deletion and version detail sub-modal for non-runtime extension categories', async () => {
    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValueOnce({
      limit: 20,
      total_entries: 1,
      next_cursor: null,
      entries: [
        {
          ...installedEntry,
          category: 'agent-flow',
          catalog_id: 'agent-flow:taichuy/openai',
          source_kind: 'mirror_registry',
          trust_level: 'future_trust',
          application_action: 'import_agent_flow',
          application_status: 'not_applied'
        }
      ]
    });
    await renderSection();

    const openaiRows = await screen.findAllByRole('article', {
      name: /openai/
    });
    expect(openaiRows).toHaveLength(1);
    await click(within(openaiRows[0]).getByRole('button', { name: '查看' }));
    const modal = await screen.findByRole('dialog');
    expect(within(openaiRows[0]).getByText('镜像')).toBeInTheDocument();
    expect(within(modal).getByText('镜像')).toBeInTheDocument();
    expect(within(modal).getByText('future_trust')).toBeInTheDocument();
    expect(within(modal).queryByRole('switch')).not.toBeInTheDocument();

    await click(within(modal).getByRole('tab', { name: /安装历史/ }));
    expect(within(modal).getByText('0.9.0')).toBeInTheDocument();
    const oldRow = within(modal).getByText('0.9.0').closest('li')!;
    await click(within(oldRow).getByRole('button', { name: '查看' }));
    const subModal = (await screen.findAllByRole('dialog')).at(-1)!;
    expect(within(subModal).getByText('缺少签名')).toBeInTheDocument();
    expect(
      within(subModal).getByText('/api/plugins/openai/0.9.0')
    ).toBeInTheDocument();
    await click(within(subModal).getByRole('button', { name: /关闭|Close/i }));

    const deleteButtons = within(modal).getAllByRole('button', {
      name: '删除'
    });
    expect(deleteButtons[0]).toBeDisabled();
    expect(deleteButtons[1]).toBeEnabled();
    await click(deleteButtons[1]);
    const confirm = vi.mocked(Modal.confirm).mock.calls.at(-1)?.[0];
    await act(async () => {
      await confirm?.onOk?.();
    });
    expect(
      extensionsApi.deleteSettingsInstalledExtensionVersion
    ).toHaveBeenCalledWith('extension-installation-0', 'csrf-123');
  });

  test('Root-AC-004 resolves and performs an installed-row update instead of switching tabs', async () => {
    await renderSection();
    const row = await screen.findByRole('article', { name: /openai/ });
    await click(screen.getByRole('button', { name: '检查更新' }));
    await waitFor(() =>
      expect(
        within(row).getByRole('button', { name: '同步最新版本' })
      ).toBeEnabled()
    );
    await click(within(row).getByRole('button', { name: '同步最新版本' }));

    await waitFor(() => {
      expect(
        extensionsApi.fetchSettingsExtensionCatalogEntry
      ).toHaveBeenCalledWith(
        'runtime-extensions',
        'runtime-extensions:taichuy/openai'
      );
    });
    await waitFor(() => {
      expect(extensionsApi.installSettingsExtension).toHaveBeenCalledWith(
        catalogEntry,
        'csrf-123',
        {},
        true
      );
    });
  });

  test('AC-I18N-UPDATE offers cancel, install-only, and install-and-activate', async () => {
    const i18nCatalogEntry = {
      ...catalogEntry,
      category: 'i18n' as const,
      id: 'i18n:taichuy/platform',
      name: 'Platform translations',
      artifact: 'platform',
      version: '2.0.4',
      current_version: '2.0.1',
      installation_status: 'installed' as const
    };
    const i18nInstallation = {
      ...installedEntry,
      id: 'i18n-installation-2.0.4',
      category: 'i18n' as const,
      catalog_id: 'i18n:taichuy/platform',
      artifact_id: 'platform',
      version: '2.0.4',
      application_action: 'activate_i18n' as const,
      application_status: 'not_applied' as const
    };
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'i18n',
      catalog_page: 'page-i18n',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:i18n',
      catalog_page_locator: 'i18n/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 1,
      entries: [i18nCatalogEntry]
    });
    extensionsApi.checkSettingsExtensionUpdates.mockResolvedValue({
      category: 'i18n',
      items: [
        {
          catalog_id: 'i18n:taichuy/platform',
          current_version: '2.0.1',
          latest_version: '2.0.4',
          status: 'update_available'
        }
      ]
    });
    extensionsApi.installSettingsExtension.mockResolvedValue({
      installation: i18nInstallation,
      local_artifact_was_present: false,
      node_plugin_installation_id: null,
      application_action: 'activate_i18n',
      application_status: 'not_applied'
    });
    i18nCatalogApi.previewSettingsInstalledI18nCatalog.mockResolvedValue({
      extension_installation_id: 'i18n-installation-2.0.4',
      application_status: 'not_applied',
      active_catalog_version: '2.0.1',
      installed_catalog_version: '2.0.4',
      revision: 7,
      integrity_warnings: [],
      required_integrity_override: null
    });
    i18nCatalogApi.activateSettingsInstalledI18nCatalog.mockRejectedValue(
      new Error('activation conflict')
    );

    await renderSection('i18n');
    const row = await screen.findByRole(
      'article',
      { name: /Platform translations/ },
      { timeout: 5000 }
    );
    await click(within(row).getByRole('button', { name: '更新' }));

    const dialog = (await screen.findByText('更新多语言目录')).closest(
      '[role="dialog"]'
    ) as HTMLElement;
    expect(
      within(dialog).getByRole('button', { name: /取\s*消/ })
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole('button', { name: '仅安装新版本' })
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole('button', { name: '安装并激活' })
    ).toBeInTheDocument();

    await click(
      within(dialog).getByRole('button', { name: '仅安装新版本' })
    );
    await waitFor(() => {
      expect(extensionsApi.installSettingsExtension).toHaveBeenCalledWith(
        i18nCatalogEntry,
        'csrf-123',
        {},
        true
      );
    });
    expect(screen.queryByText('激活多语言目录')).not.toBeInTheDocument();

    const refreshedRow = await screen.findByRole('article', {
      name: /Platform translations/
    });
    await click(within(refreshedRow).getByRole('button', { name: '更新' }));
    const activateDialog = (await screen.findByText('更新多语言目录')).closest(
      '[role="dialog"]'
    ) as HTMLElement;
    await click(
      within(activateDialog).getByRole('button', { name: '安装并激活' })
    );
    await waitFor(() => {
      expect(
        i18nCatalogApi.activateSettingsInstalledI18nCatalog
      ).toHaveBeenCalledWith(
        'i18n-installation-2.0.4',
        { expected_revision: 7 },
        'csrf-123'
      );
    });
    expect(
      await screen.findByText('新版本已安装，但激活失败；当前激活版本未改变')
    ).toBeInTheDocument();
  });

  test('AC-002 keeps the installed target row loading for the complete update request', async () => {
    const secondInstalledEntry = {
      ...installedEntry,
      id: 'extension-installation-2',
      catalog_id: 'runtime-extensions:taichuy/anthropic',
      artifact_id: 'anthropic',
      installed_versions: []
    };
    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValue({
      limit: 20,
      total_entries: 2,
      next_cursor: null,
      entries: [installedEntry, secondInstalledEntry]
    });
    const updateResult = {
      installation: installedEntry,
      local_artifact_was_present: true,
      node_plugin_installation_id: 'plugin-installation-1',
      application_action: 'configure_model_provider' as const,
      application_status: 'available' as const
    };
    const pendingUpdate = deferred<typeof updateResult>();
    extensionsApi.installSettingsExtension.mockReturnValue(
      pendingUpdate.promise
    );
    extensionsApi.checkSettingsExtensionUpdates.mockResolvedValue({
      category: 'runtime-extensions',
      items: [
        {
          catalog_id: installedEntry.catalog_id,
          current_version: '1.0.0',
          latest_version: '1.1.0',
          status: 'update_available'
        },
        {
          catalog_id: secondInstalledEntry.catalog_id,
          current_version: '1.0.0',
          latest_version: '1.1.0',
          status: 'update_available'
        }
      ]
    });

    await renderSection();
    const targetRow = await screen.findByRole('article', { name: /openai/ });
    const otherRow = await screen.findByRole('article', { name: /anthropic/ });
    await click(screen.getByRole('button', { name: '检查更新' }));

    const targetButton = await within(targetRow).findByRole('button', {
      name: '同步最新版本'
    });
    const otherButton = await within(otherRow).findByRole('button', {
      name: '同步最新版本'
    });
    await waitFor(() => {
      expect(targetButton).toBeEnabled();
      expect(otherButton).toBeEnabled();
    });
    await click(targetButton);

    await waitFor(() => {
      expect(extensionsApi.installSettingsExtension).toHaveBeenCalled();
      expect(
        within(screen.getByRole('article', { name: /openai/ })).getByRole(
          'button',
          { name: /同步最新版本$/ }
        )
      ).toHaveClass('ant-btn-loading');
      expect(
        within(screen.getByRole('article', { name: /anthropic/ })).getByRole(
          'button',
          { name: '同步最新版本' }
        )
      ).toBeDisabled();
      expect(
        within(screen.getByRole('article', { name: /anthropic/ })).getByRole(
          'button',
          { name: '同步最新版本' }
        )
      ).not.toHaveClass('ant-btn-loading');
    });

    await pendingUpdate.resolve(updateResult);
    await waitFor(() => {
      expect(
        within(screen.getByRole('article', { name: /openai/ })).getByRole(
          'button',
          { name: '同步最新版本' }
        )
      ).not.toHaveClass('ant-btn-loading');
      expect(
        within(screen.getByRole('article', { name: /anthropic/ })).getByRole(
          'button',
          { name: '同步最新版本' }
        )
      ).toBeEnabled();
    });
  });

  const hostCompatibility = {
    reason: 'below_minimum_host_version',
    current_host_version: '0.6.9',
    minimum_host_version: '0.7.0'
  };
  const hostWarning = {
    code: hostCompatibility.reason,
    message: 'Host version below minimum',
    overridable: false
  };

  test.each([installableCatalogEntry, catalogEntry])(
    'replaces the $installation_status catalog action with the required host upgrade',
    async (entry) => {
      extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
        category: 'runtime-extensions',
        next_cursor: null,
        total_entries: 1,
        entries: [
          {
            ...entry,
            compatibility: hostCompatibility,
            warnings: [hostWarning]
          }
        ]
      });
      await renderSection('runtime-extensions');
      const row = await screen.findByRole('article', {
        name: /OpenAI Provider/
      });
      const blocked = within(row).getByRole('button', {
        name: '需升级 1flowbase'
      });
      expect(blocked).toHaveAttribute('aria-disabled', 'true');
      blocked.focus();
      expect(blocked).toHaveFocus();
      await click(blocked);
      expect(blocked).toHaveAccessibleDescription(/0\.6\.9.*0\.7\.0/);
      expect(
        within(row).queryByRole('button', { name: /安装|更新/ })
      ).not.toBeInTheDocument();
      expect(extensionsApi.installSettingsExtension).not.toHaveBeenCalled();
    }
  );

  test('legacy host warnings retain explicit confirmation and the server version pair', async () => {
    const legacy = {
      compatibility: hostCompatibility,
      warnings: [{ code: hostWarning.code, message: hostWarning.message }]
    };
    const entry = { ...catalogEntry, ...legacy };
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'runtime-extensions',
      next_cursor: null,
      total_entries: 1,
      entries: [entry]
    });
    extensionsApi.installSettingsExtension.mockRejectedValueOnce(
      new Error('risk')
    );
    extensionsApi.getSettingsExtensionRiskChallenge.mockReturnValueOnce(legacy);
    await renderSection('runtime-extensions');
    const row = await screen.findByRole('article', { name: /OpenAI Provider/ });
    await click(within(row).getByRole('button', { name: '更新' }));
    await waitFor(() => expect(Modal.confirm).toHaveBeenCalledOnce());
    expect(extensionsApi.installSettingsExtension).toHaveBeenCalledOnce();
    await act(async () => {
      await vi.mocked(Modal.confirm).mock.calls[0][0].onOk?.();
    });
    expect(extensionsApi.installSettingsExtension).toHaveBeenLastCalledWith(
      entry,
      'csrf-123',
      {
        compatibility_override: {
          reason: hostCompatibility.reason,
          acknowledged_current_host_version: '0.6.9',
          acknowledged_minimum_host_version: '0.7.0'
        }
      },
      true
    );
  });

  test('installed update checks the resolved catalog warning before submitting', async () => {
    extensionsApi.fetchSettingsExtensionCatalogEntry.mockResolvedValueOnce({
      ...catalogEntry,
      compatibility: hostCompatibility,
      warnings: [hostWarning]
    });
    await renderSection();
    const row = await screen.findByRole('article', { name: /openai/ });
    await click(screen.getByRole('button', { name: '检查更新' }));
    const update = await within(row).findByRole('button', {
      name: '同步最新版本'
    });
    await waitFor(() => expect(update).toBeEnabled());
    await click(update);
    expect(await screen.findByText(/0\.6\.9.*升级.*0\.7\.0/)).toBeVisible();
    expect(extensionsApi.installSettingsExtension).not.toHaveBeenCalled();
    await waitFor(() => expect(update).not.toHaveClass('ant-btn-loading'));
  });

  test('a host conflict at install time prompts an upgrade without confirmation', async () => {
    extensionsApi.installSettingsExtension.mockRejectedValueOnce(
      new ApiClientError({
        status: 409,
        code: 'plugin_host_version_below_minimum',
        message: 'This plugin requires 1flowbase 0.7.0 or later (current: 0.6.9).'
      })
    );
    await renderSection('runtime-extensions');
    const row = await screen.findByRole('article', { name: /OpenAI Provider/ });
    await click(within(row).getByRole('button', { name: '更新' }));
    expect(
      await screen.findByText(/需升级 1flowbase.*0\.7\.0.*0\.6\.9/)
    ).toBeVisible();
    expect(Modal.confirm).not.toHaveBeenCalled();
    expect(extensionsApi.installSettingsExtension).toHaveBeenCalledOnce();
  });

  test('a hard host warning returned at install time cannot open an override dialog', async () => {
    extensionsApi.installSettingsExtension.mockRejectedValueOnce(
      new Error('risk')
    );
    extensionsApi.getSettingsExtensionRiskChallenge.mockReturnValueOnce({
      warnings: [{ code: 'checksum_missing', overridable: true }, hostWarning],
      compatibility: hostCompatibility
    });
    await renderSection('runtime-extensions');
    const row = await screen.findByRole('article', { name: /OpenAI Provider/ });
    await click(within(row).getByRole('button', { name: '更新' }));
    expect(await screen.findByText(/0\.6\.9.*升级.*0\.7\.0/)).toBeVisible();
    expect(Modal.confirm).not.toHaveBeenCalled();
    expect(extensionsApi.installSettingsExtension).toHaveBeenCalledOnce();
  });

  test('Root-AC-006 lists a structured risk challenge and retries with its exact codes', async () => {
    const riskError = new Error('confirmation required');
    const challenge = {
      warnings: [
        {
          code: 'signature_invalid',
          message: '签名与产物内容不一致，但仍可继续。',
          overridable: true
        },
        {
          code: 'policy_locked',
          message: '该警告不可由用户确认覆盖。',
          overridable: false
        }
      ],
      compatibility: null
    };
    const installResult = {
      installation: installedEntry,
      local_artifact_was_present: false,
      node_plugin_installation_id: 'plugin-installation-1',
      application_action: 'configure_model_provider' as const,
      application_status: 'available' as const
    };
    const acceptedInstall = deferred<typeof installResult>();
    extensionsApi.installSettingsExtension
      .mockRejectedValueOnce(riskError)
      .mockReturnValueOnce(acceptedInstall.promise);
    extensionsApi.getSettingsExtensionRiskChallenge.mockImplementation(
      (error: unknown) => (error === riskError ? challenge : null)
    );
    const { queryClient } = await renderSection('runtime-extensions');
    const row = await screen.findByRole(
      'article',
      { name: /OpenAI Provider/ },
      { timeout: 5000 }
    );
    const installedKey = extensionsApi.settingsInstalledExtensionsQueryKey(
      undefined,
      'runtime-extensions'
    );
    const catalogKey = extensionsApi.settingsExtensionCatalogQueryKey(
      'runtime-extensions',
      {}
    );
    const surfaceKey = [...shellSurfacesQueryKey, 'fixture-scope'];
    queryClient.setQueryData(surfaceKey, { items: [] });
    const keys = [installedKey, catalogKey, surfaceKey];
    await waitFor(() => {
      for (const key of keys) {
        expect(queryClient.getQueryState(key)).toMatchObject({
          status: 'success',
          fetchStatus: 'idle',
          isInvalidated: false
        });
      }
    });

    const watchedKeys = new Set(keys.map((key) => JSON.stringify(key)));
    const invalidatedKeys = new Set<string>();
    const unsubscribe = queryClient.getQueryCache().subscribe((event) => {
      if (event.type === 'updated' && event.action.type === 'invalidate') {
        const key = JSON.stringify(event.query.queryKey);
        if (watchedKeys.has(key)) invalidatedKeys.add(key);
      }
    });

    try {
      await click(within(row).getByRole('button', { name: '更新' }));
      await waitFor(() => expect(Modal.confirm).toHaveBeenCalledTimes(1));
      expect(
        within(
          screen.getByRole('article', { name: /OpenAI Provider/ })
        ).getByRole('button', { name: /更新$/ })
      ).toHaveClass('ant-btn-loading');
      const riskConfirmation = vi.mocked(Modal.confirm).mock.calls.at(-1)?.[0];
      await renderSettled(riskConfirmation?.content as ReactNode);
      expect(
        screen.getByText('签名与产物内容不一致，但仍可继续。')
      ).toBeInTheDocument();
      expect(screen.getByText('该警告不可由用户确认覆盖。')).toBeInTheDocument();
      expect(invalidatedKeys.size).toBe(0);

      let retry: unknown;
      await act(async () => {
        retry = riskConfirmation?.onOk?.();
      });
      await waitFor(() =>
        expect(extensionsApi.installSettingsExtension).toHaveBeenCalledTimes(2)
      );
      expect(extensionsApi.installSettingsExtension).toHaveBeenLastCalledWith(
        catalogEntry,
        'csrf-123',
        {
          risk_override: {
            reason: 'user_confirmed',
            acknowledged_warnings: ['signature_invalid']
          }
        },
        true
      );
      expect(invalidatedKeys.size).toBe(0);

      await acceptedInstall.resolve(installResult);
      await act(async () => {
        await retry;
      });
      expect(invalidatedKeys).toEqual(watchedKeys);
      expect(queryClient.getQueryState(surfaceKey)?.isInvalidated).toBe(true);
      await waitFor(() => {
        expect(
          within(
            screen.getByRole('article', { name: /OpenAI Provider/ })
          ).getByRole('button', { name: /更新$/ })
        ).not.toHaveClass('ant-btn-loading');
      });
    } finally {
      unsubscribe();
    }
  });

  test('exposes the upload modal while keeping failed update status visible', async () => {
    extensionsApi.checkSettingsExtensionUpdates.mockRejectedValue(
      new Error('catalog unavailable')
    );
    const view = await renderSection();

    const row = await screen.findByRole('article', { name: /openai/ });
    await click(screen.getByRole('button', { name: '检查更新' }));
    await waitFor(() => {
      expect(
        within(row)
          .getByRole('button', { name: '同步最新版本' })
          .closest('[data-update-state]')
      ).toHaveAttribute('data-update-state', 'unknown_error');
    });

    await click(screen.getByRole('button', { name: '上传插件' }));
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
    expect(document.querySelector('input[type="file"]')).not.toBeNull();
    view.unmount();
  });

  test('AC-001 loads only the generic catalog card being installed and disables the other card', async () => {
    const fusionEntry = {
      ...catalogEntry,
      id: 'capability-plugins:taichuy/fusion',
      category: 'capability-plugins' as const,
      artifact: 'fusion',
      name: 'Fusion',
      current_version: null,
      installation_status: 'not_installed'
    };
    const deepseekEntry = {
      ...fusionEntry,
      id: 'capability-plugins:taichuy/deepseek-v4',
      artifact: 'deepseek-v4',
      name: 'Deepseek V4'
    };
    extensionsApi.fetchSettingsExtensionCatalog.mockResolvedValue({
      category: 'capability-plugins',
      catalog_page: 'start',
      catalog_page_number: 1,
      catalog_page_checksum: 'sha256:agent',
      catalog_page_locator: 'capability-plugins/catalog/v1/pages/1.json',
      limit: 20,
      next_cursor: null,
      total_entries: 2,
      entries: [fusionEntry, deepseekEntry]
    });
    const installResult = {
      installation: { ...installedEntry, id: 'agent-installation-1' },
      local_artifact_was_present: false,
      node_plugin_installation_id: null,
      application_action: 'none' as const,
      application_status: 'not_required' as const
    };
    const pendingInstall = deferred<typeof installResult>();
    extensionsApi.installSettingsExtension.mockReturnValue(
      pendingInstall.promise
    );

    await renderSection('capability-plugins');
    const targetRow = await screen.findByRole(
      'article',
      { name: /Fusion/ },
      { timeout: 5000 }
    );
    await screen.findByRole('article', { name: /Deepseek V4/ });
    const targetButton = within(targetRow).getByRole('button', {
      name: '安装'
    });
    await click(targetButton);

    await waitFor(() => {
      const currentTargetButton = within(
        screen.getByRole('article', { name: /Fusion/ })
      ).getByRole('button', { name: /安装$/ });
      const currentOtherButton = within(
        screen.getByRole('article', { name: /Deepseek V4/ })
      ).getByRole('button', { name: '安装' });
      expect(extensionsApi.installSettingsExtension).toHaveBeenCalledWith(
        fusionEntry,
        'csrf-123',
        {},
        false
      );
      expect(currentTargetButton).toHaveClass('ant-btn-loading');
      expect(currentOtherButton).toBeDisabled();
      expect(currentOtherButton).not.toHaveClass('ant-btn-loading');
    });

    await pendingInstall.resolve(installResult);
    await waitFor(() => {
      const currentTargetButton = within(
        screen.getByRole('article', { name: /Fusion/ })
      ).getByRole('button', { name: '安装' });
      const currentOtherButton = within(
        screen.getByRole('article', { name: /Deepseek V4/ })
      ).getByRole('button', { name: '安装' });
      expect(currentTargetButton).not.toHaveClass('ant-btn-loading');
      expect(currentOtherButton).toBeEnabled();
    });
  });
});
