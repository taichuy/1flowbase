import { seedAccessFixture } from '../../../test/fixtures/console-access';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { beforeAll, beforeEach, describe, expect, test, vi } from 'vitest';

const authCenterApi = vi.hoisted(() => ({
  settingsAuthCenterOverviewQueryKey: ['settings', 'auth-center', 'overview'],
  fetchSettingsAuthCenterOverview: vi.fn(),
  updateSettingsAuthCenterLoginEntryEnabled: vi.fn(),
  updateSettingsAuthCenterLoginEntryConfig: vi.fn(),
  updateSettingsAuthCenterLoginEntryPublicUiBlock: vi.fn(),
  createSettingsAuthCenterLoginEntry: vi.fn(),
  copySettingsAuthCenterLoginEntry: vi.fn(),
  deleteSettingsAuthCenterLoginEntry: vi.fn(),
  reorderSettingsAuthCenterLoginEntries: vi.fn()
}));
const frontstageInterfaceCapabilities = vi.hoisted(() => ({
  useFrontstageInterfaceCapabilities: vi.fn(() => ({
    data: { items: [], adapter_ids: [], methods: [], total: 0 },
    loading: false,
    error: null
  }))
}));

vi.mock('../api/identity-access/auth-center', () => authCenterApi);
vi.mock('../../frontstage/hooks/use-frontstage-interface-capabilities', () => ({
  useFrontstageInterfaceCapabilities:
    frontstageInterfaceCapabilities.useFrontstageInterfaceCapabilities
}));
vi.mock('../../frontstage/api/interface-capabilities', () => ({
  fetchFrontstageInterfaceCapability: vi.fn()
}));
vi.mock('../../../shared/code-block/monaco-runtime', () => ({
  loadMonacoEditorModule: () => import('@monaco-editor/react')
}));

vi.mock('@monaco-editor/react', async () => {
  const { useEffect, useRef, useState } = await import('react');
  return {
    default: function MockMonacoEditor({
      beforeMount,
      onMount,
      path,
      value,
      onChange
    }: {
      beforeMount?: (monaco: unknown) => void;
      onMount?: (editor: unknown, monaco: unknown) => void;
      path?: string;
      value?: string;
      onChange?: (value: string) => void;
    }) {
      const pathRef = useRef(path);
      useEffect(() => {
        pathRef.current = path;
      }, [path]);
      const [mount] = useState(() => ({
        beforeMount,
        onMount,
        editor: {
          getModel: () => ({
            uri: {
              toString: () => pathRef.current ?? 'file:///auth-center/block.tsx'
            }
          })
        },
        monaco: {
          MarkerSeverity: { Error: 8 },
          editor: { setModelMarkers: vi.fn() },
          languages: {
            registerCompletionItemProvider: vi.fn(() => ({ dispose: vi.fn() })),
            typescript: {
              JsxEmit: { Preserve: 'preserve' },
              ModuleResolutionKind: { NodeJs: 'node-js' },
              ScriptTarget: { ES2022: 'es2022' },
              typescriptDefaults: {
                addExtraLib: vi.fn(() => ({ dispose: vi.fn() })),
                setCompilerOptions: vi.fn()
              }
            }
          }
        }
      }));
      // Monaco retains initial mount callbacks; prop updates do not remount it.
      const mounted = useRef(false);
      useEffect(() => {
        if (mounted.current) return;
        mounted.current = true;
        mount.beforeMount?.(mount.monaco);
        mount.onMount?.(mount.editor, mount.monaco);
      }, [mount]);
      return (
        <textarea
          aria-label="区块源码"
          value={value}
          onChange={(event) => onChange?.(event.target.value)}
        />
      );
    }
  };
});

import { AppProviders } from '../../../app/AppProviders';
import { loadApplicationI18nResources } from '../../../shared/i18n/app-i18n';
import { useAuthStore } from '../../../state/auth-store';
import { SettingsAuthCenterSection } from '../pages/settings-page/SettingsAuthCenterSection';

const managerOperations = [
  'auth_center.overview.view',
  'auth_center.login_entries.create',
  'auth_center.login_entries.delete',
  'auth_center.login_entries.enabled.update',
  'auth_center.login_entries.order',
  'update_auth_center_authenticator_config',
  'update_auth_center_authenticator_public_ui_block'
];

