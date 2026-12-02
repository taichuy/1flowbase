import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { act, cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from 'antd';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

const api = vi.hoisted(() => ({
  getSystemTemplateCatalog: vi.fn(),
  exportSystemTemplateArchive: vi.fn(),
  previewSystemTemplate: vi.fn(),
  installSystemTemplate: vi.fn(),
  listSystemBackups: vi.fn(),
  getSystemBackupCatalog: vi.fn(),
  getSystemBackup: vi.fn(),
  createSystemBackup: vi.fn(),
  getSystemBackupJobStatus: vi.fn(),
  importSystemBackup: vi.fn(),
  verifySystemBackup: vi.fn(),
  deleteSystemBackup: vi.fn(),
  getSystemBackupDownloadUrl: vi.fn(),
  preflightSystemRecovery: vi.fn(),
  reauthenticateSystemRecovery: vi.fn(),
  createSystemRecoveryIntent: vi.fn(),
  getSystemRecoveryStatus: vi.fn()
}));

vi.mock('@1flowbase/api-client', () => api);

import { appI18n } from '../../../../../shared/i18n/app-i18n';
import { useAuthStore } from '../../../../../state/auth-store';
import { SystemBackupsPanel } from '../SystemBackupsPanel';

const backup = {
  backup_set_id: '0198f8e1-21e0-7000-8000-000000000001',
  exact_backup_name: '0198f8e1-21e0-7000-8000-000000000001',
  created_at: '2026-08-12T08:00:00Z',
  availability: 'ready' as const,
  backup_kind: 'legacy' as const,
  total_size_bytes: 1024,
  envelope_digest: 'a'.repeat(64)
};

async function renderPanel() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
  });
  mountedClients.add(queryClient);
  return await renderSettled(
    <App>
      <QueryClientProvider client={queryClient}>
        <SystemBackupsPanel />
      </QueryClientProvider>
    </App>
  );
}

async function openActions() {
  await domEvents.click(await screen.findByRole('button', { name: 'Actions' }));
}

const backupAndTemplateImportGrants = [
  'system_backups.import',
  'system_templates.preview',
  'system_templates.install'
];
const backupRestoreGrants = [
  'system_backups.recovery.preflight',
  'system_backups.recovery.reauth',
  'system_backups.recovery.intent'
];

