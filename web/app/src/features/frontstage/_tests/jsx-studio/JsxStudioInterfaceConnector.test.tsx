import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { App } from 'antd';
import type { ComponentProps } from 'react';
import { beforeEach, expect, test, vi } from 'vitest';

import type {
  ConsoleFrontstageInterfaceCapability,
  ConsoleFrontstageInterfaceCapabilityPage,
  ConsoleFrontstageInterfaceCapabilityQuery
} from '@1flowbase/api-client';

import { appI18n } from '../../../../shared/i18n/app-i18n';
import { JsxStudioResourcePanel } from '../../components/jsx-studio/JsxStudioResourcePanel';
import type { FrontstageJsxEditorProjection } from '../../lib/jsx-studio/editor-projection';
import type { FrontstageBlockInstance } from '../../lib/page-document';

const { useCapabilities, fetchDetail } = vi.hoisted(() => ({
  useCapabilities: vi.fn(),
  fetchDetail: vi.fn()
}));

vi.mock('../../hooks/use-frontstage-interface-capabilities', () => ({
  useFrontstageInterfaceCapabilities: useCapabilities
}));
vi.mock('../../api/interface-capabilities', () => ({
  fetchFrontstageInterfaceCapability: fetchDetail
}));

const block: FrontstageBlockInstance = {
  id: 'orders-block',
  rendererVersion: 'v1',
  sourceId: null,
  codeRef: 'orders-code',
  sourceCodeRef: null,
  catalog: { providerCode: '1flowbase', installationId: 'builtin-installation' },
  contribution: {
    pluginId: 'builtin-frontstage',
    pluginVersion: '1.0.0',
    code: 'frontstage.js-ui-block'
  },
  props: {},
  presentation: { heightMode: 'auto', height: null },
  layout: { order: 0 },
  order: 0,
  runtime: { kind: 'native_react', entry: 'index.js', hint: 'native_react' }
};

const projection: FrontstageJsxEditorProjection = {
  contextComment: '',
  allowedImportSources: new Set(),
  declarationLoader: { loadForSource: async () => [], loadAll: async () => [] },
  monacoExtraLibs: []
};

const firstPath = '/api/console/orders';
const secondPagePath = '/api/console/operation-11';
const pathFilter = 'orders';

const operations = Array.from({ length: 11 }, (_, index) => ({
  interface_id: `get_operation_${index + 1}`,
  method: 'GET',
  path: index === 0 ? firstPath : `/api/console/operation-${index + 1}`,
  adapter_id: 'console_openapi'
}));

function readCapabilityPage(
  _workspaceId: string,
  {
    offset = 0,
    limit = 10,
    path_query
  }: ConsoleFrontstageInterfaceCapabilityQuery
) {
  const results = path_query
    ? operations.filter((operation) => operation.path.includes(path_query))
    : operations;
  const pageOffset = Math.min(offset, results.length);
  const hasMore = pageOffset + limit < results.length;
  const data: ConsoleFrontstageInterfaceCapabilityPage = {
    items: results.slice(pageOffset, pageOffset + limit),
    total: results.length,
    offset: pageOffset,
    limit,
    has_more: hasMore,
    next_offset: hasMore ? pageOffset + limit : null,
    adapter_ids: ['console_openapi'],
    methods: ['GET']
  };
  return { data, loading: false, error: null };
}

beforeEach(async () => {
  vi.clearAllMocks();
  await appI18n.changeLanguage('zh_Hans');
  useCapabilities.mockImplementation(readCapabilityPage);
});

type InsertCode = ComponentProps<typeof JsxStudioResourcePanel>['onInsertCode'];

