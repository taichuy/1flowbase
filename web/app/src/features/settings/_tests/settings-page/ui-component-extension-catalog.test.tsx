import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { App } from 'antd';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

const routerApi = vi.hoisted(() => ({ navigate: vi.fn() }));
const uiManagementApi = vi.hoisted(() => ({
  settingsUiComponentsQueryKey: ['settings', 'ui-management', 'components'],
  fetchSettingsUiCatalogPage: vi.fn(),
  searchSettingsUiCatalog: vi.fn(),
  downloadSettingsUiCatalogComponent: vi.fn()
}));

vi.mock('@tanstack/react-router', () => ({
  useNavigate: () => routerApi.navigate
}));
vi.mock('../../api/ui-management', () => uiManagementApi);

import { AppI18nProvider } from '../../../../app/AppI18nProvider';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import { authenticateEditor } from '../../../agent-flow/_tests/fixtures/editor-auth';
import { UiComponentCatalogPanel } from '../../components/extension-center/UiComponentCatalogPanel';

const catalogComponent = {
  component_code: 'taichuy.ant-design-x.bubble',
  name: 'Bubble',
  description: 'Conversation bubble',
  import_code: "import { Bubble } from '@ant-design/x';",
  source_code: '<Bubble content="Hello" />',
  source: 'taichuy',
  group: 'ant-design-x',
  upstream: { identity: '@ant-design/x', version: '2.9.0' },
  version: '1.0.0',
  keywords: ['chat'],
  catalog_updated_at: '2026-08-23T00:00:00Z',
  source_locator: 'ui_components/@taichuy/ant-design-x/bubble.json',
  source_checksum: `sha256:${'a'.repeat(64)}`,
  local_version: '0.9.0'
};
const notDownloadedCatalogComponent = {
  ...catalogComponent,
  component_code: 'taichuy.ant-design-x.sender',
  name: 'Sender',
  local_version: null
};

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false }
    }
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <AppI18nProvider>
      <App>
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      </App>
    </AppI18nProvider>
  );
  return render(<UiComponentCatalogPanel canManage />, { wrapper });
}

describe('Extension Center UI component catalog', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetAuthStore();
    authenticateEditor(['ui_management.catalog.download'], 'member');
    useAuthStore.setState({ csrfToken: 'csrf' });
    uiManagementApi.fetchSettingsUiCatalogPage.mockImplementation(
      async (page: number) => ({
        catalog_version: '1.0.0',
        total_components: 3,
        page_size: 2,
        page,
        cursor: page === 1 ? 'start' : 'page-2',
        next_cursor: page === 1 ? 'page-2' : null,
        records:
          page === 1
            ? [catalogComponent, notDownloadedCatalogComponent]
            : [
                {
                  ...catalogComponent,
                  component_code: 'taichuy.ant-design-x.composer',
                  name: 'Composer'
                }
              ]
      })
    );
    uiManagementApi.searchSettingsUiCatalog.mockResolvedValue({
      catalog_version: '1.0.0',
      page: 1,
      page_size: 20,
      total_entries: 1,
      entries: [{ ...catalogComponent, catalog_page: 1 }]
    });
    uiManagementApi.downloadSettingsUiCatalogComponent.mockResolvedValue({});
  });

  test('shows one catalog table with download for missing records and update for local records', async () => {
    renderPanel();

    expect(await screen.findByText('Bubble')).toBeInTheDocument();
    expect(screen.getByText('Sender')).toBeInTheDocument();
    expect(
      screen.queryByText('taichuy / ant-design-x')
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: '同步分组' })
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'UI 组件', pressed: true })
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: '前往 UI 管理' })).toHaveAttribute(
      'href',
      '/settings/ui-management/components'
    );
    const table = screen.getByRole('table');
    expect(
      within(table).queryByRole('button', { name: /安装|启用|停用|卸载/ })
    ).not.toBeInTheDocument();

    const bubble = within(table).getByRole('row', { name: /Bubble/ });
    const sender = within(table).getByRole('row', { name: /Sender/ });
    for (const [row, action, code] of [
      [bubble, '更新', catalogComponent.component_code],
      [sender, '下载', notDownloadedCatalogComponent.component_code]
    ] as const) {
      fireEvent.click(within(row).getByRole('button', { name: action }));
      await waitFor(() =>
        expect(
          uiManagementApi.downloadSettingsUiCatalogComponent
        ).toHaveBeenCalledWith(code, 'csrf')
      );
    }
  });

  test('loads the next numbered page and replaces the previous rows', async () => {
    renderPanel();
    await screen.findByRole('row', { name: /Bubble/ });
    fireEvent.click(screen.getByRole('button', { name: /^(页|Page) 2$/ }));
    expect(
      await screen.findByRole('row', { name: /Composer/ })
    ).toBeInTheDocument();
    expect(uiManagementApi.fetchSettingsUiCatalogPage).toHaveBeenCalledWith(2);
    expect(
      screen.queryByRole('row', { name: /Bubble/ })
    ).not.toBeInTheDocument();
  });

  test('navigates to another extension center category through the category button', async () => {
    renderPanel();
    await screen.findByText('Bubble');

    fireEvent.click(
      screen.getByRole('button', { name: '插件', pressed: false })
    );
    expect(routerApi.navigate).toHaveBeenCalledWith({
      to: '/settings/extension-center/$category',
      params: { category: 'plugins' },
      search: { q: undefined, cursor: undefined }
    });
  });
});