describe('SystemBackupsPanel', () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await appI18n.changeLanguage('en_US');
    setOperations([]);
    api.getSystemBackupCatalog.mockResolvedValue({
      items: [
        {
          feature_id: 'logs',
          label_key: 'logs',
          structure_bytes: 100,
          data_bytes: 2000,
          structure_tables: ['log_settings'],
          data_tables: ['logs', 'trajectories']
        }
      ]
    });
    api.listSystemBackups.mockResolvedValue({ items: [backup] });
    api.getSystemBackup.mockResolvedValue({
      backup_set_id: backup.backup_set_id,
      exact_backup_name: backup.exact_backup_name,
      created_at: backup.created_at,
      content: {
        component_count: 2,
        postgresql_count: 1,
        business_object_count: 1,
        extension_artifact_count: 0,
        mcp_artifact_count: 0,
        embedded_component_count: 2,
        identity_only_component_count: 0,
        total_size_bytes: backup.total_size_bytes,
        excluded_domains: ['ephemeral_state']
      },
      components: [
        {
          component_id: 'postgresql/main',
          kind: 'postgres_sql',
          source_identity: 'postgresql/main',
          content_type: 'application/vnd.postgresql.custom',
          size_bytes: 512,
          content_digest: 'c'.repeat(64),
          disposition: 'embedded',
          rebuildability: 'not_applicable',
          restore_target: { target_kind: 'postgre_sql' }
        }
      ],
      compatibility: {
        compatible: true,
        failures: [],
        format_version: 1,
        application_build: 'build-1',
        migration_head: 'migration-1'
      },
      verification: { verified: true, checked_at: backup.created_at },
      creation_journal: [
        {
          sequence: 0,
          occurred_at: backup.created_at,
          state: 'available',
          component_id: null,
          failure_code: null
        }
      ],
      recovery_history: []
    });
    api.getSystemBackupDownloadUrl.mockReturnValue(
      `/api/console/settings/system-backups/${backup.backup_set_id}/download`
    );
    api.preflightSystemRecovery.mockResolvedValue({
      backup_set_id: backup.backup_set_id,
      plan_digest: 'b'.repeat(64),
      compatible: true,
      required_space_bytes: 4096,
      available_space_bytes: 8192,
      impact: {
        database_replaced: true,
        business_object_count: 2,
        extension_artifact_count: 1,
        mcp_artifact_count: 1,
        active_work: []
      },
      failures: []
    });
  });

  test('keeps templates in the existing backup actions with no standalone panel', async () => {
    setOperations([
      'system_backups.create',
      'system_templates.export'
    ]);
    api.getSystemTemplateCatalog.mockResolvedValue({
      pages: [],
      applications: [],
      data_models: [],
      theme_presets: [],
      i18n_entries: [],
      mcp_instances: []
    });
    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    expect(
      screen.queryByText('Portable structure templates')
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Export template' })
    ).not.toBeInTheDocument();
    await domEvents.click(screen.getByRole('button', { name: /Create backup/ }));
    await domEvents.click(await screen.findByText('Application template'));
    expect(
      within(await screen.findByRole('dialog')).getByText('Export template')
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Download ZIP' })).toBeDisabled();
  });

  test('routes template JSON from Import backup to server preview without uploading a backup archive', async () => {
    setOperations(backupAndTemplateImportGrants);
    api.previewSystemTemplate.mockResolvedValue({
      valid: true,
      counts: {
        pages: 1,
        applications: 0,
        data_models: 0,
        mcp_instances: 0,
        theme_presets: 0,
        i18n_entries: 0
      },
      failures: [],
      warnings: [],
      dependencies: [],
      effects: [],
      mcp_shared_tool_impacts: []
    });
    const { container } = await renderPanel();
    const body = {
      schema_version: '1flowbase.portable-template/v1',
      pages: [],
      applications: [],
      data_models: [],
      plugins: []
    };
    const file = new File([JSON.stringify(body)], 'template.json', {
      type: 'application/json'
    });
    Object.defineProperty(file, 'text', {
      value: () => Promise.resolve(JSON.stringify(body))
    });
    await domEvents.change(container.querySelector('input[type="file"]')!, {
      target: { files: [file] }
    });
    await waitFor(() =>
      expect(api.previewSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token')
    );
    expect(
      await screen.findByRole('button', { name: 'Install template' })
    ).toBeEnabled();
    expect(api.importSystemBackup).not.toHaveBeenCalled();
  });

  test('routes template ZIP from the backup import entry to archive preview', async () => {
    setOperations(backupAndTemplateImportGrants);
    api.previewSystemTemplate.mockResolvedValue({
      valid: true,
      counts: {
        pages: 1,
        applications: 0,
        data_models: 0,
        mcp_instances: 0,
        theme_presets: 0,
        i18n_entries: 0
      },
      failures: [],
      warnings: [],
      dependencies: [],
      effects: [],
      mcp_shared_tool_impacts: []
    });
    const { container } = await renderPanel();
    const input = container.querySelector('input[type="file"]')!;
    expect(input).toHaveAttribute('accept', expect.stringContaining('.zip'));
    const file = new File(
      [new Uint8Array([80, 75, 3, 4, 0, 255])],
      'template.zip',
      { type: 'application/zip' }
    );
    await domEvents.change(input, { target: { files: [file] } });
    await waitFor(() =>
      expect(api.previewSystemTemplate).toHaveBeenCalledWith(
        { archive_base64: 'UEsDBAD/' },
        'csrf-token'
      )
    );
    expect(
      await screen.findByRole('button', { name: 'Install template' })
    ).toBeEnabled();
    expect(api.importSystemBackup).not.toHaveBeenCalled();
  });

  test('keeps backup archive import and password confirmation in the same entry', async () => {
    setOperations(['system_backups.import']);
    api.importSystemBackup.mockResolvedValue({});
    const { container } = await renderPanel();
    const file = new File(['archive'], 'settings.1fb-backup');
    await domEvents.change(container.querySelector('input[type="file"]')!, {
      target: { files: [file] }
    });
    const dialog = await screen.findByRole('dialog');
    await domEvents.change(within(dialog).getByPlaceholderText('Optional backup password'), { target: { value: 'archive-password' } });
    await domEvents.click(within(dialog).getByRole('button', { name: 'Import backup' }));
    await waitFor(() =>
      expect(api.importSystemBackup).toHaveBeenCalledWith(
        file,
        'csrf-token',
        undefined,
        'archive-password'
      )
    );
  });

  test('has no batch selection and never renders raw sealed manifest JSON', async () => {
    await renderPanel();
    expect(
      await screen.findByText(backup.exact_backup_name)
    ).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(screen.queryByText('Batch actions')).not.toBeInTheDocument();

    await domEvents.click(screen.getByText(backup.exact_backup_name));
    expect(await screen.findByText('Backup details')).toBeInTheDocument();
    await waitFor(() =>
      expect(api.getSystemBackup).toHaveBeenCalledWith(backup.backup_set_id)
    );
    expect(screen.queryByText('must-not-render')).not.toBeInTheDocument();
    expect(screen.queryByText('internal_secret')).not.toBeInTheDocument();
    expect(await screen.findByText('Component inventory')).toBeInTheDocument();
    expect(await screen.findByText('Integrity verified')).toBeInTheDocument();
  });

  test('uses direct authenticated download without Blob buffering', async () => {
    setOperations(['system_backups.download']);
    const click = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => {});
    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    await openActions();
    await domEvents.click(await screen.findByText('Download'));

    expect(api.getSystemBackupDownloadUrl).toHaveBeenCalledWith(
      backup.backup_set_id
    );
    expect(click).toHaveBeenCalledOnce();
  });

  test('collects an optional backup password before verification', async () => {
    setOperations(['system_backups.verify']);
    api.verifySystemBackup.mockResolvedValue({
      backup_set_id: backup.backup_set_id,
      verified: true
    });
    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    await openActions();
    await domEvents.click(await screen.findByText('Verify'));
    await domEvents.change(screen.getByPlaceholderText('Optional backup password'), {
      target: { value: 'backup-password' }
    });
    await domEvents.click(screen.getByRole('button', { name: 'Verify' }));
    await waitFor(() =>
      expect(api.verifySystemBackup).toHaveBeenCalledWith(
        backup.backup_set_id,
        'csrf-token',
        undefined,
        'backup-password'
      )
    );
  });

  test('tracks a queued backup job through the server status contract', async () => {
    setOperations(['system_backups.create']);
    api.createSystemBackup.mockResolvedValue({
      backup_job_id: 'backup-job-1',
      backup_set_id: backup.backup_set_id
    });
    api.getSystemBackupJobStatus.mockResolvedValue({
      backup_job_id: 'backup-job-1',
      backup_set_id: backup.backup_set_id,
      status: 'sealing',
      failure_code: null,
      sealed_components: 3
    });

    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    await domEvents.click(screen.getByRole('button', { name: /Create backup/ }));
    await domEvents.click(await screen.findByText('Settings backup'));
    const createDialog = await screen.findByRole('dialog');
    await domEvents.click(await within(createDialog).findByRole('radio', { name: 'Structure' }));
    await domEvents.click(within(createDialog).getByRole('button', { name: /Create backup/ }));

    await waitFor(() =>
      expect(api.getSystemBackupJobStatus).toHaveBeenCalledWith('backup-job-1')
    );
    expect(await screen.findAllByText('Backup started')).not.toHaveLength(0);
    expect(screen.getByText('backup-job-1')).toBeInTheDocument();
    expect(screen.getByText('sealing')).toBeInTheDocument();
    expect(screen.getByText('Sealed components')).toBeInTheDocument();
    expect(screen.getByText('3')).toBeInTheDocument();
  });

  test('shows the server failure code for a failed backup job', async () => {
    setOperations(['system_backups.create']);
    api.createSystemBackup.mockResolvedValue({
      backup_job_id: 'backup-job-2',
      backup_set_id: backup.backup_set_id
    });
    api.getSystemBackupJobStatus.mockResolvedValue({
      backup_job_id: 'backup-job-2',
      backup_set_id: backup.backup_set_id,
      status: 'failed',
      failure_code: 'backup_capture_failed',
      sealed_components: 1
    });

    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    await domEvents.click(screen.getByRole('button', { name: /Create backup/ }));
    await domEvents.click(await screen.findByText('Settings backup'));
    const createDialog = await screen.findByRole('dialog');
    await domEvents.click(await within(createDialog).findByRole('radio', { name: 'Structure' }));
    await domEvents.click(within(createDialog).getByRole('button', { name: /Create backup/ }));

    expect(await screen.findByText('Backup failed')).toBeInTheDocument();
    expect(screen.getByText('backup_capture_failed')).toBeInTheDocument();
  });

  test('refreshes the backup inventory after a backup job succeeds', async () => {
    setOperations(['system_backups.create']);
    api.createSystemBackup.mockResolvedValue({
      backup_job_id: 'backup-job-3',
      backup_set_id: backup.backup_set_id
    });
    api.getSystemBackupJobStatus.mockResolvedValue({
      backup_job_id: 'backup-job-3',
      backup_set_id: backup.backup_set_id,
      status: 'succeeded',
      failure_code: null,
      sealed_components: 4
    });

    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    await domEvents.click(screen.getByRole('button', { name: /Create backup/ }));
    await domEvents.click(await screen.findByText('Settings backup'));
    const createDialog = await screen.findByRole('dialog');
    await domEvents.click(await within(createDialog).findByRole('radio', { name: 'Structure' }));
    await domEvents.click(within(createDialog).getByRole('button', { name: /Create backup/ }));

    expect(await screen.findByText('Backup completed')).toBeInTheDocument();
    await waitFor(() => expect(api.listSystemBackups).toHaveBeenCalledTimes(2));
  });

  test('defaults to no backup and switches exclusively between structure and structure with data', async () => {
    setOperations(['system_backups.create']);
    api.createSystemBackup.mockResolvedValue({
      backup_job_id: 'selected-job',
      backup_set_id: backup.backup_set_id
    });
    api.getSystemBackupJobStatus.mockResolvedValue({
      status: 'queued',
      sealed_components: 0
    });
    await renderPanel();
    await domEvents.click(await screen.findByRole('button', { name: /Create backup/ }));
    await domEvents.click(await screen.findByText('Settings backup'));
    const dialog = await screen.findByRole('dialog');
    const create = within(dialog).getByRole('button', {
      name: /Create backup/
    });
    expect(create).toBeDisabled();
    const structure = await within(dialog).findByRole('radio', {
      name: 'Structure'
    });
    const data = within(dialog).getByRole('radio', {
      name: 'Structure and data'
    });
    const files = within(dialog).getByRole('checkbox', {
      name: 'Include file bytes (optional)'
    });
    expect(structure).not.toBeChecked();
    expect(data).not.toBeChecked();
    expect(files).not.toBeChecked();
    expect(
      within(dialog).getByRole('radio', { name: 'Do not back up' })
    ).toBeChecked();
    expect(
      within(dialog).getByText(/including logs and execution trajectories/)
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText(/Plugin packages are not included/)
    ).toBeInTheDocument();
    await domEvents.click(structure);
    expect(data).not.toBeChecked();
    expect(create).toBeEnabled();
    await domEvents.click(within(dialog).getByRole('radio', { name: 'Do not back up' }));
    expect(create).toBeDisabled();
    await domEvents.click(data);
    expect(structure).not.toBeChecked();
    expect(data).toBeChecked();
    expect(
      within(dialog).getByText(
        'Selected records: approximately 2.1 KB before compression'
      )
    ).toBeInTheDocument();
    await domEvents.click(create);
    await waitFor(() =>
      expect(api.createSystemBackup).toHaveBeenCalledWith(
        'csrf-token',
        undefined,
        {
          backup_password: undefined,
          selection: {
            features: [{ feature_id: 'logs', structure: true, data: true }],
            include_file_bytes: false
          }
        }
      )
    );
  });

  test('includes explicitly selected file bytes while retaining the backup password', async () => {
    setOperations(['system_backups.create']);
    api.createSystemBackup.mockResolvedValue({
      backup_job_id: 'files-job',
      backup_set_id: backup.backup_set_id
    });
    api.getSystemBackupJobStatus.mockResolvedValue({
      status: 'queued',
      sealed_components: 0
    });
    await renderPanel();
    await domEvents.click(await screen.findByRole('button', { name: /Create backup/ }));
    await domEvents.click(await screen.findByText('Settings backup'));
    const dialog = await screen.findByRole('dialog');
    await domEvents.click(await within(dialog).findByRole('radio', { name: 'Structure' }));
    await domEvents.click(within(dialog).getByRole('radio', { name: 'Structure and data' }));
    await domEvents.click(within(dialog).getByRole('checkbox', {
        name: 'Include file bytes (optional)'
      }));
    await domEvents.change(within(dialog).getByPlaceholderText('Optional backup password'), { target: { value: 'archive-secret' } });
    await domEvents.click(within(dialog).getByRole('button', { name: /Create backup/ }));
    await waitFor(() =>
      expect(api.createSystemBackup).toHaveBeenCalledWith(
        'csrf-token',
        undefined,
        {
          backup_password: 'archive-secret',
          selection: {
            features: [{ feature_id: 'logs', structure: true, data: true }],
            include_file_bytes: true
          }
        }
      )
    );
  });

  test('requires explicit missing-plugin confirmation and completes selective restoration without offline polling', async () => {
    setOperations(backupRestoreGrants);
    const legacy = await api.preflightSystemRecovery();
    api.preflightSystemRecovery.mockResolvedValue({
      ...legacy,
      impact: { ...legacy.impact, database_replaced: false },
      selective: {
        failures: [],
        missing_plugins: ['example.plugin'],
        table_count: 2,
        row_count: 37
      }
    });
    api.reauthenticateSystemRecovery.mockResolvedValue({
      challenge_token: 'challenge'
    });
    api.createSystemRecoveryIntent.mockResolvedValue({
      status: 'succeeded',
      restart_required: true,
      recovery_job_id: 'selective-job'
    });
    await renderPanel();
    await openActions();
    await domEvents.click(await screen.findByText('Restore'));
    expect(await screen.findByText('example.plugin')).toBeInTheDocument();
    expect(
      screen.getByText('2 tables and 37 records will be imported.')
    ).toBeInTheDocument();
    expect(api.listSystemBackups).toHaveBeenCalledTimes(1);
    await domEvents.change(screen.getByPlaceholderText('Current password'), {
      target: { value: 'password' }
    });
    await domEvents.change(screen.getByPlaceholderText(backup.exact_backup_name), {
      target: { value: backup.exact_backup_name }
    });
    const confirm = screen.getByRole('button', {
      name: 'Confirm and import records'
    });
    expect(confirm).toBeDisabled();
    expect(api.reauthenticateSystemRecovery).not.toHaveBeenCalled();
    await domEvents.click(screen.getByRole('checkbox', {
        name: /I understand these plugins are missing/
      }));
    const refreshedBackupId = '0198f8e1-21e0-7000-8000-000000000002';
    api.listSystemBackups.mockResolvedValue({
      items: [
        backup,
        {
          ...backup,
          backup_set_id: refreshedBackupId,
          exact_backup_name: refreshedBackupId
        }
      ]
    });
    expect(screen.queryByText(refreshedBackupId)).not.toBeInTheDocument();
    await domEvents.click(confirm);
    expect(
      await screen.findByText('Records restored successfully')
    ).toBeInTheDocument();
    expect(await screen.findByText(refreshedBackupId)).toBeInTheDocument();
    expect(api.createSystemRecoveryIntent).toHaveBeenCalledWith(
      backup.backup_set_id,
      expect.objectContaining({
        confirm_missing_plugins: true,
        challenge_token: 'challenge'
      }),
      'csrf-token'
    );
    expect(
      screen.getByText(
        'Restart the server after recovery to load restored settings and plugin registrations.'
      )
    ).toBeInTheDocument();
    expect(api.getSystemRecoveryStatus).not.toHaveBeenCalled();
  });

  test('blocks selective schema failures even with password and exact name', async () => {
    setOperations(backupRestoreGrants);
    const legacy = await api.preflightSystemRecovery();
    api.preflightSystemRecovery.mockResolvedValue({
      ...legacy,
      selective: {
        failures: ['Required table is missing'],
        missing_plugins: [],
        table_count: 1,
        row_count: 2
      }
    });
    await renderPanel();
    await openActions();
    await domEvents.click(await screen.findByText('Restore'));
    expect(
      await screen.findByText('Required table is missing')
    ).toBeInTheDocument();
    await domEvents.change(screen.getByPlaceholderText('Current password'), {
      target: { value: 'password' }
    });
    await domEvents.change(screen.getByPlaceholderText(backup.exact_backup_name), {
      target: { value: backup.exact_backup_name }
    });
    expect(
      screen.getByRole('button', { name: 'Confirm and import records' })
    ).toBeDisabled();
    expect(api.reauthenticateSystemRecovery).not.toHaveBeenCalled();
  });

  test('keeps restore dangerous and projects server preflight and journal status', async () => {
    setOperations(backupRestoreGrants);
    api.reauthenticateSystemRecovery.mockResolvedValue({
      challenge_token: 'challenge',
      expires_at: '2026-08-12T08:05:00Z'
    });
    api.createSystemRecoveryIntent.mockResolvedValue({
      intent_id: 'intent',
      recovery_job_id: 'job-1',
      backup_set_id: backup.backup_set_id,
      status: 'preparing',
      expires_at: '2026-08-12T08:02:00Z'
    });
    api.getSystemRecoveryStatus.mockResolvedValue({
      phase: 'active',
      recovery_job_id: 'job-1',
      active_write_count: 0,
      started_at: '2026-08-12T08:00:00Z',
      target_backup_set_id: backup.backup_set_id,
      safety_backup_set_id: 'safe-1',
      plan_digest: 'b'.repeat(64),
      journal_state: 'restoring',
      journal_events: []
    });

    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    await openActions();
    await domEvents.click(await screen.findByText('Restore'));
    expect(await screen.findByText('Preflight passed')).toBeInTheDocument();
    expect(screen.getByText('Replace database')).toBeInTheDocument();
    expect(api.listSystemBackups).toHaveBeenCalledTimes(1);

    await domEvents.change(screen.getByPlaceholderText('Current password'), {
      target: { value: 'change-me' }
    });
    await domEvents.change(screen.getByPlaceholderText(backup.exact_backup_name), {
      target: { value: backup.exact_backup_name }
    });
    const confirm = screen.getByRole('button', {
      name: 'Confirm and prepare recovery'
    });
    expect(confirm).toHaveClass('ant-btn-dangerous');
    await domEvents.click(confirm);

    await waitFor(() =>
      expect(api.getSystemRecoveryStatus).toHaveBeenCalledWith('job-1')
    );
    expect(await screen.findByText('restoring')).toBeInTheDocument();
    expect(screen.getByText('safe-1')).toBeInTheDocument();
    expect(
      screen.getByText('Recovery was handed to the offline recovery workflow')
    ).toBeInTheDocument();
    expect(
      screen.queryByText('Records restored successfully')
    ).not.toBeInTheDocument();
    expect(api.listSystemBackups).toHaveBeenCalledTimes(1);
  });
  test('read grants retain details and download without enabling backup mutations', async () => {
    setOperations(['system_backups.list', 'system_backups.detail', 'system_backups.download', 'system_templates.export']);
    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    expect(screen.queryByRole('button', { name: /Create backup/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Application template$/ })).toBeEnabled();
    await domEvents.click(screen.getByText(backup.exact_backup_name));
    expect(await screen.findByText('Backup format and schema migration path are supported.')).toBeInTheDocument();
    await domEvents.click(screen.getByRole('button', { name: 'Close' }));
    await openActions();
    for (const name of ['Verify', 'Restore', 'Delete']) {
      expect(await screen.findByRole('menuitem', { name: new RegExp(`${name}$`) })).toHaveAttribute('aria-disabled', 'true');
    }
    expect(screen.getByRole('menuitem', { name: /Download$/ })).not.toHaveAttribute('aria-disabled', 'true');
    expect(api.verifySystemBackup).not.toHaveBeenCalled();
    expect(api.preflightSystemRecovery).not.toHaveBeenCalled();
    expect(api.deleteSystemBackup).not.toHaveBeenCalled();
  });

  test('a single delete operation does not enable verify, restore or create', async () => {
    setOperations(['system_backups.list', 'system_backups.delete']);
    await renderPanel();
    await screen.findByText(backup.exact_backup_name);
    expect(screen.getByRole('button', { name: /Create backup/ })).toBeDisabled();
    await openActions();
    expect(await screen.findByRole('menuitem', { name: /Delete$/ })).not.toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByRole('menuitem', { name: /Verify$/ })).toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByRole('menuitem', { name: /Restore$/ })).toHaveAttribute('aria-disabled', 'true');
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
  click: (...args: Parameters<typeof fireEvent.click>) => dispatch(() => fireEvent.click(...args)),
  change: (...args: Parameters<typeof fireEvent.change>) => dispatch(() => fireEvent.change(...args))
};

const mountedClients = new Set<QueryClient>();
afterEach(async () => {
  try {
    await waitFor(() => {
      for (const client of mountedClients) {
        expect(client.isFetching()).toBe(0);
        expect(client.isMutating()).toBe(0);
      }
    });
  } finally {
    cleanup();
    for (const client of mountedClients) client.clear();
    mountedClients.clear();
  }
});

function setOperations(permissions: readonly string[]) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-token',
    actor: { id: 'member', account: 'member', effective_display_role: 'member', current_workspace_id: 'workspace-1' },
    me: { id: 'member', account: 'member', email: '', phone: null, nickname: '', name: '', avatar_url: null, introduction: '', effective_display_role: 'member', policy_fingerprint: 'fixture-policy' }
  });
  seedAccessFixture(permissions);
}
