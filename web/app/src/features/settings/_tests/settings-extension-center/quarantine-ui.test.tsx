import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import {
  appI18n,
  loadApplicationI18nResources
} from '../../../../shared/i18n/app-i18n';
import {
  isPluginArtifactOperational,
  isPluginQuarantinedState,
  pluginFaultDomainLabel,
  pluginQuarantineReasonText
} from '../../lib/plugin-quarantine';
import {
  click,
  extensionsApi,
  installedEntry,
  renderSection,
  setupExtensionCenterFixture
} from './fixture';

setupExtensionCenterFixture();

const ALL_REASON_CODES = [
  'artifact_missing',
  'artifact_outdated',
  'artifact_mismatched',
  'artifact_corrupted',
  'manifest_incompatible',
  'host_version_incompatible',
  'authorization_missing',
  'dependency_missing',
  'dependency_cycle',
  'dependency_quarantined',
  'resource_conflict',
  'runtime_activation_failed'
] as const;

const ALL_DOMAINS = ['node', 'contract', 'graph'] as const;

describe('plugin quarantine presentation and escape hatches', () => {
  test.each(['zh_Hans', 'en_US'] as const)(
    'maps every canonical quarantine reason code and domain in %s without raw tokens',
    async (locale) => {
      await loadApplicationI18nResources();
      await appI18n.changeLanguage(locale);
      const t = appI18n.getFixedT(locale, 'settings');

      const localized = (key: string) => {
        const value = appI18n.getResource(locale, 'settings', `extension_market.quarantine_${key}`);
        expect(value).toEqual(expect.stringMatching(/\S/u));
        return value;
      };

      for (const code of ALL_REASON_CODES) {
        const text = pluginQuarantineReasonText(code, t);
        expect(text).toBe(localized(`reason_${code}`));
      }

      const withReq = pluginQuarantineReasonText(
        'host_version_incompatible',
        t,
        '>=0.6.13'
      );
      expect(withReq).toContain('>=0.6.13');

      for (const domain of ALL_DOMAINS) {
        const label = pluginFaultDomainLabel(domain, t);
        expect(label).toBe(localized(`domain_${domain}`));
      }
      expect(pluginQuarantineReasonText(null, t)).toBeNull();
      expect(pluginFaultDomainLabel(null, t)).toBeNull();

      await appI18n.changeLanguage('zh_Hans');
    }
  );

  test('enforces operational and quarantined boundary predicates', () => {
    expect(
      isPluginArtifactOperational({
        artifact_status: 'ready',
        runtime_status: 'active',
        availability_status: 'available',
        quarantine_reason_code: null
      })
    ).toBe(true);
    expect(
      isPluginArtifactOperational({
        artifact_status: 'ready',
        runtime_status: 'load_failed',
        availability_status: 'load_failed',
        quarantine_reason_code: 'host_version_incompatible'
      })
    ).toBe(false);
    expect(
      isPluginQuarantinedState({
        status: 'installed',
        desired_state: 'disabled',
        runtime_status: 'load_failed',
        quarantine_reason_code: 'manifest_incompatible'
      })
    ).toBe(false);
    expect(
      isPluginQuarantinedState({
        status: 'uninstalled',
        desired_state: 'active_requested',
        quarantine_reason_code: 'artifact_missing'
      })
    ).toBe(false);
  });

  test('renders localized quarantine diagnostics and keeps disable, switch, and uninstall actionable', async () => {
    const quarantinedEntry = {
      ...installedEntry,
      id: 'github-login-011',
      contract_version: '1flowbase.extension-bus/v1',
      catalog_id: 'runtime-extensions:taichuy/github-login',
      artifact_id: 'github-login',
      display_name: 'GitHub Login',
      version: '0.1.1',
      host_version_requirement: '>=0.6.13',
      desired_state: 'active_requested',
      artifact_status: 'corrupted',
      runtime_status: 'load_failed',
      availability_status: 'install_incomplete',
      last_error:
        'plugin_fault:contract:manifest_incompatible:authentication.verify',
      quarantine_reason_code: 'manifest_incompatible' as const,
      quarantine_fault_domain: 'contract' as const,
      application_action: 'none' as const,
      application_status: 'not_required' as const,
      installed_versions: [
        {
          ...installedEntry.installed_versions[0],
          id: 'github-login-011',
          version: '0.1.1',
          is_current: true,
          desired_state: 'active_requested',
          artifact_status: 'corrupted',
          runtime_status: 'load_failed',
          availability_status: 'install_incomplete',
          last_error:
            'plugin_fault:contract:manifest_incompatible:authentication.verify',
          quarantine_reason_code: 'manifest_incompatible' as const,
          quarantine_fault_domain: 'contract' as const
        },
        {
          ...installedEntry.installed_versions[1],
          id: 'github-login-015',
          version: '0.1.5',
          is_current: false,
          desired_state: 'disabled',
          artifact_status: 'ready',
          runtime_status: 'inactive',
          availability_status: 'disabled',
          last_error: null,
          quarantine_reason_code: null,
          quarantine_fault_domain: null
        }
      ]
    };

    extensionsApi.fetchSettingsInstalledExtensions.mockResolvedValueOnce({
      limit: 20,
      total_entries: 1,
      next_cursor: null,
      entries: [quarantinedEntry]
    });
    extensionsApi.disableSettingsInstalledExtension.mockResolvedValueOnce({
      id: 'task-disable-1',
      status: 'succeeded'
    });

    await renderSection();

    const row = await screen.findByRole('article', { name: /GitHub Login/ });
    expect(within(row).getByTestId('plugin-runtime-status')).toHaveTextContent(
      '加载失败'
    );
    expect(row).not.toHaveTextContent('plugin_fault:');

    // Escape hatch 1: Switch remains enabled and triggers disable directly.
    const toggle = within(row).getByRole('switch', { name: /GitHub Login/ });
    expect(toggle).toBeEnabled();
    expect(toggle).toBeChecked();
    expect(within(row).getByRole('button', { name: '卸载' })).toBeEnabled();

    // Open detail modal and verify quarantine banner + history switchability.
    await click(within(row).getByRole('button', { name: '查看' }));
    const banner = await screen.findByTestId('plugin-quarantine-banner');
    expect(banner).toHaveTextContent('当前节点已隔离该插件');
    expect(banner).toHaveTextContent('契约不兼容');
    expect(banner).toHaveTextContent('不再兼容当前宿主版本');
    expect(banner).not.toHaveTextContent('plugin_fault:');

    await click(screen.getByRole('tab', { name: /安装历史/ }));
    const historyList = await screen.findByRole('list', { name: '已安装版本' });
    const oldRow = historyList.querySelector(
      '[data-installation-id="github-login-011"]'
    ) as HTMLElement;
    const newRow = historyList.querySelector(
      '[data-installation-id="github-login-015"]'
    ) as HTMLElement;
    expect(within(oldRow).getByText('加载失败')).toBeInTheDocument();
    expect(within(newRow).getByRole('button', { name: '切换' })).toBeEnabled();

    // Open version detail modal and verify structured isolation reason row.
    await click(within(oldRow).getByRole('button', { name: '查看' }));
    expect(await screen.findByText('隔离原因')).toBeInTheDocument();

    // Close modals and execute disable toggle escape hatch.
    await click(toggle);
    await waitFor(() => {
      expect(
        extensionsApi.disableSettingsInstalledExtension
      ).toHaveBeenCalledWith('github-login-011', 'csrf-123');
    });
  });
});