function deferredDetail() {
  let resolve!: (value: ConsoleFrontstageInterfaceCapability) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<ConsoleFrontstageInterfaceCapability>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function connector(onInsertCode: InsertCode, currentBlockId = block.id) {
  return (
    <App>
      <JsxStudioResourcePanel
        block={block}
        currentBlockId={currentBlockId}
        pageBlocks={[block]}
        codeSource=""
        workspaceId="workspace-1"
        projection={projection}
        section="interfaces"
        onInsertCode={onInsertCode}
        onSaveBlock={vi.fn()}
      />
    </App>
  );
}

function operationDetail(index: number): ConsoleFrontstageInterfaceCapability {
  return {
    ...operations[index],
    name: `Read operation ${index + 1}`,
    short_description: 'Read one record',
    parameter_schema: { type: 'object', properties: {} },
    result_schema: { type: 'object', properties: {} },
    request_media_type: null,
    response_media_type: 'application/json',
    schema_digest: `digest-operation-${index + 1}`,
    host_injected_parameters: [],
    scope: 'frontstage_page_tab',
    risk_level: 'low',
    authorization: 'fixture',
    bindable: true,
    disabled_reason: null
  };
}

test('filtering from connector page 2 resets the offset and prevents insertion of the removed selection', async () => {
  const onInsertCode = vi.fn<InsertCode>();
  render(connector(onInsertCode));

  expect(useCapabilities).toHaveBeenLastCalledWith(
    'workspace-1',
    expect.objectContaining({ path_query: undefined, offset: 0, limit: 10 })
  );
  expect(screen.getByText(firstPath)).toBeInTheDocument();

  fireEvent.click(within(screen.getByTitle('2')).getByRole('button'));
  expect(useCapabilities).toHaveBeenLastCalledWith(
    'workspace-1',
    expect.objectContaining({ path_query: undefined, offset: 10, limit: 10 })
  );
  expect(screen.queryByText(firstPath)).not.toBeInTheDocument();
  fireEvent.click(screen.getByText(secondPagePath));
  const insertButton = screen.getByRole('button', { name: '插入代码' });
  expect(insertButton).toBeEnabled();

  fireEvent.change(screen.getByRole('textbox', { name: '搜索接口路径' }), {
    target: { value: pathFilter }
  });
  await waitFor(() => expect(useCapabilities).toHaveBeenLastCalledWith(
    'workspace-1',
    expect.objectContaining({ path_query: pathFilter, offset: 0, limit: 10 })
  ));
  expect(insertButton).toBeDisabled();
  expect(screen.getByText(firstPath)).toBeInTheDocument();
  expect(screen.queryByText(secondPagePath)).not.toBeInTheDocument();
  fireEvent.click(insertButton);
  expect(fetchDetail).not.toHaveBeenCalled();
  expect(onInsertCode).not.toHaveBeenCalled();
});


test('drops the pending detail when its selected row disappears, then inserts a current result', async () => {
  const onInsertCode = vi.fn<InsertCode>();
  const retired = deferredDetail();
  const current = deferredDetail();
  fetchDetail.mockReturnValueOnce(retired.promise).mockReturnValueOnce(current.promise);
  render(connector(onInsertCode));
  const insertButton = screen.getByRole('button', { name: '插入代码' });
  fireEvent.click(within(screen.getByTitle('2')).getByRole('button'));
  fireEvent.click(screen.getByText(secondPagePath));
  fireEvent.click(insertButton);
  expect(fetchDetail.mock.calls).toEqual([['workspace-1', 'get_operation_11']]);

  fireEvent.change(screen.getByRole('textbox', { name: '搜索接口路径' }), {
    target: { value: pathFilter }
  });
  fireEvent.click(await screen.findByText(firstPath));
  fireEvent.click(insertButton);
  expect(fetchDetail.mock.calls).toEqual([
    ['workspace-1', 'get_operation_11'],
    ['workspace-1', 'get_operation_1']
  ]);
  await act(async () => { retired.resolve(operationDetail(10)); });
  expect(onInsertCode).not.toHaveBeenCalled();
  expect(insertButton).toHaveClass('ant-btn-loading');
  await act(async () => { current.resolve(operationDetail(0)); });
  expect(onInsertCode).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    kind: 'source', source: expect.stringContaining(firstPath)
  }));
  expect(insertButton).toBeDisabled();
});

test('an old error cannot release the spinner when the active destination returns to the same block', async () => {
  const onInsertCode = vi.fn<InsertCode>();
  const retired = deferredDetail();
  const current = deferredDetail();
  fetchDetail.mockReturnValueOnce(retired.promise).mockReturnValueOnce(current.promise);
  const { rerender } = render(connector(onInsertCode));
  const insertButton = screen.getByRole('button', { name: '插入代码' });
  fireEvent.click(screen.getByText(firstPath));
  fireEvent.click(insertButton);
  rerender(connector(onInsertCode, 'other-block'));
  rerender(connector(onInsertCode));
  fireEvent.click(insertButton);
  expect(fetchDetail.mock.calls).toEqual([
    ['workspace-1', 'get_operation_1'],
    ['workspace-1', 'get_operation_1']
  ]);
  await act(async () => { retired.reject(new Error('old detail failed')); });
  expect(insertButton).toHaveClass('ant-btn-loading');
  await act(async () => { current.resolve(operationDetail(0)); });
  expect(onInsertCode).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    kind: 'source', source: expect.stringContaining(firstPath)
  }));
});
