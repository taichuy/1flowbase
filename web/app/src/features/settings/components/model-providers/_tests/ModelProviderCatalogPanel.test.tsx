import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { useAuthStore } from '../../../../../state/auth-store';
import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import type { SettingsPluginFamilyEntry } from '../../../api/extensions/plugins';
import { ModelProviderCatalogPanel } from '../ModelProviderCatalogPanel';

const installedFamily: SettingsPluginFamilyEntry = {
  provider_code: 'openai_compatible',
  display_name: 'OpenAI Compatible',
  description: null,
  plugin_type: 'model_provider',
  namespace: 'plugin.openai_compatible',
  label_key: 'plugin.label',
  description_key: 'plugin.description',
  provider_label_key: 'provider.label',
  icon: null,
  protocol: 'openai_compatible',
  help_url: null,
  default_base_url: null,
  model_discovery_mode: 'hybrid',
  current_installation_id: 'installation-1',
  current_version: '0.3.17',
  installation_status: 'assigned',
  current_local_artifact: {
    node_id: 'node-1',
    installation_id: 'installation-1',
    local_version: '0.3.17',
    local_checksum: null,
    local_path: '/plugins/openai-compatible',
    package_path: null,
    manifest_fingerprint: null,
    artifact_status: 'ready',
    runtime_status: 'active',
    availability_status: 'available',
    checked_at: '2026-08-20T10:00:00Z',
    last_error: null,
    quarantine_reason_code: null,
    quarantine_fault_domain: null
  },
  latest_version: '0.3.17',
  has_update: false,
  installed_versions: []
};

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
});

