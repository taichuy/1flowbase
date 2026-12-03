import '../../../../../test/fixtures/rc-util-unique-ids';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from 'antd';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import copy from 'copy-to-clipboard';
import * as client from '@1flowbase/api-client';
import { FileTableView } from '../FileTableView';
import { resetAuthStore, useAuthStore } from '../../../../../state/auth-store';

vi.mock('copy-to-clipboard', () => ({ default: vi.fn(() => true) }));

vi.mock('@1flowbase/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@1flowbase/api-client')>()),
  fetchConsoleFileTables: vi.fn(),
  fetchConsoleFileRecords: vi.fn(),
  uploadConsoleFile: vi.fn(),
  updateConsoleRuntimeModelRecord: vi.fn(),
  deleteConsoleRuntimeModelRecord: vi.fn(),
  createConsoleFileShareLink: vi.fn()
}));
const table = {
  id: 'table-1',
  code: 'file_demo',
  title: '文件表 Demo',
  status: 'active',
  scope_kind: 'workspace',
  scope_id: 'workspace-1',
  model_definition_id: 'model-1',
  record_permissions: {
    can_create: true,
    can_update: true,
    can_delete: true,
    can_share: true
  },
  bound_storage_id: null,
  bound_storage_title: null,
  is_builtin: false,
  is_default: false
} as const;
const record = {
  id: 'record-1',
  url: '/api/console/files/table-1/records/record-1/content',
  preview_url: null,
  filename: 'hello.txt',
  title: 'hello.txt',
  mimetype: 'text/plain',
  size: 5,
  storage_id: 'storage-1',
  created_at: '2026-10-12T12:00:00Z'
};

// Await the asynchronous work triggered by each real DOM event.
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
async function mouseEnter(...args: Parameters<typeof fireEvent.mouseEnter>) {
  await act(async () => {
    fireEvent.mouseEnter(...args);
  });
}
async function error(...args: Parameters<typeof fireEvent.error>) {
  await act(async () => {
    fireEvent.error(...args);
  });
}

const mountedClients = new Set<QueryClient>();

async function mount(
  queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } }
  })
) {
  mountedClients.add(queryClient);
  let view!: ReturnType<typeof render>;
  await act(async () => {
    view = render(
      <QueryClientProvider client={queryClient}>
        <App>
          <FileTableView fileTableCode="file_demo" />
        </App>
      </QueryClientProvider>
    );
  });
  return view;
}
// File rows arrive after the selected table enables its records query. Wait for
// that query and its rendered row before inspecting a single preview cell.
async function findPreviewCell(filename: string) {
  await waitFor(() =>
    expect(client.fetchConsoleFileRecords).toHaveBeenCalled()
  );
  const link = await screen.findByText(filename, { selector: 'a[href]' });
  return within(link.closest('tr')!).getAllByRole('cell')[0];
}
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  useAuthStore.setState({
    csrfToken: 'csrf-123',
    actor: {
      id: 'user-1',
      account: 'root',
      effective_display_role: 'root',
      current_workspace_id: 'workspace-1'
    }
  });
  vi.mocked(client.fetchConsoleFileTables).mockResolvedValue([table]);
  vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
    items: [],
    has_more: false,
    next_cursor: null,
    total: 0
  });
});
afterEach(async () => {
  try {
    await waitFor(() => {
      for (const queryClient of mountedClients) {
        expect(queryClient.isFetching()).toBe(0);
        expect(queryClient.isMutating()).toBe(0);
      }
    });
  } finally {
    cleanup();
    for (const queryClient of mountedClients) queryClient.clear();
    mountedClients.clear();
    await act(async () => {
      resetAuthStore();
    });
  }
});

