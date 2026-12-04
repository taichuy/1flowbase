import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import '../../../../test/fixtures/rc-util-unique-ids';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor
} from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { appI18n } from '../../../../shared/i18n/app-i18n';
import { DataModelFormDrawer } from '../../components/data-models/DataModelFormDrawer';
import { fetchSettingsFileStorages } from '../../api/file-management';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';

vi.mock('../../api/file-management', () => ({
  fetchSettingsFileStorages: vi.fn()
}));
const template = (template_code: string) => ({
  template_provider: 'core',
  template_code,
  template_version: 'v1',
  summary: template_code,
  description: '',
  system_fields: []
});
beforeEach(() => {
  vi.clearAllMocks();
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf',
    actor: {
      id: 'member',
      account: 'member',
      effective_display_role: 'member',
      current_workspace_id: 'workspace-1'
    },
    me: null
  });
  seedAccessFixture(['model_definitions.create', 'file_storages.list']);
  vi.mocked(fetchSettingsFileStorages).mockResolvedValue([
    {
      id: 'storage-1',
      code: 'archive',
      title: '归档存储',
      driver_type: 'local',
      enabled: true,
      is_default: false,
      health_status: 'ready',
      last_health_error: null,
      config_json: {},
      rule_json: {}
    },
    {
      id: 'storage-retired',
      code: 'retired',
      title: '停用存储',
      driver_type: 'local',
      enabled: false,
      is_default: false,
      health_status: 'ready',
      last_health_error: null,
      config_json: {},
      rule_json: {}
    }
  ]);
});
afterEach(async () => {
  cleanup();
  await act(async () => {
    resetAuthStore();
  });
});

async function form() {
  const onCreate = vi.fn();
  await renderSettled(
    <DataModelFormDrawer
      open
      mode="create"
      model={null}
      source={null}
      compatibleTemplates={[template('general'), template('file')]}
      templatesLoading={false}
      templatesError={null}
      saving={false}
      onClose={vi.fn()}
      onCreate={onCreate}
      onUpdate={vi.fn()}
    />
  );
  await mouseDown(screen.getByRole('combobox', { name: 'Data Model 模板' }));
  await click(await screen.findByText('文件表'));
  await change(screen.getByLabelText('标题'), {
    target: { value: '资料' }
  });
  await change(screen.getByLabelText('Code'), {
    target: { value: 'documents' }
  });
  return onCreate;
}

test('file template sends null for following the default storage', async () => {
  const onCreate = await form();
  expect(await screen.findByText('跟随默认存储')).toBeInTheDocument();
  await click(screen.getByRole('button', { name: '创建' }));
  await waitFor(() =>
    expect(onCreate).toHaveBeenCalledWith(
      expect.objectContaining({
        template_code: 'file',
        bound_storage_id: null,
        code: 'documents'
      })
    )
  );
});
test('file template passes the selected storage ID without changing its field name', async () => {
  const onCreate = await form();
  await waitFor(() => expect(fetchSettingsFileStorages).toHaveBeenCalled());
  await mouseDown(screen.getByRole('combobox', { name: '绑定存储' }));
  const archive = await screen.findByText('归档存储 (archive)');
  expect(screen.queryByText('停用存储 (retired)')).not.toBeInTheDocument();
  await click(archive);
  await click(screen.getByRole('button', { name: '创建' }));
  await waitFor(() =>
    expect(onCreate).toHaveBeenCalledWith(
      expect.objectContaining({
        template_code: 'file',
        bound_storage_id: 'storage-1'
      })
    )
  );
});

test('loading storage choices preserves title and code already entered by the user', async () => {
  let resolveStorages!: (
    items: Awaited<ReturnType<typeof fetchSettingsFileStorages>>
  ) => void;
  vi.mocked(fetchSettingsFileStorages).mockReturnValue(
    new Promise((resolve) => {
      resolveStorages = resolve;
    })
  );
  const onCreate = await form();
  await act(async () => {
    resolveStorages([]);
  });
  expect(screen.getByLabelText('标题')).toHaveValue('资料');
  expect(screen.getByLabelText('Code')).toHaveValue('documents');
  await click(screen.getByRole('button', { name: '创建' }));
  await waitFor(() =>
    expect(onCreate).toHaveBeenCalledWith(
      expect.objectContaining({
        title: '资料',
        code: 'documents',
        bound_storage_id: null
      })
    )
  );
});

test('changing language relabels the open file draft without rediscovery or losing its storage binding', async () => {
  const initialLanguage = appI18n.language;
  try {
    const onCreate = await form();
    await mouseDown(screen.getByRole('combobox', { name: '绑定存储' }));
    await click(await screen.findByText('归档存储 (archive)'));
    await act(async () => {
      await appI18n.changeLanguage('en_US');
    });
    expect(
      screen.getByRole('combobox', { name: 'Bind storage' })
    ).toBeVisible();
    expect(
      screen.queryByRole('combobox', { name: '绑定存储' })
    ).not.toBeInTheDocument();
    expect(screen.getByLabelText('Code')).toHaveValue('documents');
    await click(screen.getByRole('button', { name: /^create$/i }));
    await waitFor(() =>
      expect(onCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: '资料',
          code: 'documents',
          template_code: 'file',
          bound_storage_id: 'storage-1'
        })
      )
    );
    expect(fetchSettingsFileStorages).toHaveBeenCalledTimes(1);
  } finally {
    await act(async () => {
      await appI18n.changeLanguage(initialLanguage);
    });
  }
});

async function renderSettled(...args: Parameters<typeof render>) {
  let view!: ReturnType<typeof render>;
  await act(async () => {
    view = render(...args);
  });
  return view;
}
async function click(...args: Parameters<typeof fireEvent.click>) {
  await act(async () => {
    fireEvent.click(...args);
  });
}
async function change(...args: Parameters<typeof fireEvent.change>) {
  await act(async () => {
    fireEvent.change(...args);
  });
}
async function mouseDown(...args: Parameters<typeof fireEvent.mouseDown>) {
  await act(async () => {
    fireEvent.mouseDown(...args);
  });
}
