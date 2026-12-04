import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import {
  click,
  mcpManagementApi,
  mouseDown,
  renderPanelWithMountedTool,
  selectAntdOption,
  setupDirectoryEditorFixture
} from './fixture';

describe('MCP tool catalog labels', () => {
  setupDirectoryEditorFixture();

  test('renders Chinese states and filters by the corresponding wire values', async () => {
    await renderPanelWithMountedTool();
    await click(screen.getByRole('tab', { name: 'Tool 配置' }));
    const row = within(
      await screen.findByRole('row', { name: /Search customer/ })
    );
    expect(row.getByText('已启用')).toBeVisible();
    expect(row.getByText('低')).toBeVisible();
    expect(row.queryByText(/^(enabled|low)$/)).not.toBeInTheDocument();
    await click(screen.getByRole('button', { name: '展开筛选' }));
    await mouseDown(screen.getByRole('combobox', { name: '风险等级' }));
    await selectAntdOption('高');
    await mouseDown(screen.getByRole('combobox', { name: '状态' }));
    await selectAntdOption('草稿');
    await click(screen.getByRole('button', { name: /查\s*询/ }));
    await waitFor(() =>
      expect(
        mcpManagementApi.fetchSettingsMcpToolsPage
      ).toHaveBeenLastCalledWith(
        expect.objectContaining({ risk_level: 'high', status: 'draft' })
      )
    );
  });
});