async function openPublicUiStudio(row: HTMLElement) {
  fireEvent.click(within(row).getByRole('button', { name: 'UI' }));
  // Let the real lazy studio resolve and register its window before querying it.
  await act(async () => {
    await vi.dynamicImportSettled();
  });
  return screen.findByRole('dialog', { name: 'TSX 编辑器' });
}

function authenticate(permissions = managerOperations) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: {
      id: 'user-1',
      account: 'member',
      effective_display_role: 'member',
      current_workspace_id: 'workspace-1'
    },
    me: {
      id: 'user-1',
      account: 'member',
      email: 'manager@example.com',
      phone: null,
      nickname: 'member',
      name: 'member',
      avatar_url: null,
      introduction: '',
      effective_display_role: 'member',
      policy_fingerprint: 'fixture-policy'
    }
  });
  seedAccessFixture(permissions);
}

const baseOverview = {
  default_login_entry_id: 'auth-password-local',
  supported_auth_types: ['password-local'],
  authentication_provider_templates: [
    { auth_type: 'password-local', display_name: 'Password' }
  ],
  login_entries: [
    {
      id: 'auth-password-local',
      auth_type: 'password-local',
      title: 'Password',
      enabled: true,
      is_builtin: true,
      sort_order: 0,
      public_ui_block: 'original password block',
      interface_path_prefixes: ['/api/public/'],
      public_variables: {
        title: 'Password',
        description: 'Local password authentication',
        enabled: true,
        self_registration_enabled: false
      },
      context_variables: [
        {
          group: 'configuration',
          label: 'Authenticator title',
          member_path: 'inputs.public_variables.title',
          schema: { type: 'string' }
        },
        {
          group: 'configuration',
          label: 'Description',
          member_path: 'inputs.public_variables.description',
          schema: { type: 'string' }
        },
        {
          group: 'configuration',
          label: 'Enabled',
          member_path: 'inputs.public_variables.enabled',
          schema: { type: 'boolean' }
        },
        {
          group: 'configuration',
          label: 'Allow self registration',
          member_path: 'inputs.public_variables.self_registration_enabled',
          schema: { type: 'boolean' }
        },
        {
          group: 'runtime',
          label: 'Authenticator ID',
          member_path: 'inputs.login_entry_id',
          schema: { type: 'string', format: 'uuid' }
        },
        {
          group: 'runtime',
          label: 'API',
          member_path: 'api',
          schema: { type: 'object' }
        }
      ],
      config_schema: [
        {
          key: 'title',
          label: 'Authenticator title',
          type: 'string',
          required: true
        },
        {
          key: 'description',
          label: 'Description',
          type: 'string',
          control: 'textarea'
        },
        {
          key: 'enabled',
          label: 'Enabled',
          type: 'boolean',
          control: 'switch'
        },
        {
          key: 'self_registration_enabled',
          label: 'Allow self registration',
          type: 'boolean',
          control: 'switch'
        }
      ],
      config_values: {
        title: 'Password',
        enabled: true,
        description: 'Local password authentication',
        self_registration_enabled: false,
        extension_config: {}
      }
    },
    {
      id: 'auth-staff-password',
      auth_type: 'password-local',
      title: 'Staff Password',
      enabled: false,
      is_builtin: false,
      sort_order: 10,
      public_ui_block: 'staff password block',
      interface_path_prefixes: ['/api/public/'],
      public_variables: {
        title: 'Staff Password',
        description: 'Staff login',
        enabled: false,
        self_registration_enabled: false
      },
      context_variables: [],
      config_schema: [
        {
          key: 'title',
          label: 'Authenticator title',
          type: 'string',
          required: true
        },
        {
          key: 'description',
          label: 'Description',
          type: 'string',
          control: 'textarea'
        },
        {
          key: 'enabled',
          label: 'Enabled',
          type: 'boolean',
          control: 'switch'
        },
        {
          key: 'self_registration_enabled',
          label: 'Allow self registration',
          type: 'boolean',
          control: 'switch'
        }
      ],
      config_values: {
        title: 'Staff Password',
        enabled: false,
        description: 'Staff login',
        self_registration_enabled: false,
        extension_config: {}
      }
    }
  ]
};

