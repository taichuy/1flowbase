import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import './data-models-page.fixtures';
import { AppProviders } from '../../../../app/AppProviders';
import { SettingsDataModelsSection } from '../../pages/settings-page/SettingsDataModelsSection';
import { useAuthStore } from '../../../../state/auth-store';
import { dataModelsApi, renderApp, SLOW_SETTINGS_PAGE_TEST_TIMEOUT } from './support';

const reads = ['settings_feature.access.system.data-models', 'data_sources.list', 'data_sources.view', 'data_sources.preview', 'model_definitions.list', 'model_templates.list', 'model_scope_grants.list', 'model_definitions.openapi.view', 'model_definitions.advisor.view'];
function grant(operations: string[] = []) {
  const state = useAuthStore.getState();
  useAuthStore.setState({ actor: { ...state.actor!, effective_display_role: 'readonly.audit.20261102' }, me: { ...state.me!, effective_display_role: 'readonly.audit.20261102', policy_fingerprint: 'fixture-policy' } });
  seedAccessFixture([...reads, ...operations]);
}

describe('Data model exact operation controls', () => {
  test('readonly can preview external resource rows while discovery and mapping remain disabled', async () => {
    grant();
    renderApp('/settings/data-models?source=source-1');
    const preview = await screen.findByRole('button', { name: /预览/ }, { timeout: SLOW_SETTINGS_PAGE_TEST_TIMEOUT });
    expect(preview).toBeEnabled();
    const discover = screen.getByRole('button', { name: /发现资源/ });
    expect(discover).toBeDisabled();
    fireEvent.click(discover);
    const map = screen.getByRole('button', { name: /映射/ });
    expect(map).toBeDisabled();
    fireEvent.click(map);
    fireEvent.click(preview);
    expect(await screen.findByText('Contacts 预览')).toBeInTheDocument();
    expect(dataModelsApi.previewSettingsDataSourceResource).toHaveBeenCalled();
    expect(dataModelsApi.discoverSettingsDataSourceResources).not.toHaveBeenCalled();
    expect(dataModelsApi.mapSettingsDataSourceResourceToModel).not.toHaveBeenCalled();
  });

  test('readonly cannot validate a source whose resource action is validation', async () => {
    grant();
    dataModelsApi.fetchSettingsDataSources.mockResolvedValue([
      {
        id: 'source-1',
        display_name: 'HubSpot',
        status: 'ready',
        enabled: true,
        fixed: false,
        default_data_model_status: 'draft',
        capabilities: {
          can_update_defaults: true,
          can_create_data_model: false,
          can_validate: true,
          can_discover_resources: false,
          can_preview_resources: false,
          can_map_resources: false
        },
        backend: {
          kind: 'runtime_extension',
          installation_id: 'installation-1',
          source_code: 'hubspot',
          config_json: {},
          secret_ref: null,
          secret_version: null,
          catalog_refresh_status: 'ready',
          catalog_last_error_message: null,
          catalog_refreshed_at: '2026-04-30T08:00:00Z'
        }
      }
    ]);
    renderApp('/settings/data-models?source=source-1');
    const validate = await screen.findByRole('button', { name: '验证数据源' }, { timeout: SLOW_SETTINGS_PAGE_TEST_TIMEOUT });
    expect(validate).toBeDisabled();
    fireEvent.click(validate);
    expect(dataModelsApi.validateSettingsDataSource).not.toHaveBeenCalled();
  });

  test('readonly retains model and field detail access without model or field updates', async () => {
    grant();
    window.history.replaceState({}, '', '/settings/data-models?source=source-1');
    render(
      <AppProviders>
        <SettingsDataModelsSection />
      </AppProviders>
    );
    const modelCode = await screen.findByText('contacts', { selector: 'code[title]' });
    const modelRow = within(modelCode.closest('tr')!);
    expect(modelRow.getByText('Contacts')).toBeVisible();
    fireEvent.click(modelRow.getByRole('button', { name: '查看' }));
    const drawer = within(await screen.findByRole('dialog', { name: '查看 Contacts' }));
    const detail = drawer.getByRole('region', { name: 'Data Model 详情' });
    expect(drawer.getByRole('button', { name: /新增字段/ })).toBeDisabled();
    expect(within(detail).getByLabelText(/标题/)).toBeDisabled();
    const email = within(detail).getByRole('button', { name: 'Email' });
    const emailRow = email.closest('tr')!;
    expect(within(emailRow).getByRole('button', { name: '删除' })).toBeDisabled();
    fireEvent.click(email);
    expect(await screen.findByRole('button', { name: '保存字段' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '删除字段' })).toBeDisabled();
    expect(dataModelsApi.updateSettingsDataModelField).not.toHaveBeenCalled();
    expect(dataModelsApi.updateSettingsDataModel).not.toHaveBeenCalled();
  });

  test('one model-create grant does not enable source defaults', async () => {
    grant(['model_definitions.create']);
    renderApp('/settings/data-models?source=main');
    expect(await screen.findByRole('button', { name: '新建数据表' }, { timeout: SLOW_SETTINGS_PAGE_TEST_TIMEOUT })).toBeEnabled();
    expect(screen.getByRole('switch', { name: '新建默认开放 API' })).toBeDisabled();
  });
});
