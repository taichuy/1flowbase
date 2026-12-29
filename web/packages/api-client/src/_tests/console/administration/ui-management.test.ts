import { describe, expect, test, vi } from 'vitest';
import * as transport from '../../../transport';
import {
  createConsoleUiComponent,
  deleteConsoleUiTemplate,
  downloadConsoleUiCatalogComponent,
  deleteConsoleUiComponent,
  fetchConsoleUiComponent,
  fetchConsoleUiComponents,
  fetchConsoleUiCatalogPage,
  fetchConsoleUiCatalogIndex,
  fetchConsoleUiCatalogUpdateStatus,
  searchConsoleUiCatalog,
  fetchConsoleUiTemplates,
  fetchConsolePluginSettingsPage,
  grantConsolePluginSettingsOrigin,
  fetchConsolePluginSettingsModuleAsset,
  type ConsolePluginSettingsPage,
  type ConsoleUiManagedTemplate,
  publishConsoleUiTemplate,
  resetConsoleUiTemplateDefault,
  syncConsoleUiCatalogGroup,
  updateConsoleUiComponent
} from '../../../console/administration/ui-management';

describe('console UI management client', () => {
  vi.spyOn(transport, 'apiFetch').mockImplementation(
    async (input) => input as never
  );

  test('uses the distinct template management URL', async () => {
    await expect(fetchConsoleUiTemplates()).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/templates'
    });
  });

  test('permanently deletes a template by ID with CSRF and no archive body', async () => {
    await expect(
      deleteConsoleUiTemplate('template-1', 'csrf')
    ).resolves.toEqual({
      path: '/api/console/settings/ui-management/templates/template-1',
      method: 'DELETE',
      csrfToken: 'csrf',
      baseUrl: undefined
    });
  });

  test('grants only the settings origin contract for the projected installation and scope', async () => {
    await expect(
      grantConsolePluginSettingsOrigin(
        { installation_id: 'id', resource_scope: 'workspace' },
        'acme.preferences',
        'csrf'
      )
    ).resolves.toMatchObject({
      path: '/api/console/settings/extension-center/installed/id/contribution-authorizations',
      method: 'POST',
      csrfToken: 'csrf',
      body: {
        contribution_id: 'acme.preferences',
        permission: 'settings.same_origin',
        resource_scope: { kind: 'workspace' },
        permission_contract_id: 'plugin-settings',
        permission_contract_version: '1'
      }
    });
  });

  test('AC-009 reads an authorized registered page using the original route_id', async () => {
    await expect(
      fetchConsolePluginSettingsPage(
        'plugin.acme/settings?variant=one',
        'https://console.example'
      )
    ).resolves.toEqual({
      path: '/api/console/settings/ui-management/plugin-settings-page?route_id=plugin.acme%2Fsettings%3Fvariant%3Done',
      baseUrl: 'https://console.example',
      signal: undefined
    });
  });

  test('AC-009/012 preserves published page and managed ownership field names', async () => {
    const page: ConsolePluginSettingsPage = {
      render_mode: 'native_trusted',
      route_id: 'acme.settings',
      feature_id: 'acme.preferences',
      template_id: 'template-1',
      provider_code: 'acme',
      contribution_code: 'preferences',
      source: 'export default () => <p>Published</p>',
      language: 'tsx',
      revision: 3,
      applied_plugin_version: '2.0.0',
      overwrite_on_plugin_upgrade: true,
      code_modules: [],
      access_scope: {
        user_id: 'actor-1',
        current_workspace_id: 'workspace-1',
        effective_display_role: 'member',
        policy_fingerprint: 'policy-1'
      },
      permissions: ['acme.preferences.edit']
    };
    const template: ConsoleUiManagedTemplate = {
      id: page.template_id,
      provider_code: page.provider_code,
      contribution_code: page.contribution_code,
      name: 'Preferences',
      latest_revision: {
        revision: 3,
        source: page.source,
        language: 'tsx',
        is_published: true
      },
      published_revision: {
        revision: 3,
        source: page.source,
        language: 'tsx',
        is_published: true
      },
      is_default: false,
      owner_plugin_code: 'acme',
      owner_feature_id: page.feature_id,
      applied_plugin_version: page.applied_plugin_version,
      overwrite_on_plugin_upgrade: true
    };
    vi.mocked(transport.apiFetch)
      .mockResolvedValueOnce(page)
      .mockResolvedValueOnce({
        official: [],
        managed: [template],
        default_template: null
      });
    expect(await fetchConsolePluginSettingsPage(page.route_id)).toEqual(page);
    expect((await fetchConsoleUiTemplates()).managed[0]).toEqual(template);
  });

  test('fetches settings assets through credentialed binary transport with version and abort signal', async () => {
    const signal = new AbortController().signal;
    const asset = new Blob(['export const Fixture = true;']);
    const spy = vi.spyOn(transport, 'apiFetchBlob').mockResolvedValueOnce({
      blob: asset,
      filename: null,
      contentType: 'text/javascript; charset=utf-8'
    });
    const value = await fetchConsolePluginSettingsModuleAsset(
      'fixture.settings',
      '2.0.0',
      'a'.repeat(64),
      signal
    );
    expect(new TextDecoder().decode(value)).toBe(
      'export const Fixture = true;'
    );
    expect(spy).toHaveBeenCalledWith({
      path: `/api/console/settings/ui-management/plugin-settings-module-asset?route_id=fixture.settings&applied_plugin_version=2.0.0&sha256=${'a'.repeat(64)}`,
      signal,
      baseUrl: undefined
    });
    spy.mockRestore();
  });

  test('publishes an immutable template revision', async () => {
    await expect(
      publishConsoleUiTemplate('template-1', 3, 'csrf')
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/templates/template-1/publish',
      method: 'POST',
      body: { revision: 3 },
      csrfToken: 'csrf'
    });
  });

  test('restores the official default by stable contribution locator', async () => {
    await expect(
      resetConsoleUiTemplateDefault(
        {
          provider_code: '1flowbase',
          contribution_code: 'frontstage.js-ui-block'
        },
        'csrf'
      )
    ).resolves.toMatchObject({
      method: 'DELETE',
      body: {
        provider_code: '1flowbase',
        contribution_code: 'frontstage.js-ui-block'
      }
    });
  });

  test('uses record CRUD paths without legacy contract or state endpoints', async () => {
    await expect(fetchConsoleUiComponents()).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components'
    });
    await expect(fetchConsoleUiComponent('component-1')).resolves.toMatchObject(
      {
        path: '/api/console/settings/ui-management/components/component-1'
      }
    );
    await expect(
      createConsoleUiComponent(
        {
          component_code: 'local.button',
          name: 'Button',
          description: 'Button example',
          import_code: "import { Button } from 'antd';",
          source_code: '<Button />',
          source: 'local',
          group: 'controls',
          upstream: { identity: 'antd', version: '6.0.0' },
          version: '1.0.0',
          keywords: ['action']
        },
        'csrf'
      )
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components',
      method: 'POST'
    });
    await expect(
      updateConsoleUiComponent(
        'component-1',
        {
          name: 'Primary button',
          description: 'Button example',
          import_code: "import { Button } from 'antd';",
          source_code: '<Button type="primary" />',
          source: 'local',
          group: 'controls',
          upstream: { identity: 'antd', version: '6.0.0' },
          version: '1.1.0',
          keywords: ['action']
        },
        'csrf'
      )
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/component-1',
      method: 'PUT'
    });
    await expect(
      deleteConsoleUiComponent('component-1', 'csrf')
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/component-1',
      method: 'DELETE'
    });
  });

  test('uses remote catalog browse, search, update, download and group sync contracts', async () => {
    await expect(fetchConsoleUiCatalogIndex()).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/catalog/index'
    });
    await expect(fetchConsoleUiCatalogPage(2)).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/catalog/pages/2'
    });
    await expect(
      searchConsoleUiCatalog('chat input', 3, 20)
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/catalog/search?q=chat%20input&page=3&page_size=20'
    });
    await expect(fetchConsoleUiCatalogUpdateStatus()).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/catalog/update-status'
    });
    await expect(
      downloadConsoleUiCatalogComponent('taichuy.ant-design-x.sender', 'csrf')
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/catalog/taichuy.ant-design-x.sender/download',
      method: 'POST',
      csrfToken: 'csrf'
    });
    await expect(
      syncConsoleUiCatalogGroup('taichuy', 'ant-design-x', 'csrf')
    ).resolves.toMatchObject({
      path: '/api/console/settings/ui-management/components/catalog/groups/taichuy/ant-design-x/sync',
      method: 'POST',
      csrfToken: 'csrf'
    });
  });
});