describe('ModelProviderCatalogPanel', () => {
  test('shows only installed-provider actions', () => {
    seedAccessFixture(['model_provider_plugins.families.delete']);
    const onUninstall = vi.fn();
    render(
      <ModelProviderCatalogPanel
        overviewRows={[]}
        entries={[installedFamily]}
        currentCatalogEntries={{}}
        canManage
        onCreate={vi.fn()}
        onViewInstances={vi.fn()}
        onUpgradeLatest={vi.fn()}
        onSwitchVersion={vi.fn()}
        onUninstall={onUninstall}
      />
    );

    expect(screen.getByText('可用')).toBeInTheDocument();
    expect(screen.getByText(installedFamily.current_version)).toBeInTheDocument();
    expect(screen.queryByRole('combobox')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '卸载' }));
    expect(onUninstall).toHaveBeenCalledWith(installedFamily);
  });

  test('keeps uninstalled providers out of the table but retains instance management', () => {
    const onViewInstances = vi.fn();
    const removed = { ...installedFamily, installation_status: 'uninstalled' as const };
    render(
      <ModelProviderCatalogPanel
        overviewRows={[]}
        entries={[]}
        retained={[removed]}
        currentCatalogEntries={{}}
        onCreate={vi.fn()}
        onViewInstances={onViewInstances}
        onUpgradeLatest={vi.fn()}
        onSwitchVersion={vi.fn()}
        onUninstall={vi.fn()}
      />
    );
    expect(screen.queryByRole('button', { name: '卸载' })).not.toBeInTheDocument();
    expect(screen.queryByText('不可用')).not.toBeInTheDocument();
    fireEvent.click(screen.getByText(/已卸载/));
    fireEvent.click(screen.getByRole('button', { name: removed.display_name }));
    expect(onViewInstances).toHaveBeenCalledWith(removed);
  });

  test.each([
    ['artifact_missing', '当前节点缺少插件文件。'],
    ['artifact_missing: /plugins/custom', '当前节点错误：artifact_missing: /plugins/custom']
  ])('formats only an exact diagnostic code: %s', (last_error, message) => {
    const entry = {
      ...installedFamily,
      current_local_artifact: { ...installedFamily.current_local_artifact, last_error }
    };
    render(
      <ModelProviderCatalogPanel
        overviewRows={[]}
        entries={[entry]}
        currentCatalogEntries={{}}
        onCreate={vi.fn()}
        onViewInstances={vi.fn()}
        onUpgradeLatest={vi.fn()}
        onSwitchVersion={vi.fn()}
        onUninstall={vi.fn()}
      />
    );
    expect(screen.getByText(message)).toBeVisible();
  });

  test('disables new instances when the current node artifact is unavailable', () => {
    seedAccessFixture(['model_providers.instances.create']);
    const unavailableFamily: SettingsPluginFamilyEntry = {
      ...installedFamily,
      current_local_artifact: {
        ...installedFamily.current_local_artifact,
        artifact_status: 'outdated',
        runtime_status: 'inactive'
      }
    };

    render(
      <ModelProviderCatalogPanel
        overviewRows={[]}
        entries={[unavailableFamily]}
        currentCatalogEntries={{}}
        canManage
        onCreate={vi.fn()}
        onViewInstances={vi.fn()}
        onUpgradeLatest={vi.fn()}
        onSwitchVersion={vi.fn()}
        onUninstall={vi.fn()}
      />
    );

    expect(screen.getByRole('button', { name: '新增' })).toBeDisabled();
    expect(screen.getByText('不可用')).toBeInTheDocument();
    expect(screen.queryByText('可用')).not.toBeInTheDocument();
  });

  test('renders localized quarantine reason and blocks create when a ready artifact fails to load', () => {
    seedAccessFixture([
      'model_providers.instances.create',
      'model_provider_plugins.families.delete',
      'model_provider_plugins.families.switch'
    ]);
    const quarantinedFamily: SettingsPluginFamilyEntry = {
      ...installedFamily,
      current_local_artifact: {
        ...installedFamily.current_local_artifact,
        artifact_status: 'ready',
        runtime_status: 'load_failed',
        availability_status: 'load_failed',
        last_error: 'plugin_fault:node:host_version_incompatible:0.6.13',
        quarantine_reason_code: 'host_version_incompatible',
        quarantine_fault_domain: 'node'
      }
    };

    render(
      <ModelProviderCatalogPanel
        overviewRows={[]}
        entries={[quarantinedFamily]}
        currentCatalogEntries={{}}
        canManage
        onCreate={vi.fn()}
        onViewInstances={vi.fn()}
        onUpgradeLatest={vi.fn()}
        onSwitchVersion={vi.fn()}
        onUninstall={vi.fn()}
      />
    );

    expect(screen.getByRole('button', { name: '新增' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '卸载' })).toBeEnabled();
    expect(screen.getByRole('combobox')).toBeEnabled();
    expect(screen.getByText('不可用')).toBeInTheDocument();
    expect(
      screen.getByText(/当前宿主版本低于插件要求的最低版本/)
    ).toBeInTheDocument();
    expect(screen.queryByText(/plugin_fault:/)).not.toBeInTheDocument();
  });
  test.each([
    ['readonly', [], false, false],
    ['single create', ['model_providers.instances.create'], true, false],
    ['root', [], true, true]
  ] as const)('%s preserves instance inspection and isolates create from uninstall', (_name, permissions, canCreate, canDelete) => {
    const role = _name === 'root' ? 'root' : 'readonly.audit.20261102';
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf',
      actor: { ...useAuthStore.getState().actor!, effective_display_role: role },
      me: {
        id: 'user', account: 'auditor', email: 'auditor@example.com', phone: null,
        nickname: 'Auditor', name: 'Auditor', avatar_url: null, introduction: '',
        effective_display_role: role, policy_fingerprint: 'fixture-policy'
      }
    });
    seedAccessFixture([...permissions]);
    const onViewInstances = vi.fn();
    render(<ModelProviderCatalogPanel overviewRows={[]} entries={[installedFamily]} currentCatalogEntries={{}} onCreate={vi.fn()} onViewInstances={onViewInstances} onUpgradeLatest={vi.fn()} onSwitchVersion={vi.fn()} onUninstall={vi.fn()} />);
    const create = screen.getByRole('button', { name: '新增' });
    const remove = screen.getByRole('button', { name: '卸载' });
    if (canCreate) expect(create).toBeEnabled();
    else expect(create).toBeDisabled();
    if (canDelete) expect(remove).toBeEnabled();
    else expect(remove).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: '管理' }));
    expect(onViewInstances).toHaveBeenCalledWith(installedFamily);
  });

});
