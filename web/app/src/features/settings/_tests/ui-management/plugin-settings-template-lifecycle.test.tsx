import {
  QueryClient,
  QueryClientProvider,
  useQueryClient
} from '@tanstack/react-query';
import {
  render,
  act,
  cleanup,
  screen,
  waitFor,
  fireEvent,
  within
} from '@testing-library/react';
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  test,
  vi
} from 'vitest';

const compile = vi.hoisted(() => vi.fn());
const fetchCurrentMe = vi.hoisted(() => vi.fn());
vi.mock('../../../auth/api/session', async (original) => ({
  ...(await original<typeof import('../../../auth/api/session')>()),
  fetchCurrentMe
}));
const api = vi.hoisted(() => ({
  fetchConsolePluginSettingsPage: vi.fn(),
  grantConsolePluginSettingsOrigin: vi.fn(),
  fetchConsoleUiTemplates: vi.fn(),
  updateConsoleUiTemplate: vi.fn(),
  listConsoleInstalledExtensions: vi.fn(),
  enableConsoleInstalledExtension: vi.fn()
}));
vi.mock('@1flowbase/api-client', async (original) => ({
  ...(await original<typeof import('@1flowbase/api-client')>()),
  ...api
}));
// Replace the worker transport and module inventory; the actual compiler,
// preparation, evaluation and production portal execute the published source.
vi.mock(
  '../../../../shared/code-block/native-react-compiler-browser',
  async () => {
    const { compileNativeReactComponent } =
      await import('@1flowbase/page-runtime');
    return {
      compileNativeReactComponentInBrowser: async ({
        source,
        moduleDefinitions
      }: {
        source: string;
        moduleDefinitions: unknown;
      }) => {
        compile(source);
        return compileNativeReactComponent(source, moduleDefinitions);
      }
    };
  }
);
vi.mock('../../../frontstage/lib/native-modules/registry', async () => {
  const { createNativeReactModuleRegistry } =
    await import('@1flowbase/page-runtime');
  const jsxRuntime = await import('react/jsx-runtime');
  return {
    FRONTSTAGE_NATIVE_REACT_MODULE_DEFINITIONS: [
      { module_source: 'react/jsx-runtime', exports: Object.keys(jsxRuntime) }
    ],
    createFrontstageNativeReactModuleRegistry: () =>
      createNativeReactModuleRegistry([
        {
          module_source: 'react/jsx-runtime',
          exports: Object.keys(jsxRuntime),
          load: async () => ({ module: jsxRuntime })
        }
      ])
  };
});

vi.mock('@tanstack/react-router', async (original) => ({
  ...(await original<typeof import('@tanstack/react-router')>()),
  useNavigate: () => vi.fn()
}));
vi.mock('../../../frontstage/hooks/use-frontstage-block-catalog', () => ({
  useFrontstageBlockCatalog: () => ({ items: [], loading: false })
}));
vi.mock(
  '../../../frontstage/components/jsx-studio/JsxStudioResourcePanel',
  () => ({ JsxStudioResourcePanel: () => null })
);
vi.mock('../../../frontstage/components/jsx-studio/JsxStudioRunPanel', () => ({
  JsxStudioRunPanel: () => null
}));
vi.mock('../../../../shared/code-block/BlockSourceStudio', () => ({
  BlockSourceStudio: (props: {
    editorHeader?: import('react').ReactNode;
    source: string;
    onChange(source: string): void;
    onSave(): void;
    renderResource(section: 'configuration'): import('react').ReactNode;
  }) => (
    <section>
      {props.editorHeader}
      {props.renderResource('configuration')}
      <textarea
        aria-label="Template source"
        value={props.source}
        onChange={(event) => props.onChange(event.target.value)}
      />
      <button onClick={props.onSave}>Save source</button>
    </section>
  )
}));

import { App } from 'antd';
import {
  appI18n as i18n,
  loadApplicationI18nResources
} from '../../../../shared/i18n/app-i18n';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../../state/navigation-query-scope';
import { pluginSettingsPageQueryOptions } from '../../api/ui-management';
import { CodeTemplatesTab } from '../../components/ui-management/CodeTemplatesTab';
import { SettingsExtensionCenterSection } from '../../pages/settings-page/SettingsExtensionCenterSection';
import { PluginSettingsPage } from '../../pages/settings-page/PluginSettingsPage';
import { settingsSectionItemsFromConsoleNavigation } from '../../lib/settings-sections';

