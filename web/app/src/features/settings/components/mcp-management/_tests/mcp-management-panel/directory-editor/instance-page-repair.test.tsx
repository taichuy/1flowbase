import { act, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import {
  click,
  mcpManagementApi as api,
  mouseDown,
  renderPanelWithMountedTool,
  selectAntdOption,
  setupDirectoryEditorFixture
} from './fixture';

describe('MCP instance pagination', () => {
  setupDirectoryEditorFixture();

  test('an out-of-range server response corrects the requested page without changing page size', async () => {
    await renderPanelWithMountedTool({
      configureCatalog({ instances }) {
        const original = instances[0]!;
        for (let n = 1; n <= 15; n++) {
          instances.push({ ...original, id: `id-${n}`, instance_id: `instance_${n}`, name: `Instance ${n}` });
        }
      }
    });
    const panel = () => within(screen.getByRole('tabpanel', { name: 'MCP 实例' }));
    await mouseDown(panel().getByRole('combobox'));
    await selectAntdOption('10');
    const nextPage = await panel().findByRole('button', { name: /^(页|Page) 2$/i });
    let resolvePage!: (value: { items: []; page: number; page_size: number; total: number }) => void;
    api.fetchSettingsMcpInstancesPage.mockClear();
    api.fetchSettingsMcpInstancesPage.mockImplementationOnce(
      () => new Promise((resolve) => { resolvePage = resolve; })
    );
    await click(nextPage);
    expect(api.fetchSettingsMcpInstancesPage).toHaveBeenCalledExactlyOnceWith({ page: 2, page_size: 10 });

    // The list shrank after page 2 was requested, without another UI action.
    await act(async () => { resolvePage({ items: [], page: 2, page_size: 10, total: 10 }); });
    await waitFor(() => expect(api.fetchSettingsMcpInstancesPage.mock.calls).toEqual([
      [{ page: 2, page_size: 10 }],
      [{ page: 1, page_size: 10 }]
    ]));
    expect(await panel().findByText('Ops MCP')).toBeVisible();
  });
});