describe('FileTableView', () => {
  test.each([
    {
      can_create: false,
      can_update: false,
      can_delete: false,
      can_share: false
    },
    {
      can_create: true,
      can_update: false,
      can_delete: false,
      can_share: false
    },
    {
      can_create: false,
      can_update: true,
      can_delete: false,
      can_share: false
    },
    {
      can_create: false,
      can_update: false,
      can_delete: true,
      can_share: false
    },
    { can_create: false, can_update: false, can_delete: false, can_share: true }
  ])(
    'uses backend file record permissions independently: %j',
    async (record_permissions) => {
      // Even a root-shaped actor cannot override the server projection in the widget.
      vi.mocked(client.fetchConsoleFileTables).mockResolvedValue([
        { ...table, record_permissions }
      ]);
      vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
        items: [record],
        has_more: false,
        next_cursor: null,
        total: 1
      });
      await mount();
      expect(
        await screen.findByRole('link', { name: record.filename })
      ).toHaveAttribute('href', record.url);
      const actions = [
        { name: '上传文件', allowed: record_permissions.can_create },
        { name: '编辑', allowed: record_permissions.can_update },
        { name: '删除', allowed: record_permissions.can_delete },
        { name: '分享', allowed: record_permissions.can_share }
      ];
      for (const { name, allowed } of actions) {
        const button = screen.getByRole('button', { name });
        if (allowed) expect(button).toBeEnabled();
        else expect(button).toBeDisabled();
        if (!allowed) await click(button);
      }
      expect(client.uploadConsoleFile).not.toHaveBeenCalled();
      expect(client.updateConsoleRuntimeModelRecord).not.toHaveBeenCalled();
      expect(client.deleteConsoleRuntimeModelRecord).not.toHaveBeenCalled();
      expect(client.createConsoleFileShareLink).not.toHaveBeenCalled();
      expect(screen.getByRole('button', { name: '复制链接' })).toBeEnabled();
    }
  );

  test('searches and sorts on the server instead of filtering the current page', async () => {
    await mount();
    await change(screen.getByRole('textbox', { name: '搜索文件名…' }), {
      target: { value: 'report' }
    });
    await waitFor(() =>
      expect(client.fetchConsoleFileRecords).toHaveBeenLastCalledWith(
        'file_demo',
        1,
        5,
        expect.any(AbortSignal),
        { filename: 'report', sort: 'created_at:desc' }
      )
    );
    await click(screen.getByRole('columnheader', { name: /大小/ }));
    await waitFor(() =>
      expect(client.fetchConsoleFileRecords).toHaveBeenLastCalledWith(
        'file_demo',
        1,
        5,
        expect.any(AbortSignal),
        { filename: 'report', sort: 'size:asc' }
      )
    );
  });
  test('edits the filename through the selected model and confirms deletion before sending it', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [record],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    vi.mocked(client.updateConsoleRuntimeModelRecord).mockResolvedValue({
      ...record,
      filename: 'renamed.txt'
    });
    vi.mocked(client.deleteConsoleRuntimeModelRecord).mockResolvedValue({
      deleted: true
    });
    await mount();
    await click(await screen.findByRole('button', { name: /编辑/ }));
    const drawer = await screen.findByRole('dialog', { name: '编辑文件' });
    await change(within(drawer).getByRole('textbox'), {
      target: { value: 'renamed.txt' }
    });
    await click(within(drawer).getByRole('button', { name: '保存' }));
    await waitFor(() =>
      expect(client.updateConsoleRuntimeModelRecord).toHaveBeenCalledWith(
        'file_demo',
        record.id,
        { filename: 'renamed.txt' },
        'csrf-123'
      )
    );
    await waitFor(() =>
      expect(
        screen.queryByRole('dialog', { name: '编辑文件' })
      ).not.toBeInTheDocument()
    );
    await click(screen.getByRole('button', { name: /删除/ }));
    const confirm = await screen.findByRole('dialog');
    expect(client.deleteConsoleRuntimeModelRecord).not.toHaveBeenCalled();
    await click(within(confirm).getByRole('button', { name: /删除/ }));
    await waitFor(() =>
      expect(client.deleteConsoleRuntimeModelRecord).toHaveBeenCalledWith(
        'file_demo',
        record.id,
        'csrf-123'
      )
    );
  });

  test('reports failed URL copying instead of showing a success message', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [record],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    vi.mocked(copy).mockResolvedValueOnce(false);
    await mount();
    await click(await screen.findByRole('button', { name: '复制链接' }));
    expect(await screen.findByText('复制失败，请手动复制链接')).toBeVisible();
    expect(screen.queryByText('链接已复制')).not.toBeInTheDocument();
  });

  test('keeps the editor and existing record when the server rejects a rename', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [record],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    vi.mocked(client.updateConsoleRuntimeModelRecord).mockRejectedValue(
      new Error('No write access')
    );
    await mount();
    await click(await screen.findByRole('button', { name: /编辑/ }));
    const drawer = await screen.findByRole('dialog', { name: '编辑文件' });
    await change(within(drawer).getByRole('textbox'), {
      target: { value: 'denied.txt' }
    });
    await click(within(drawer).getByRole('button', { name: '保存' }));
    expect(await screen.findByText('No write access')).toBeVisible();
    expect(drawer).toBeVisible();
    expect(
      screen.getByRole('link', { name: record.filename })
    ).toBeInTheDocument();
    expect(client.fetchConsoleFileRecords).toHaveBeenCalledTimes(1);
  });

  test.each(['text/plain', 'application/pdf', 'application/zip'])(
    'shows the access URL in the preview cell when %s has no backend preview',
    async (mimetype) => {
      vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
        items: [{ ...record, mimetype }],
        has_more: false,
        next_cursor: null,
        total: 1
      });
      await mount();
      const previewCell = await findPreviewCell(record.filename);
      expect(
        within(previewCell).getByRole('link', { name: record.url })
      ).toHaveAttribute('href', record.url);
      expect(within(previewCell).queryByRole('img')).not.toBeInTheDocument();
    }
  );

  test('falls back to the access URL when the preview image cannot load', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [{ ...record, preview_url: '/unavailable-image.png' }],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    await mount();
    const cell = await findPreviewCell(record.filename);
    await error(within(cell).getByRole('img', { name: record.filename }));
    expect(
      await within(cell).findByRole('link', { name: record.url })
    ).toHaveAttribute('href', record.url);
    expect(within(cell).queryByRole('img')).not.toBeInTheDocument();
  });

  test('shows two-decimal binary size and exact bytes on hover', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [{ ...record, size: 1_667_307 }],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    await mount();
    const size = await screen.findByText('1.59 MiB');
    await mouseEnter(size);
    expect(await screen.findByRole('tooltip')).toHaveTextContent('1,667,307 B');
  });

  test('renders backend preview URL lazily and opens image preview on click', async () => {
    const imageRecord = {
      ...record,
      id: 'image-record-2',
      url: '/api/console/files/table-1/records/image-record-2/content',
      filename: 'picture.png',
      mimetype: 'image/png',
      preview_url: '/different-preview-resource/image.png'
    };
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [imageRecord, record],
      has_more: false,
      next_cursor: null,
      total: 2
    });
    await mount();
    const cell = await findPreviewCell(imageRecord.filename);
    const thumbnail = within(cell).getByRole('img', {
      name: imageRecord.filename
    });
    expect(thumbnail).toHaveAttribute('src', imageRecord.preview_url);
    expect(thumbnail).toHaveAttribute('loading', 'lazy');
    expect(
      screen.queryByRole('img', { name: 'hello.txt' })
    ).not.toBeInTheDocument();
    await click(thumbnail);
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeInTheDocument()
    );
    expect(
      await screen.findByRole('link', { name: 'picture.png' })
    ).toHaveAttribute('href', imageRecord.url);
    expect(screen.getByRole('link', { name: 'hello.txt' })).toHaveAttribute(
      'href',
      record.url
    );
  });
  test('selects the requested file table, uploads multipart through the host and refreshes records', async () => {
    vi.mocked(client.uploadConsoleFile).mockImplementation(async () => {
      vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
        items: [record],
        has_more: false,
        next_cursor: null,
        total: 1
      });
      return { file_table_id: table.id, storage_id: record.storage_id, record };
    });
    await mount();
    const button = await screen.findByRole('button', { name: /上传文件/ });
    await waitFor(() => expect(button).toBeEnabled());
    await click(button);
    const dialog = await screen.findByRole('dialog', { name: '上传文件' });
    const input = dialog.querySelector('input[type="file"]')!;
    const file = new File(['hello'], 'hello.txt', { type: 'text/plain' });
    await change(input, { target: { files: [file] } });
    await waitFor(() =>
      expect(client.uploadConsoleFile).toHaveBeenCalledWith(
        expect.any(File),
        table.id,
        'csrf-123',
        expect.any(AbortSignal)
      )
    );
    expect(
      await screen.findByRole('link', { name: 'hello.txt' })
    ).toHaveAttribute(
      'href',
      '/api/console/files/table-1/records/record-1/content'
    );
    expect(client.fetchConsoleFileRecords).toHaveBeenCalledWith(
      'file_demo',
      1,
      5,
      expect.any(AbortSignal),
      { filename: '', sort: 'created_at:desc' }
    );
  });
  test('does not enable upload or query records for a missing target table', async () => {
    vi.mocked(client.fetchConsoleFileTables).mockResolvedValue([]);
    await mount();
    expect(
      await screen.findByText('文件表不可用，请检查文件表配置和访问权限。')
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /上传文件/ })).toBeDisabled();
    expect(client.fetchConsoleFileRecords).not.toHaveBeenCalled();
  });
  test('a rejected upload does not add a row or refetch records as a success', async () => {
    vi.mocked(client.uploadConsoleFile).mockRejectedValue(
      new Error('存储不可用')
    );
    await mount();
    const button = await screen.findByRole('button', { name: /上传文件/ });
    await waitFor(() => expect(button).toBeEnabled());
    await click(button);
    const dialog = await screen.findByRole('dialog', { name: '上传文件' });
    await change(dialog.querySelector('input[type="file"]')!, {
      target: { files: [new File(['hello'], 'hello.txt')] }
    });
    expect(await screen.findByText('存储不可用')).toBeInTheDocument();
    expect(client.fetchConsoleFileRecords).toHaveBeenCalledTimes(1);
    expect(
      screen.queryByRole('link', { name: 'hello.txt' })
    ).not.toBeInTheDocument();
  });

  test('uploading from another page refreshes a still-fresh cached first page', async () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Infinity } }
    });
    queryClient.setQueryData(['files', 'tables', 'workspace-1'], [table]);
    queryClient.setQueryData(
      [
        'files',
        'records',
        'workspace-1',
        table.id,
        1,
        5,
        '',
        'created_at:desc'
      ],
      {
        items: [record],
        has_more: true,
        next_cursor: null,
        total: 21
      }
    );
    const second = { ...record, id: 'record-2', filename: 'second.txt' };
    const newest = { ...record, id: 'record-3', filename: 'newest.txt' };
    let uploaded = false;
    let releaseSecondPage!: () => void;
    const secondPagePending = new Promise<void>((resolve) => {
      releaseSecondPage = resolve;
    });
    const fetchRecords = vi.mocked(client.fetchConsoleFileRecords);
    fetchRecords.mockImplementation(async (_, page) => {
      if (page === 2) {
        await secondPagePending;
        return {
          items: [second],
          total: 21,
          has_more: true,
          next_cursor: null
        };
      }
      if (page === 1)
        return {
          items: [uploaded ? newest : record],
          total: 21,
          has_more: true,
          next_cursor: null
        };
      throw new Error(`Unexpected file page: ${page}`);
    });
    vi.mocked(client.uploadConsoleFile).mockImplementation(async () => {
      uploaded = true;
      return {
        file_table_id: table.id,
        storage_id: record.storage_id,
        record: newest
      };
    });
    // Navigate from the fresh cache while the mount-time search debounce could
    // still fire. Keep page 2 in flight across that boundary, without sleeping.
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    try {
      await mount(queryClient);
      expect(screen.getByRole('link', { name: record.filename })).toBeVisible();
      expect(fetchRecords).not.toHaveBeenCalled();
      await click(screen.getByRole('button', { name: /^(页|Page) 2$/i }));
      expect(fetchRecords).toHaveBeenCalledWith(
        table.code,
        2,
        5,
        expect.any(AbortSignal),
        { filename: '', sort: 'created_at:desc' }
      );
      await act(async () => {
        await vi.advanceTimersByTimeAsync(300);
      });
    } finally {
      vi.useRealTimers();
      releaseSecondPage();
    }
    await screen.findByRole('link', { name: 'second.txt' });
    await click(screen.getByRole('button', { name: /上传文件/ }));
    const dialog = await screen.findByRole('dialog', { name: '上传文件' });
    fetchRecords.mockClear();
    await change(dialog.querySelector('input[type="file"]')!, {
      target: { files: [new File(['newest'], 'newest.txt')] }
    });
    expect(
      await screen.findByRole('link', { name: 'newest.txt' })
    ).toBeInTheDocument();
    expect(fetchRecords).toHaveBeenCalledWith(
      table.code,
      1,
      5,
      expect.any(AbortSignal),
      { filename: '', sort: 'created_at:desc' }
    );
  });
  test.each([null, '/api/public/files/content?token=temporary&preview=true'])(
    'creates a clickable share link and copies the same URL (preview: %s)',
    async (previewUrl) => {
      const stored = { ...record, url: '/files/persisted/hello.txt' };
      vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
        items: [stored],
        has_more: false,
        next_cursor: null,
        total: 1
      });
      vi.mocked(client.createConsoleFileShareLink).mockResolvedValue({
        url: '/api/public/files/content?token=temporary',
        preview_url: previewUrl,
        expires_at: '2026-10-13T12:00:00Z'
      });
      await mount();
      expect(
        await screen.findByRole('link', { name: 'hello.txt' })
      ).toHaveAttribute('href', stored.url);
      await click(await screen.findByRole('button', { name: '分享' }));
      await waitFor(() =>
        expect(
          screen.getByText('有效期内，任何持有链接的人均可访问此文件。')
        ).toBeVisible()
      );
      await change(screen.getByRole('spinbutton'), {
        target: { value: '120' }
      });
      await click(screen.getByRole('button', { name: '生成链接' }));
      const field = await screen.findByRole('link', { name: '分享链接' });
      const url = new URL(
        previewUrl ?? '/api/public/files/content?token=temporary',
        window.location.origin
      ).href;
      expect(field).toHaveAttribute('href', url);
      expect(field).toHaveAttribute('target', '_blank');
      expect(field).toHaveTextContent(url);
      expect(screen.queryByText('打开分享图片预览')).not.toBeInTheDocument();
      expect(client.createConsoleFileShareLink).toHaveBeenCalledWith(
        table.id,
        record.id,
        { expires_in_seconds: 120 },
        'csrf-123',
        expect.any(AbortSignal)
      );
      await click(
        within(screen.getByRole('dialog', { name: '分享' })).getByRole(
          'button',
          { name: '复制链接' }
        )
      );
      expect(copy).toHaveBeenCalledWith(url);
      expect(screen.getByText(/到期时间：/)).toBeVisible();
      await click(
        within(screen.getByRole('dialog', { name: '分享' })).getByRole(
          'button',
          { name: /取\s*消/ }
        )
      );
      await waitFor(() =>
        expect(
          screen.queryByRole('dialog', { name: '分享' })
        ).not.toBeInTheDocument()
      );
    }
  );

  test('closes a pending link request on workspace change and ignores its late result', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [record],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    let resolve!: (value: client.FileShareLink) => void;
    vi.mocked(client.createConsoleFileShareLink).mockImplementation(
      () =>
        new Promise((done) => {
          resolve = done;
        })
    );
    await mount();
    await click(await screen.findByRole('button', { name: '分享' }));
    await click(screen.getByRole('button', { name: '生成链接' }));
    await waitFor(() =>
      expect(client.createConsoleFileShareLink).toHaveBeenCalled()
    );
    const signal = vi.mocked(client.createConsoleFileShareLink).mock
      .calls[0][4]!;
    await act(async () => {
      useAuthStore.setState({
        actor: {
          id: 'user-1',
          account: 'root',
          effective_display_role: 'root',
          current_workspace_id: 'workspace-2'
        }
      });
    });
    await waitFor(() => expect(signal.aborted).toBe(true));
    await act(async () => {
      resolve({
        url: '/api/public/files/content?token=stale',
        preview_url: null,
        expires_at: '2026-10-13T12:00:00Z'
      });
    });
    await waitFor(() =>
      expect(
        screen.queryByRole('link', { name: '分享链接' })
      ).not.toBeInTheDocument()
    );
  });

  test('reports a failed link request without displaying a stale link', async () => {
    vi.mocked(client.fetchConsoleFileRecords).mockResolvedValue({
      items: [record],
      has_more: false,
      next_cursor: null,
      total: 1
    });
    vi.mocked(client.createConsoleFileShareLink).mockRejectedValue(
      new Error('file access denied')
    );
    await mount();
    await click(await screen.findByRole('button', { name: '分享' }));
    await click(screen.getByRole('button', { name: '生成链接' }));
    await waitFor(() =>
      expect(screen.getByText('file access denied')).toBeVisible()
    );
    expect(
      screen.queryByRole('link', { name: '分享链接' })
    ).not.toBeInTheDocument();
  });
});