const rootScope = {
  user_id: 'user-1',
  current_workspace_id: 'workspace-1',
  effective_display_role: 'root',
  policy_fingerprint: 'fixture-policy'
};
const rootMe = {
  id: rootScope.user_id,
  account: 'root',
  email: '',
  phone: null,
  nickname: 'Root',
  name: 'Root',
  avatar_url: null,
  introduction: '',
  effective_display_role: rootScope.effective_display_role,
  policy_fingerprint: rootScope.policy_fingerprint
};
const page = {
  render_mode: 'native_trusted',
  access_scope: rootScope,
  permissions: [],
  route_id: 'plugin.acme.preferences',
  feature_id: 'acme.preferences',
  template_id: 'template-1',
  provider_code: 'acme',
  contribution_code: 'preferences',
  source:
    'export default function Settings() { return <h1>Published preferences</h1>; }',
  language: 'tsx',
  revision: 2,
  applied_plugin_version: '1.0.0',
  overwrite_on_plugin_upgrade: true,
  code_modules: []
};
async function renderSurface(
  children: import('react').ReactNode,
  client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false }
    }
  })
) {
  return renderSettled(
    <App>
      <QueryClientProvider client={client}>
        <ObserveQueries />
        {children}
      </QueryClientProvider>
    </App>
  );
}
async function renderPage(route_id = page.route_id) {
  return renderSurface(<PluginSettingsPage route_id={route_id} />);
}