describe('SettingsAuthCenterSection lifecycle', () => {
  beforeAll(async () => {
    await loadApplicationI18nResources();
  });

  beforeEach(() => {
    vi.clearAllMocks();
    useAuthStore.getState().setAnonymous();
    authenticate();
    authCenterApi.fetchSettingsAuthCenterOverview.mockResolvedValue(
      baseOverview
    );
  });

  test.each([
    {
      operation: 'auth_center.overview.view',
      create: false,
      enabled: false,
      remove: false
    },
    {
      operation: 'auth_center.login_entries.create',
      create: true,
      enabled: false,
      remove: false
    },
    {
      operation: 'auth_center.login_entries.enabled.update',
      create: false,
      enabled: true,
      remove: false
    },
    {
      operation: 'auth_center.login_entries.delete',
      create: false,
      enabled: false,
      remove: true
    },
    {
      operation: 'update_auth_center_authenticator_config',
      create: false,
      enabled: false,
      remove: false
    }
  ])(
    'does not expand a single auth-center grant: $operation',
    async ({ operation, create, enabled, remove }) => {
      authenticate(['auth_center.overview.view', operation]);
      render(
        <AppProviders>
          <SettingsAuthCenterSection />
        </AppProviders>
      );
      const row = (await screen.findByText('Staff Password')).closest('tr')!;
      if (enabled) expect(within(row).getByRole('switch')).toBeEnabled();
      else expect(within(row).getByRole('switch')).toBeDisabled();
      const deleteButton = within(row).getByRole('button', { name: '删除' });
      if (remove) expect(deleteButton).toBeEnabled();
      else expect(deleteButton).toBeDisabled();
      if (create) expect(screen.getByRole('button', { name: '新增' })).toBeEnabled();
      else expect(screen.getByRole('button', { name: '新增' })).toBeDisabled();
      expect(within(row).getByRole('button', { name: '编辑' })).toBeEnabled();
      expect(within(row).getByRole('button', { name: 'UI' })).toBeEnabled();
      if (!enabled) fireEvent.click(within(row).getByRole('switch'));
      if (!remove) fireEvent.click(deleteButton);
      expect(
        authCenterApi.updateSettingsAuthCenterLoginEntryEnabled
      ).not.toHaveBeenCalled();
      expect(
        authCenterApi.deleteSettingsAuthCenterLoginEntry
      ).not.toHaveBeenCalled();
    }
  );

  test('keeps readonly configuration and UI source available while blocking saves and preview', async () => {
    authenticate(['auth_center.overview.view']);
    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );
    const row = (await screen.findByText('Password')).closest('tr')!;
    fireEvent.click(within(row).getByRole('button', { name: '编辑' }));
    const drawer = await screen.findByRole('dialog', { name: 'Password 配置' });
    expect(
      within(drawer).getByRole('button', { name: /^保\s*存$/ })
    ).toBeDisabled();
    fireEvent.click(within(drawer).getByRole('button', { name: /取\s*消/ }));
    const studio = await openPublicUiStudio(row);
    expect(
      await within(studio).findByRole(
        'textbox',
        { name: '区块源码' },
        { timeout: 5000 }
      )
    ).toHaveValue('original password block');
    expect(
      within(studio).getByRole('button', { name: /^保\s*存$/ })
    ).toBeDisabled();
    expect(
      within(studio).getByRole('button', { name: /运\s*行/ })
    ).toBeDisabled();
    expect(
      authCenterApi.updateSettingsAuthCenterLoginEntryConfig
    ).not.toHaveBeenCalled();
    expect(
      authCenterApi.updateSettingsAuthCenterLoginEntryPublicUiBlock
    ).not.toHaveBeenCalled();
  });

  test('updates enabled state in both directions from the table switches', async () => {
    authCenterApi.updateSettingsAuthCenterLoginEntryEnabled.mockImplementation(
      async (loginEntryId: string, input: { enabled: boolean }) => ({
        ...baseOverview.login_entries.find(
          (authenticator) => authenticator.id === loginEntryId
        ),
        enabled: input.enabled
      })
    );

    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    const passwordRow = (await screen.findByText('Password')).closest('tr');
    const staffPasswordRow = screen.getByText('Staff Password').closest('tr');
    expect(passwordRow).not.toBeNull();
    expect(staffPasswordRow).not.toBeNull();

    fireEvent.click(within(passwordRow!).getByRole('switch'));
    await waitFor(() => {
      expect(
        authCenterApi.updateSettingsAuthCenterLoginEntryEnabled
      ).toHaveBeenCalledWith(
        'auth-password-local',
        { enabled: false },
        'csrf-123'
      );
    });

    fireEvent.click(within(staffPasswordRow!).getByRole('switch'));
    await waitFor(() => {
      expect(
        authCenterApi.updateSettingsAuthCenterLoginEntryEnabled
      ).toHaveBeenCalledWith(
        'auth-staff-password',
        { enabled: true },
        'csrf-123'
      );
    });
  });

  test('creates a login entry with backend-supported auth types', async () => {
    authCenterApi.createSettingsAuthCenterLoginEntry.mockResolvedValue({
      ...baseOverview.login_entries[1],
      title: 'Customer Password',
      sort_order: 20
    });

    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    fireEvent.click(await screen.findByRole('button', { name: '新增' }));
    const dialog = await screen.findByRole('dialog', { name: '新建登录入口' });
    expect(within(dialog).getByText('Password')).toBeInTheDocument();
    expect(within(dialog).queryByLabelText('标识')).not.toBeInTheDocument();
    expect(within(dialog).queryByLabelText('排序值')).not.toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText('名称'), {
      target: { value: 'Customer Password' }
    });
    fireEvent.change(within(dialog).getByLabelText('说明'), {
      target: { value: 'Customer login' }
    });
    fireEvent.click(within(dialog).getByRole('button', { name: /^保\s*存$/ }));

    await waitFor(() => {
      expect(
        authCenterApi.createSettingsAuthCenterLoginEntry
      ).toHaveBeenCalledWith(
        {
          auth_type: 'password-local',
          title: 'Customer Password',
          description: 'Customer login',
          enabled: false,
          sort_order: 20
        },
        'csrf-123'
      );
    });
  });

  test('hides copy, drag-sorts, and deletes login_entries from table actions', async () => {
    authCenterApi.deleteSettingsAuthCenterLoginEntry.mockResolvedValue(
      undefined
    );
    authCenterApi.reorderSettingsAuthCenterLoginEntries.mockResolvedValue({
      ...baseOverview,
      login_entries: [
        baseOverview.login_entries[1],
        baseOverview.login_entries[0]
      ]
    });

    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    await screen.findByText('Staff Password');
    expect(screen.queryByText('auth-password-local')).not.toBeInTheDocument();
    expect(screen.queryByText('auth-staff-password')).not.toBeInTheDocument();
    expect(
      screen.queryByRole('columnheader', { name: '排序值' })
    ).not.toBeInTheDocument();
    expect(screen.queryByText('10')).not.toBeInTheDocument();
    expect(
      screen.getAllByRole('columnheader').map((header) => header.textContent)
    ).toEqual(['序号', '名称', '分类', '说明', '启用', '操作']);

    const staffRow = await screen.findByRole('row', {
      name: /Staff Password/
    });
    expect(within(staffRow).getByText('2')).toBeInTheDocument();
    expect(within(staffRow).getByText('Staff login')).toBeInTheDocument();
    expect(within(staffRow).getByText('password-local')).toBeInTheDocument();
    expect(
      within(staffRow).queryByRole('button', { name: '复制' })
    ).not.toBeInTheDocument();
    expect(
      within(staffRow).queryByRole('button', { name: '上移' })
    ).not.toBeInTheDocument();
    expect(
      within(staffRow).queryByRole('button', { name: '下移' })
    ).not.toBeInTheDocument();

    const passwordRow = await screen.findByRole('row', {
      name: /Local password authentication/
    });
    const dragHandle = within(staffRow).getByRole('button', {
      name: '拖拽排序登录入口 Staff Password'
    });
    const dataTransfer = {
      data: new Map<string, string>(),
      effectAllowed: '',
      dropEffect: '',
      setData(format: string, value: string) {
        this.data.set(format, value);
      },
      getData(format: string) {
        return this.data.get(format) ?? '';
      }
    };

    fireEvent.dragStart(dragHandle, { dataTransfer });
    fireEvent.dragOver(passwordRow, { dataTransfer });
    fireEvent.drop(passwordRow, { dataTransfer });
    await waitFor(() => {
      expect(
        authCenterApi.reorderSettingsAuthCenterLoginEntries
      ).toHaveBeenCalledWith(
        ['auth-staff-password', 'auth-password-local'],
        'csrf-123'
      );
    });

    fireEvent.click(within(staffRow).getByRole('button', { name: '删除' }));
    const confirmDeleteText = (await screen.findAllByText(/删\s*除/)).find(
      (element) => element.tagName === 'SPAN'
    );
    // Ant Design Popconfirm nests the OK text in a span inside the action button.

    const confirmDeleteButton = confirmDeleteText?.closest('button');
    expect(confirmDeleteButton).not.toBeNull();
    fireEvent.click(confirmDeleteButton as HTMLElement);
    await waitFor(() => {
      expect(
        authCenterApi.deleteSettingsAuthCenterLoginEntry
      ).toHaveBeenCalledWith('auth-staff-password', 'csrf-123');
    });
  });

  test('edits regular configuration separately from the public UI Block', async () => {
    authCenterApi.updateSettingsAuthCenterLoginEntryConfig.mockResolvedValue(
      baseOverview.login_entries[0]
    );
    authCenterApi.updateSettingsAuthCenterLoginEntryPublicUiBlock.mockResolvedValue(
      baseOverview.login_entries[0]
    );
    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    fireEvent.click(
      (await screen.findAllByRole('button', { name: '编辑' }))[0]
    );
    const dialog = await screen.findByRole('dialog', { name: 'Password 配置' });
    expect(
      within(dialog).queryByLabelText('Public authentication block')
    ).not.toBeInTheDocument();
    expect(within(dialog).queryByLabelText('区块源码')).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByLabelText('Allow self registration'));
    fireEvent.click(within(dialog).getByRole('button', { name: /^保\s*存$/ }));

    await waitFor(() =>
      expect(
        authCenterApi.updateSettingsAuthCenterLoginEntryConfig
      ).toHaveBeenCalledWith(
        'auth-password-local',
        {
          title: 'Password',
          enabled: true,
          description: 'Local password authentication',
          self_registration_enabled: true,
          extension_config: {}
        },
        'csrf-123'
      )
    );

    const passwordRow = await screen.findByRole('row', {
      name: /Local password authentication/
    });
    const uiDialog = await openPublicUiStudio(passwordRow);
    expect(uiDialog).toHaveClass('frontstage-jsx-studio--window');
    expect(uiDialog.closest('.ant-drawer')).toBeNull();
    expect(
      within(uiDialog).getByRole('button', { name: /重\s*置/ })
    ).toBeDisabled();
    expect(
      within(uiDialog).getByRole('button', { name: '最大化窗口' })
    ).toBeEnabled();
    expect(
      within(uiDialog).getByRole('button', { name: '关闭' })
    ).toBeEnabled();
    expect(
      within(uiDialog)
        .getAllByRole('button')
        .map((button) => button.getAttribute('aria-label'))
    ).toEqual(
      expect.arrayContaining([
        '代码',
        '接口',
        '变量',
        '组件',
        '区块设置',
        '预览'
      ])
    );
    fireEvent.click(within(uiDialog).getByRole('button', { name: '接口' }));
    expect(within(uiDialog).getByText('接口连接器')).toBeInTheDocument();
    expect(
      frontstageInterfaceCapabilities.useFrontstageInterfaceCapabilities
    ).toHaveBeenLastCalledWith(
      'workspace-1',
      expect.objectContaining({ path_prefixes: ['/api/public/'] })
    );
    fireEvent.click(within(uiDialog).getByRole('button', { name: '变量' }));
    expect(
      within(uiDialog).getByText(
        'ctx.inputs.public_variables.self_registration_enabled'
      )
    ).toBeInTheDocument();
    expect(
      within(uiDialog).getByText('Allow self registration')
    ).toBeInTheDocument();
    fireEvent.click(within(uiDialog).getByRole('button', { name: '代码' }));
    const blockEditor = await within(uiDialog).findByRole(
      'textbox',
      { name: '区块源码' },
      { timeout: 5000 }
    );
    expect(blockEditor).toHaveValue('original password block');
    fireEvent.change(blockEditor, { target: { value: 'custom saved block' } });
    expect(
      within(uiDialog).getByRole('button', { name: /重\s*置/ })
    ).toBeEnabled();
    fireEvent.click(within(uiDialog).getByRole('button', { name: /^保\s*存$/ }));

    await waitFor(() =>
      expect(
        authCenterApi.updateSettingsAuthCenterLoginEntryPublicUiBlock
      ).toHaveBeenCalledWith(
        'auth-password-local',
        { public_ui_block: 'custom saved block' },
        'csrf-123'
      )
    );
  });

  test('AC-014 shows the backend reason when public UI saving fails', async () => {
    authCenterApi.updateSettingsAuthCenterLoginEntryPublicUiBlock.mockRejectedValue(
      new Error('invalid input: public_ui_block')
    );
    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    const passwordRow = await screen.findByRole('row', {
      name: /Local password authentication/
    });
    const uiDialog = await openPublicUiStudio(passwordRow);
    const blockEditor = await within(uiDialog).findByRole(
      'textbox',
      { name: '区块源码' },
      { timeout: 5000 }
    );
    fireEvent.change(blockEditor, { target: { value: 'invalid draft' } });
    fireEvent.click(within(uiDialog).getByRole('button', { name: /^保\s*存$/ }));

    expect(
      await within(uiDialog).findByText('invalid input: public_ui_block')
    ).toBeInTheDocument();
  });

  test('AC-020 shows one backend error when configuration saving fails', async () => {
    authCenterApi.updateSettingsAuthCenterLoginEntryConfig.mockRejectedValue(
      new Error('invalid input: extension_config')
    );
    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    fireEvent.click(
      (await screen.findAllByRole('button', { name: '编辑' }))[0]
    );
    const dialog = await screen.findByRole('dialog', { name: 'Password 配置' });
    fireEvent.click(within(dialog).getByRole('button', { name: /^保\s*存$/ }));

    expect(
      await within(dialog).findAllByText('invalid input: extension_config')
    ).toHaveLength(1);
  });

  test('prefills empty external public_origin from window origin, previews per-entry callback_url and excludes read_only fields on save', async () => {
    const githubEntry = {
      id: '0193a800-0000-7000-8000-000000000099',
      auth_type: '1flowbase/github-login',
      title: 'GitHub',
      enabled: false,
      is_builtin: false,
      sort_order: 10,
      public_ui_block: 'export default function Block() { return null; }',
      interface_path_prefixes: ['/api/public/'],
      public_variables: {},
      context_variables: [],
      config_schema: [
        { key: 'title', label: 'Authenticator title', type: 'string', required: true },
        { key: 'description', label: 'Description', type: 'string', control: 'textarea' },
        { key: 'enabled', label: 'Enabled', type: 'boolean', control: 'switch' },
        { key: 'public_origin', label: '公网访问地址', type: 'string', required: true },
        {
          key: 'callback_url',
          label: '回调地址',
          type: 'string',
          read_only: true,
          value_template: '{{public_origin}}/api/public/auth/entries/{{id}}/callback'
        },
        { key: 'client_id', label: '客户端ID', type: 'string', required: true }
      ],
      config_values: {
        title: 'GitHub',
        enabled: false,
        description: null,
        self_registration_enabled: false,
        extension_config: {}
      },
      configured_secret_keys: []
    };
    authCenterApi.fetchSettingsAuthCenterOverview.mockResolvedValue({
      ...baseOverview,
      supported_auth_types: ['password-local', '1flowbase/github-login'],
      login_entries: [...baseOverview.login_entries, githubEntry]
    });
    authCenterApi.updateSettingsAuthCenterLoginEntryConfig.mockResolvedValue(githubEntry);

    render(
      <AppProviders>
        <SettingsAuthCenterSection />
      </AppProviders>
    );

    const githubRow = await screen.findByRole('row', { name: /GitHub/ });
    fireEvent.click(within(githubRow).getByRole('button', { name: '编辑' }));
    const dialog = await screen.findByRole('dialog', { name: 'GitHub 配置' });

    const originInput = within(dialog).getByLabelText('公网访问地址');
    const callbackInput = within(dialog).getByLabelText('回调地址');
    expect(originInput).toHaveValue(window.location.origin);
    expect(callbackInput).toHaveValue(
      `${window.location.origin}/api/public/auth/entries/0193a800-0000-7000-8000-000000000099/callback`
    );

    fireEvent.change(originInput, {
      target: { value: 'https://1flowbase2demo.taichuy.com/' }
    });
    fireEvent.change(within(dialog).getByLabelText('客户端ID'), {
      target: { value: 'gh-client-123' }
    });
    await waitFor(() =>
      expect(callbackInput).toHaveValue(
        'https://1flowbase2demo.taichuy.com/api/public/auth/entries/0193a800-0000-7000-8000-000000000099/callback'
      )
    );

    fireEvent.click(within(dialog).getByRole('button', { name: /^保\s*存$/ }));
    await waitFor(() =>
      expect(authCenterApi.updateSettingsAuthCenterLoginEntryConfig).toHaveBeenCalledWith(
        '0193a800-0000-7000-8000-000000000099',
        {
          title: 'GitHub',
          enabled: false,
          description: null,
          self_registration_enabled: false,
          extension_config: {
            public_origin: 'https://1flowbase2demo.taichuy.com/',
            client_id: 'gh-client-123'
          }
        },
        'csrf-123'
      )
    );
  });
});
