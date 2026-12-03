import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import type { SettingsDataSourceCatalogEntry } from '../../../api/data-models';
import { DataSourceCreateDrawer } from '../DataSourceCreateDrawer';

vi.mock('../../../../../state/console-operation-access', () => ({
  useConsoleOperationAccess: () => (operation: string) =>
    operation === 'data_sources.create'
}));

const catalog: SettingsDataSourceCatalogEntry[] = [
  {
    installation_id: 'installation-1',
    source_code: 'hubspot',
    plugin_id: 'hubspot@1.0.0',
    plugin_version: '1.0.0',
    display_name: 'HubSpot',
    protocol: 'stdio_json',
    config_schema: [
      {
        key: 'endpoint',
        label: 'Endpoint',
        description: null,
        field_type: 'string',
        control: 'input',
        send_mode: 'value',
        required: true,
        placeholder: null,
        default_value: null,
        options: []
      },
      {
        key: 'api_key',
        label: 'API key',
        description: null,
        field_type: 'string',
        control: 'password',
        send_mode: 'secret_ref',
        required: true,
        placeholder: null,
        default_value: null,
        options: []
      }
    ]
  }
];

test('preserves the open draft across a catalog refresh and resets it on reopen', async () => {
  const props = {
    saving: false,
    errorMessage: null,
    onClose: vi.fn(),
    onCreate: vi.fn(async () => {})
  };
  const { rerender } = render(
    <DataSourceCreateDrawer {...props} open={false} catalog={catalog} />
  );
  rerender(<DataSourceCreateDrawer {...props} open catalog={catalog} />);

  const name = 'CRM primary';
  const endpoint = 'https://crm.example.com';
  const apiKey = 'test-secret';
  fireEvent.change(await screen.findByLabelText('Endpoint'), {
    target: { value: endpoint }
  });
  fireEvent.change(screen.getByLabelText('数据源名称'), {
    target: { value: name }
  });
  fireEvent.change(screen.getByLabelText('API key'), {
    target: { value: apiKey }
  });

  const refreshedCatalog = catalog.map((entry) => ({ ...entry }));
  rerender(<DataSourceCreateDrawer {...props} open catalog={refreshedCatalog} />);

  expect(screen.getByLabelText('数据源名称')).toHaveValue(name);
  expect(screen.getByLabelText('Endpoint')).toHaveValue(endpoint);
  expect(screen.getByLabelText('API key')).toHaveValue(apiKey);
  fireEvent.click(screen.getByRole('button', { name: '创建' }));
  await waitFor(() =>
    expect(props.onCreate).toHaveBeenCalledExactlyOnceWith({
      installation_id: 'installation-1',
      source_code: 'hubspot',
      display_name: name,
      config_json: { endpoint },
      secret_json: { api_key: apiKey }
    })
  );

  rerender(
    <DataSourceCreateDrawer {...props} open={false} catalog={refreshedCatalog} />
  );
  rerender(<DataSourceCreateDrawer {...props} open catalog={refreshedCatalog} />);

  expect(await screen.findByLabelText('Endpoint')).toHaveValue('');
  expect(screen.getByLabelText('数据源名称')).toHaveValue('');
  expect(screen.getByLabelText('API key')).toHaveValue('');
});

test('seeds a late singleton catalog without clearing the open draft', async () => {
  const props = {
    open: true,
    saving: false,
    errorMessage: null,
    onClose: vi.fn(),
    onCreate: vi.fn(async () => {})
  };
  const { rerender } = render(<DataSourceCreateDrawer {...props} catalog={[]} />);
  fireEvent.change(screen.getByLabelText('数据源名称'), {
    target: { value: 'In-progress name' }
  });
  rerender(<DataSourceCreateDrawer {...props} catalog={catalog} />);
  expect(await screen.findByLabelText('Endpoint')).toHaveValue('');
  expect(screen.getByLabelText('数据源名称')).toHaveValue('In-progress name');
});