describe('AC-009/012 plugin settings published page', () => {
  beforeAll(loadApplicationI18nResources);
  beforeEach(async () => {
    vi.clearAllMocks();
    await i18n.changeLanguage('en_US');
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf-123',
      actor: {
        id: 'user-1',
        account: 'root',
        effective_display_role: 'root',
        current_workspace_id: 'workspace-1'
      },
      me: rootMe
    });
  });
  afterEach(cleanupSurface);
  test.each(['restricted', undefined, 'unknown'])('refuses %s before preparation even for Root', async (render_mode) => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue({ ...page, render_mode });
    await renderPage();
    expect(await screen.findByText(/Same-origin execution blocked/)).toBeTruthy();
    expect(compile).not.toHaveBeenCalled();
    expect(screen.queryByTestId('plugin-settings-page')).toBeNull();
    expect(api.grantConsolePluginSettingsOrigin).not.toHaveBeenCalled();
  });
  test('a successful grant alone never upgrades a restricted response', async () => {
    const origin_grant = { installation_id: 'installation', resource_scope: 'workspace' };
    api.fetchConsolePluginSettingsPage.mockResolvedValue({ ...page, render_mode: 'restricted', origin_grant });
    api.grantConsolePluginSettingsOrigin.mockResolvedValue(undefined);
    await renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Review access' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Allow same-origin execution' }));
    await waitFor(() => expect(api.fetchConsolePluginSettingsPage).toHaveBeenCalledTimes(2));
    expect(await screen.findByText(/Same-origin execution blocked/)).toBeTruthy();
    expect(compile).not.toHaveBeenCalled();
    expect(screen.queryByTestId('plugin-settings-page')).toBeNull();
  });
  test('only mounts after explicit confirmation and a fresh trusted response', async () => {
    const origin_grant = { installation_id: 'installation', resource_scope: 'system' };
    api.fetchConsolePluginSettingsPage.mockResolvedValueOnce({ ...page, render_mode: 'restricted', origin_grant }).mockResolvedValue(page);
    api.grantConsolePluginSettingsOrigin.mockResolvedValue(undefined);
    await renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Review access' }));
    expect(api.grantConsolePluginSettingsOrigin).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: 'Allow same-origin execution' }));
    await screen.findByTestId('plugin-settings-page');
    expect(api.grantConsolePluginSettingsOrigin).toHaveBeenCalledWith(origin_grant, page.feature_id, 'csrf-123');
    expect(api.fetchConsolePluginSettingsPage).toHaveBeenCalledTimes(2);
  });
  test('mounts the plugin settings container in viewport fill mode so overflow scrolls inside the surface body', async () => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue(page);
    await renderPage();
    expect(screen.getByTestId('settings-section-surface')).toHaveClass(
      'settings-section-surface--fill'
    );
  });
  test('does not execute a cached trusted page after revocation', async () => {
    const client = new QueryClient();
    const options = pluginSettingsPageQueryOptions(
      page.route_id,
      selectNavigationQueryScope(useAuthStore.getState())
    );
    client.setQueryData(options.queryKey, page);
    api.fetchConsolePluginSettingsPage.mockResolvedValue({ ...page, render_mode: 'restricted' });
    await renderSurface(<PluginSettingsPage route_id={page.route_id} />, client);
    expect(await screen.findByText(/Same-origin execution blocked/)).toBeTruthy();
    expect(compile).not.toHaveBeenCalled();
    expect(screen.queryByTestId('plugin-settings-page')).toBeNull();
  });
  test('revalidates before reusing an already prepared epoch and recompiles new revisions and versions', async () => {
    const current = { ...page, route_id: 'plugin.acme.prepared-cache' };
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Infinity } }
    });
    const options = pluginSettingsPageQueryOptions(
      current.route_id,
      selectNavigationQueryScope(useAuthStore.getState())
    );
    api.fetchConsolePluginSettingsPage.mockResolvedValue(current);
    client.setQueryData(options.queryKey, current);
    const mount = () =>
      render(
        <App>
          <QueryClientProvider client={client}>
            <PluginSettingsPage route_id={current.route_id} />
          </QueryClientProvider>
        </App>
      );
    const contents = () =>
      screen.getByTestId('plugin-settings-page').shadowRoot?.textContent;
    const { unmount: unmountFirst } = mount();
    await waitFor(() => expect(contents()).toContain('Published preferences'));
    expect(compile).toHaveBeenCalledTimes(1);
    unmountFirst();

    const { container, unmount: unmountSecond } = mount();
    expect(container.querySelector('.ant-spin')).toBeNull();
    await waitFor(() => expect(contents()).toContain('Published preferences'));
    expect(compile).toHaveBeenCalledTimes(1);
    unmountSecond();

    const revised = { ...current, revision: 3 };
    api.fetchConsolePluginSettingsPage.mockResolvedValue(revised);
    client.setQueryData(options.queryKey, revised);
    const { unmount: unmountRevision } = mount();
    await waitFor(() => expect(contents()).toContain('Published preferences'));
    expect(compile).toHaveBeenCalledTimes(2);
    unmountRevision();

    const upgraded = { ...revised, applied_plugin_version: '1.1.0' };
    api.fetchConsolePluginSettingsPage.mockResolvedValue(upgraded);
    client.setQueryData(options.queryKey, upgraded);
    mount();
    await waitFor(() => expect(contents()).toContain('Published preferences'));
    expect(compile).toHaveBeenCalledTimes(3);
  });
  test('publishes the active language and updates mounted plugins without a user locale preference', async () => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue({
      ...page,
      source:
        'export default function Settings({ctx}) { return <h1>{ctx.ui.locale}</h1>; }'
    });
    await renderPage();
    const text = () =>
      screen.getByTestId('plugin-settings-page').shadowRoot?.textContent;
    await waitFor(() => expect(text()).toContain('en_US'));
    await act(async () => {
      await i18n.changeLanguage('zh_Hans');
    });
    await waitFor(() => expect(text()).toContain('zh_Hans'));
    await act(async () => {
      await i18n.changeLanguage('en_US');
    });
    await waitFor(() => expect(text()).toContain('en_US'));
  });
  test('retains the registered route identity rather than deriving plugin ownership from the URL', () => {
    expect(
      settingsSectionItemsFromConsoleNavigation({
        route_definitions: [
          {
            route_id: page.route_id,
            surface_key: 'unrelated',
            path: '/settings/preferences'
          }
        ],
        navigation_items: [
          {
            route_id: page.route_id,
            parent_item_id: 'settings',
            label_key: 'preferences',
            navigation_slot: 'settings',
            order: 1
          }
        ]
      })
    ).toEqual([
      {
        route_id: page.route_id,
        key: 'preferences',
        label_key: 'preferences',
        to: '/settings/preferences'
      }
    ]);
  });
  test.each([
    { role: 'member', permissions: ['ssh.hosts.list'], enabled: false },
    { role: 'member', permissions: ['ssh.hosts.create'], enabled: true },
    { role: 'root', permissions: [], enabled: true }
  ])(
    'projects immutable operation hints for $role: $permissions without API capabilities',
    async ({ role, permissions, enabled }) => {
      useAuthStore.getState().setAuthenticated({
        csrfToken: 'csrf-123',
        actor: {
          id: 'user-1',
          account: role,
          effective_display_role: role,
          current_workspace_id: 'workspace-1'
        },
        me: {
          id: 'user-1',
          account: role,
          email: 'member@example.com',
          phone: null,
          nickname: 'Member',
          name: 'Member',
          avatar_url: null,
          introduction: '',
          effective_display_role: role,
          policy_fingerprint: 'fixture-policy'
        }
      });
      api.fetchConsolePluginSettingsPage.mockResolvedValue({
        ...page,
        access_scope: { ...rootScope, effective_display_role: role },
        permissions,
        source: `
      export default function Settings({ctx}) {
        const canCreate = ctx.currentUser?.isRoot || ctx.currentUser?.permissions?.includes('ssh.hosts.create');
        const immutable = Object.isFrozen(ctx.currentUser) && Array.isArray(ctx.currentUser.permissions) && Object.isFrozen(ctx.currentUser.permissions);
        return <section><p>{immutable ? 'immutable identity' : 'mutable identity'}</p>
          <button disabled={!canCreate} onClick={() => ctx.api.post('/api/console/managed-services/ssh/hosts').catch(() => ctx.root.host.setAttribute('data-api-denied', 'true'))}>Create host</button>
        </section>;
      }
    `
      });
      await renderPage();
      const host = await screen.findByTestId('plugin-settings-page');
      await waitFor(() =>
        expect(host.shadowRoot?.textContent).toContain('immutable identity')
      );
      const button = host.shadowRoot!.querySelector('button')!;
      expect(button).toHaveProperty('disabled', !enabled);
      if (enabled) {
        await act(async () => fireEvent.click(button));
        await waitFor(() =>
          expect(host).toHaveAttribute('data-api-denied', 'true')
        );
      }
    }
  );

  test('does not mount page data served to a different principal', async () => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue({
      ...page,
      access_scope: { ...rootScope, user_id: 'another-user' }
    });
    await renderPage();
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.queryByTestId('plugin-settings-page')).not.toBeInTheDocument();
    expect(compile).not.toHaveBeenCalled();
  });

  test('does not mount an unexpected route even under the same policy', async () => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue({ ...page, route_id: 'other' });
    await renderPage();
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(compile).not.toHaveBeenCalled();
  });

  test('does not mount stale hints for the same actor when the current policy disagrees', async () => {
    fetchCurrentMe.mockResolvedValue(rootMe);
    api.fetchConsolePluginSettingsPage.mockResolvedValue({
      ...page,
      access_scope: { ...rootScope, policy_fingerprint: 'old-policy' }
    });
    await renderPage();
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(compile).not.toHaveBeenCalled();
  });

  test('loads a changed policy only after verifying and rebinding the actor scope', async () => {
    fetchCurrentMe.mockResolvedValue({ ...rootMe, policy_fingerprint: 'new-policy' });
    api.fetchConsolePluginSettingsPage.mockResolvedValue({
      ...page,
      access_scope: { ...rootScope, policy_fingerprint: 'new-policy' }
    });
    await renderPage();
    await waitFor(() => expect(screen.getByTestId('plugin-settings-page').shadowRoot?.textContent)
      .toContain('Published preferences'));
    expect(fetchCurrentMe).toHaveBeenCalledOnce();
    expect(api.fetchConsolePluginSettingsPage).toHaveBeenCalledTimes(2);
    expect(compile).toHaveBeenCalledOnce();
  });

  test('compiles and renders the authorized published source through the actual portal', async () => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue(page);
    await renderPage();
    await waitFor(() => {
      expect(
        screen.getByTestId('plugin-settings-page').shadowRoot?.textContent
      ).toContain('Published preferences');
    });
    expect(api.fetchConsolePluginSettingsPage).toHaveBeenCalledWith(
      page.route_id,
      undefined,
      expect.any(AbortSignal)
    );
  });
  test('does not let a late response from a previous route replace the current page', async () => {
    let resolvePrevious!: (value: typeof page) => void;
    let previousSignal: AbortSignal | undefined;
    api.fetchConsolePluginSettingsPage.mockImplementation((route_id, _base, signal) =>
      route_id === 'previous'
        ? new Promise((resolve) => {
            previousSignal = signal;
            resolvePrevious = resolve;
          })
        : Promise.resolve(page)
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } }
    });
    const view = await renderSettled(
      <App>
        <QueryClientProvider client={client}>
          <ObserveQueries />
          <PluginSettingsPage route_id="previous" />
        </QueryClientProvider>
      </App>
    );
    await waitFor(() =>
      expect(api.fetchConsolePluginSettingsPage).toHaveBeenCalledWith(
        'previous',
        undefined,
        expect.any(AbortSignal)
      )
    );
    view.rerender(
      <App>
        <QueryClientProvider client={client}>
          <ObserveQueries />
          <PluginSettingsPage route_id={page.route_id} />
        </QueryClientProvider>
      </App>
    );
    await waitFor(() =>
      expect(
        screen.getByTestId('plugin-settings-page').shadowRoot?.textContent
      ).toContain('Published preferences')
    );
    await act(async () => {
      resolvePrevious({
        ...page,
        route_id: 'previous',
        source: 'export default () => <p>Old route</p>'
      });
    });
    expect(previousSignal?.aborted).toBe(true);
    expect(client.getQueryData(pluginSettingsPageQueryOptions(
      'previous', selectNavigationQueryScope(useAuthStore.getState())
    ).queryKey)).toBeUndefined();
    expect(
      screen.getByTestId('plugin-settings-page').shadowRoot?.textContent
    ).toContain('Published preferences');
    expect(
      screen.getByTestId('plugin-settings-page').shadowRoot?.textContent
    ).not.toContain('Old route');
  });
  test('cold navigation and a failed read can recover without reloading the console', async () => {
    let fail!: () => void;
    api.fetchConsolePluginSettingsPage.mockImplementationOnce(() =>
      new Promise((_, reject) => { fail = () => reject(new TypeError('disconnected')); })
    ).mockResolvedValue(page);
    await renderPage();
    expect(await screen.findByText('Loading plugin settings…')).toBeInTheDocument();
    await act(async () => fail());
    await click(await screen.findByRole('button', { name: 'Reload plugin settings' }));
    await waitFor(() => expect(screen.getByTestId('plugin-settings-page').shadowRoot?.textContent).toContain('Published preferences'));
    expect(api.fetchConsolePluginSettingsPage).toHaveBeenCalledTimes(2);
  });
  test('reports invalid published source as an error rather than exposing source or diagnostics', async () => {
    api.fetchConsolePluginSettingsPage.mockResolvedValue({
      ...page,
      source: 'export default function broken({'
    });
    await renderPage();
    await screen.findByRole('alert');
    expect(
      screen.queryByTestId('plugin-settings-page')
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText('export default function broken({')
    ).not.toBeInTheDocument();
  });
  test.each([403, 404, 409])(
    'does not render a template when the page read rejects with %s',
    async (status) => {
      api.fetchConsolePluginSettingsPage.mockRejectedValue({ status });
      await renderPage();
      await screen.findByRole('alert');
      expect(
        screen.queryByTestId('plugin-settings-page')
      ).not.toBeInTheDocument();
    }
  );
});

describe('AC-012/014 template editor and formal activation entry', () => {
  beforeAll(loadApplicationI18nResources);
  beforeEach(async () => {
    vi.clearAllMocks();
    await i18n.changeLanguage('en_US');
    useAuthStore.getState().setAuthenticated({
      csrfToken: 'csrf-123',
      actor: {
        id: 'user-1',
        account: 'root',
        effective_display_role: 'root',
        current_workspace_id: 'workspace-1'
      },
      me: rootMe
    });
  });
  afterEach(cleanupSurface);

  test('AC-007 refreshes an open managed page and template catalogue after activation without replacing the editor draft', async () => {
    const upgradedSource =
      'export default function Settings() { return <h1>Upgraded preferences</h1>; }';
    const template = {
      id: page.template_id,
      provider_code: page.provider_code,
      contribution_code: page.contribution_code,
      name: 'Acme preferences',
      latest_revision: {
        revision: 2,
        source: page.source,
        language: 'tsx',
        is_published: true
      },
      published_revision: {
        revision: 2,
        source: page.source,
        language: 'tsx',
        is_published: true
      },
      is_default: false,
      owner_plugin_code: 'acme',
      owner_feature_id: page.feature_id,
      applied_plugin_version: '1.0.0',
      overwrite_on_plugin_upgrade: true
    };
    const installed = {
      id: 'installation-2',
      category: 'runtime-extensions',
      catalog_id: 'runtime-extensions:acme/preferences',
      organization: 'acme',
      artifact_id: 'preferences',
      version: '2.0.0',
      node_id: 'node-1',
      source_kind: 'local',
      trust_level: 'trusted_managed',
      warnings: [],
      status: 'installed',
      is_current: true,
      desired_state: 'disabled',
      runtime_status: 'inactive',
      availability_status: 'disabled',
      application_action: 'none',
      application_status: 'not_required',
      installed_versions: [],
      created_by: 'user-1',
      created_at: '',
      updated_at: ''
    };
    api.fetchConsolePluginSettingsPage.mockResolvedValue(page);
    api.fetchConsoleUiTemplates.mockResolvedValue({
      official: [],
      default_template: null,
      managed: [template]
    });
    api.listConsoleInstalledExtensions.mockResolvedValue({
      active_tasks: {},
      entries: [installed],
      total_entries: 1,
      limit: 20,
      next_cursor: null
    });
    api.enableConsoleInstalledExtension.mockImplementation(async () => {
      api.fetchConsolePluginSettingsPage.mockResolvedValue({
        ...page,
        applied_plugin_version: '2.0.0',
        source: upgradedSource
      });
      const revision = {
        ...template.latest_revision,
        revision: 3,
        source: upgradedSource
      };
      api.fetchConsoleUiTemplates.mockResolvedValue({
        official: [],
        default_template: null,
        managed: [
          {
            ...template,
            applied_plugin_version: '2.0.0',
            latest_revision: revision,
            published_revision: revision
          }
        ]
      });
      return { id: 'enable-task', status: 'completed' };
    });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } }
    });
    const inactiveKeys = [
      ['settings', 'console-navigation'],
      ['settings', 'console-policy-catalog', 'en_US'],
      ['settings', 'docs', 'operation', 'acme.preferences.get', 'openapi'],
      ['settings', 'mcp-management', 'interface-capabilities'],
      ['settings', 'plugin-settings-page', 'plugin.acme.other']
    ];
    for (const key of inactiveKeys)
      client.setQueryData(key, { version: '1.0.0' });
    await renderSurface(
      <>
        <SettingsExtensionCenterSection category="installed" />
        <PluginSettingsPage route_id={page.route_id} />
        <CodeTemplatesTab canManage />
      </>,
      client
    );
    const activation = await screen.findByRole('switch', {
      name: /preferences/
    });
    await waitFor(() =>
      expect(
        screen.getByTestId('plugin-settings-page').shadowRoot?.textContent
      ).toContain('Published preferences')
    );
    const row = await screen.findByRole('row', { name: /Acme preferences/ });
    await click(within(row).getByRole('button', { name: 'Edit' }));
    const draftSource = 'export default () => <p>Unsaved local draft</p>';
    await change(screen.getByRole('textbox', { name: 'Template source' }), {
      target: { value: draftSource }
    });
    await click(activation);
    await waitFor(() =>
      expect(api.enableConsoleInstalledExtension).toHaveBeenCalledWith(
        'installation-2',
        'csrf-123'
      )
    );
    await waitFor(() =>
      expect(
        screen.getByTestId('plugin-settings-page').shadowRoot?.textContent
      ).toContain('Upgraded preferences')
    );
    await waitFor(() => expect(row).toHaveTextContent('r3'));
    expect(
      screen.getByRole('textbox', { name: 'Template source' })
    ).toHaveValue(draftSource);
    expect(api.updateConsoleUiTemplate).not.toHaveBeenCalled();
    for (const key of inactiveKeys) {
      expect(client.getQueryState(key)?.isInvalidated).toBe(true);
    }
  });

  test.each(['en_US', 'zh_Hans'])(
    'warns in %s before editing plugin-owned source and preserves the save contract',
    async (locale) => {
      await i18n.changeLanguage(locale);
      api.fetchConsoleUiTemplates.mockResolvedValue({
        official: [],
        default_template: null,
        managed: [
          {
            id: 'template-1',
            provider_code: 'acme',
            contribution_code: 'preferences',
            name: 'Acme preferences',
            latest_revision: {
              revision: 2,
              source: page.source,
              language: 'tsx',
              is_published: true
            },
            published_revision: {
              revision: 2,
              source: page.source,
              language: 'tsx',
              is_published: true
            },
            is_default: false,
            owner_plugin_code: 'acme',
            owner_feature_id: 'acme.preferences',
            applied_plugin_version: '1.0.0',
            overwrite_on_plugin_upgrade: true
          }
        ]
      });
      api.updateConsoleUiTemplate.mockResolvedValue({ id: 'template-1' });
      await renderSurface(<CodeTemplatesTab canManage />);
      const row = await screen.findByRole('row', { name: /Acme preferences/ });
      await click(
        within(row).getByRole('button', {
          name: locale === 'en_US' ? 'Edit' : /^编\s*辑$/
        })
      );
      const warning = await screen.findByTestId(
        'plugin-settings-overwrite-warning'
      );
      expect(warning).toHaveTextContent(
        locale === 'en_US' ? 'overwriting your edits' : '覆盖您的修改'
      );
      expect(warning).toHaveTextContent(
        locale === 'en_US' ? 're-enabling the same version' : '同版本重新启用'
      );
      expect(warning).toHaveTextContent('acme.preferences');
      expect(warning).toHaveTextContent('1.0.0');
      await change(screen.getByRole('textbox', { name: 'Template source' }), {
        target: { value: 'export default () => <p>My edit</p>' }
      });
      await click(screen.getByRole('button', { name: 'Save source' }));
      await waitFor(() =>
        expect(api.updateConsoleUiTemplate).toHaveBeenCalledWith(
          'template-1',
          {
            name: 'Acme preferences',
            source: 'export default () => <p>My edit</p>',
            language: 'tsx'
          },
          'csrf-123'
        )
      );
    }
  );

  test.each(['en_US', 'zh_Hans'])(
    'selects the exact installed native version from its %s detail action',
    async (locale) => {
      await i18n.changeLanguage(locale);
      const versions = [
        { id: 'installation-1', version: '1.0.0', is_current: true },
        { id: 'installation-2', version: '2.0.0', is_current: false }
      ].map((version) => ({
        ...version,
        source_kind: 'local',
        trust_level: 'trusted_host',
        signature_status: 'valid',
        deletable: false,
        delete_reasons: ['retained'],
        local_checksum: null,
        expected_checksum: null,
        local_path: null
      }));
      const installed = {
        id: 'installation-1',
        category: 'host-extensions',
        catalog_id: 'host-extensions:acme/preferences',
        organization: 'acme',
        artifact_id: 'preferences',
        version: '1.0.0',
        node_id: 'node-1',
        source_kind: 'local',
        trust_level: 'trusted_host',
        warnings: [],
        status: 'installed',
        is_current: true,
        desired_state: 'active_requested',
        runtime_status: 'active',
        availability_status: 'available',
        application_action: 'none',
        application_status: 'not_required',
        installed_versions: versions,
        created_by: 'user-1',
        created_at: '',
        updated_at: ''
      };
      api.listConsoleInstalledExtensions.mockResolvedValue({
      active_tasks: {},
        entries: [installed],
        total_entries: 1,
        limit: 20,
        next_cursor: null
      });
      api.enableConsoleInstalledExtension.mockImplementation(
        async (installationId) => {
          if (installationId !== 'installation-2')
            throw new Error('Unexpected target installation');
          api.listConsoleInstalledExtensions.mockResolvedValue({
      active_tasks: {},
            entries: [
              {
                ...installed,
                id: 'installation-2',
                version: '2.0.0',
                runtime_status: 'inactive',
                availability_status: 'pending_restart',
                installed_versions: versions.map((version) => ({
                  ...version,
                  is_current: version.id === 'installation-2'
                }))
              }
            ],
            total_entries: 1,
            limit: 20,
            next_cursor: null
          });
          return { id: 'enable-task', status: 'completed' };
        }
      );
      await renderSurface(
        <SettingsExtensionCenterSection category="installed" />
      );
      const row = await screen.findByRole('article', { name: /preferences/ });
      await click(
        within(row).getByRole('button', {
          name: locale === 'en_US' ? 'View' : '查看'
        })
      );
      await click(await screen.findByRole('tab', {
        name: locale === 'en_US' ? /Install history/ : /安装历史/
      }));
      const history = await screen.findByRole('list', {
        name: locale === 'en_US' ? 'Installed versions' : '已安装版本'
      });
      const versionsInHistory = within(history).getAllByRole('listitem');
      const actionFor = (version: string) => {
        const entry = versionsInHistory.find((item) => within(item).queryByText(version));
        if (!entry) throw new Error(`Missing installed version ${version}`);
        return within(entry).getByRole('button', { name: locale === 'en_US' ? 'Switch' : '切换' });
      };
      expect(actionFor('1.0.0')).toBeDisabled();
      await click(actionFor('2.0.0'));
      await waitFor(() =>
        expect(api.enableConsoleInstalledExtension).toHaveBeenCalledWith(
          'installation-2',
          'csrf-123'
        )
      );
      await waitFor(() =>
        expect(
          screen.getByTestId('plugin-availability-status')
        ).toHaveAttribute('data-availability-status', 'pending_restart')
      );
      expect(screen.getByTestId('plugin-runtime-status')).toHaveAttribute(
        'data-runtime-status',
        'inactive'
      );
      await waitFor(() =>
        expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
      );
    }
  );

  test.each([
    ['en_US', 'active', 'Running'],
    ['zh_Hans', 'active', '运行中'],
    ['en_US', 'load_failed', 'Load failed'],
    ['zh_Hans', 'load_failed', '加载失败']
  ])(
    'preserves the %s visible label for backend runtime_status=%s',
    async (locale, runtime_status, label) => {
      await i18n.changeLanguage(locale);
      api.listConsoleInstalledExtensions.mockResolvedValue({
      active_tasks: {},
        entries: [
          {
            id: 'installation-1',
            category: 'host-extensions',
            catalog_id: 'host-extensions:acme/preferences',
            organization: 'acme',
            artifact_id: 'preferences',
            version: '1.0.0',
            node_id: 'node-1',
            source_kind: 'local',
            trust_level: 'trusted_host',
            warnings: [],
            status: 'installed',
            is_current: true,
            desired_state: 'active_requested',
            runtime_status,
            availability_status: 'available',
            application_action: 'none',
            application_status: 'not_required',
            installed_versions: [],
            created_by: 'user-1',
            created_at: '',
            updated_at: ''
          }
        ],
        total_entries: 1,
        limit: 20,
        next_cursor: null
      });
      await renderSurface(
        <SettingsExtensionCenterSection category="installed" />
      );
      expect(
        await screen.findByTestId('plugin-runtime-status')
      ).toHaveTextContent(label);
    }
  );

  test('warns before selecting a native version and keeps pending restart distinct from running', async () => {
    const installed = {
      id: 'installation-2',
      category: 'host-extensions',
      catalog_id: 'host-extensions:acme/preferences',
      organization: 'acme',
      artifact_id: 'preferences',
      version: '2.0.0',
      node_id: 'node-1',
      source_kind: 'local',
      trust_level: 'trusted_host',
      warnings: [],
      status: 'installed',
      is_current: true,
      desired_state: 'disabled',
      runtime_status: 'inactive',
      availability_status: 'disabled',
      application_action: 'none',
      application_status: 'not_required',
      installed_versions: [],
      created_by: 'user-1',
      created_at: '',
      updated_at: ''
    };
    api.listConsoleInstalledExtensions.mockResolvedValue({
      active_tasks: {},
      entries: [installed],
      total_entries: 1,
      limit: 20,
      next_cursor: null
    });
    api.enableConsoleInstalledExtension.mockImplementation(async () => {
      const pending = {
        ...installed,
        desired_state: 'active_requested',
        runtime_status: 'inactive',
        availability_status: 'pending_restart'
      };
      api.listConsoleInstalledExtensions.mockResolvedValue({
      active_tasks: {},
        entries: [pending],
        total_entries: 1,
        limit: 20,
        next_cursor: null
      });
      return { id: 'enable-task', status: 'completed' };
    });
    await renderSurface(
      <SettingsExtensionCenterSection category="installed" />
    );
    const warning = await screen.findByTestId(
      'plugin-settings-upgrade-warning'
    );
    expect(warning).toHaveTextContent('at restart');
    expect(warning).toHaveTextContent('overwrite your edits');
    const control = await screen.findByRole('switch');
    await click(control);
    await waitFor(() =>
      expect(api.enableConsoleInstalledExtension).toHaveBeenCalledWith(
        'installation-2',
        'csrf-123'
      )
    );
    await waitFor(() =>
      expect(screen.getByTestId('plugin-availability-status')).toHaveAttribute(
        'data-availability-status',
        'pending_restart'
      )
    );
    expect(screen.getByTestId('plugin-availability-status')).toHaveTextContent(
      'Pending restart'
    );
    expect(screen.getByTestId('plugin-runtime-status')).toHaveTextContent(
      'Inactive'
    );
  });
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

const mountedClients = new Set<QueryClient>();
function ObserveQueries() {
  mountedClients.add(useQueryClient());
  return null;
}
async function cleanupSurface() {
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
    await act(async () => {
      resetAuthStore();
    });
  }
}
