import { fireEvent, render, screen, within } from '@testing-library/react';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { describe, expect, test, vi } from 'vitest';

import {
  DataTable,
  DataTableColumnSettings,
  type DataTableColumn,
  type DataTableConfiguration
} from '../DataTable';
import { useState } from 'react';
import { normalizeDataTableState } from '../data-table-state';

type SampleRow = {
  id: string;
  name: string;
  owner: string;
};

const columns: Array<DataTableColumn<SampleRow>> = [
  {
    key: 'name',
    title: '名称',
    dataIndex: 'name',
    width: 180,
    ellipsis: true
  },
  {
    key: 'owner',
    title: '负责人',
    dataIndex: 'owner',
    width: 140
  }
];

function createConfiguration(
  overrides?: Partial<Pick<DataTableConfiguration, 'visibleColumnKeys'>>
): DataTableConfiguration {
  return {
    visibleColumnKeys: overrides?.visibleColumnKeys ?? ['name', 'owner'],
    columnWidths: {
      name: 180,
      owner: 140
    },
    setVisibleColumnKeys: vi.fn(),
    setColumnWidths: vi.fn()
  };
}

describe('DataTable', () => {
  test('places size before the pager and starts a new size on page one', async () => {
    const onPageChange = vi.fn();
    render(
      <DataTable
        columns={columns}
        configuration={createConfiguration()}
        dataSource={[]}
        rowKey="id"
        page={2}
        pageSize={20}
        total={41}
        pageSizeOptions={[10, 20]}
        onPageChange={onPageChange}
      />
    );
    const controls = screen.getByText('共 41 条')
      .nextElementSibling as HTMLElement;
    const size = within(controls).getByRole('combobox');
    expect(
      size.compareDocumentPosition(within(controls).getByText('2')) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    fireEvent.mouseDown(size);
    fireEvent.click(await screen.findByText('10 条/页'));
    expect(onPageChange).toHaveBeenCalledWith(1, 10);
  });

  test('lets a fill column absorb remaining width without a resize handle', () => {
    const fillColumns = [
      {
        ...columns[0],
        sizing: 'fill' as const
      },
      columns[1]
    ] satisfies Array<DataTableColumn<SampleRow>>;

    render(
      <DataTable<SampleRow>
        columns={fillColumns}
        configuration={createConfiguration()}
        dataSource={[]}
        page={1}
        pageSize={20}
        rowKey="id"
        total={0}
        onPageChange={vi.fn()}
      />
    );

    const nameHeader = screen.getByRole('columnheader', { name: '名称' });
    const ownerHeader = screen.getByRole('columnheader', { name: '负责人' });
    const columnElements = document.querySelectorAll('colgroup col');

    expect(columnElements[0]).not.toHaveStyle({ width: '180px' });
    expect(
      nameHeader.querySelector('.data-table__header-resize-handle')
    ).toBeNull();
    expect(
      ownerHeader.querySelector('.data-table__header-resize-handle')
    ).not.toBeNull();
  });

  test('adds schema columns missing from saved widths without restoring hidden existing columns', () => {
    const state = normalizeDataTableState(
      [
        ...columns,
        {
          key: 'status',
          title: '状态',
          width: 120
        }
      ],
      {
        visibleColumnKeys: ['name'],
        columnWidths: {
          name: 180,
          owner: 140
        }
      }
    );

    expect(state.visibleColumnKeys).toEqual(['name', 'status']);
    expect(state.columnWidths).toEqual({
      name: 180,
      owner: 140,
      status: 120
    });
  });

  test('keeps optional schema columns hidden by default while preserving them in column settings', () => {
    const optionalColumns = [
      ...columns,
      {
        key: 'timezone',
        title: '时区',
        width: 140,
        defaultVisibility: 'hidden' as const
      }
    ] satisfies Array<DataTableColumn<SampleRow>>;

    expect(normalizeDataTableState(optionalColumns, undefined)).toEqual({
      visibleColumnKeys: ['name', 'owner'],
      columnWidths: {
        name: 180,
        owner: 140,
        timezone: 140
      }
    });
  });

  test('renders rows with fixed scroll shell and pagination', async () => {
    render(
      <DataTable<SampleRow>
        columns={columns}
        configuration={createConfiguration()}
        dataSource={[
          {
            id: 'row-1',
            name: '生产应用',
            owner: 'root'
          }
        ]}
        page={1}
        pageSize={20}
        rowKey="id"
        total={21}
        onPageChange={vi.fn()}
      />
    );

    expect(
      screen.getByRole('columnheader', { name: '名称' })
    ).toBeInTheDocument();
    expect(screen.getByText('生产应用')).toBeInTheDocument();
    expect(screen.getByText('共 21 条')).toBeInTheDocument();

    const cssSource = await readFile(
      path.resolve(process.cwd(), 'src/shared/ui/data-table/data-table.css'),
      'utf8'
    );

    expect(cssSource).toMatch(
      /\.data-table\s*\{[^}]*display:\s*flex;[^}]*flex-direction:\s*column;[^}]*\}/s
    );
    expect(cssSource).toMatch(
      /\.data-table__scroll-area\s*\{[^}]*overflow-x:\s*auto;[^}]*overflow-y:\s*auto;[^}]*\}/s
    );
  });

  test.each([
    [42, '共 42 条'],
    [undefined, '第 2 页']
  ] as const)('renders cursor pagination with total %s', (total, label) => {
    const onPreviousPage = vi.fn();
    const onNextPage = vi.fn();
    render(
      <DataTable<SampleRow>
        columns={columns}
        configuration={createConfiguration()}
        cursorPagination={{
          currentPage: 2,
          hasPreviousPage: true,
          hasNextPage: true,
          previousLabel: '上一页',
          nextLabel: '下一页',
          total,
          onPreviousPage,
          onNextPage
        }}
        dataSource={[]}
        rowKey="id"
      />
    );

    expect(screen.getByText(label)).toBeInTheDocument();
    expect(document.querySelector('[data-current-page="2"]')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '上一页' }));
    fireEvent.click(screen.getByRole('button', { name: '下一页' }));
    expect(onPreviousPage).toHaveBeenCalledTimes(1);
    expect(onNextPage).toHaveBeenCalledTimes(1);
  });

  test('slice navigation uses hasMore rather than an inferred count', () => {
    const onPageChange = vi.fn();
    render(
      <DataTable<SampleRow>
        columns={columns}
        configuration={createConfiguration()}
        rowKey="id"
        dataSource={[]}
        slicePagination={{
          page: 2,
          pageSize: 10,
          hasMore: false,
          onPageChange
        }}
      />
    );
    expect(screen.getByText('第 2 页')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '下一页' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: '上一页' }));
    expect(onPageChange).toHaveBeenCalledWith(1, 10);
  });

  test('renders table actions outside the horizontally scrollable table area', () => {
    render(
      <DataTable<SampleRow>
        columns={columns}
        configuration={createConfiguration()}
        dataSource={[]}
        page={1}
        pageSize={20}
        rowKey="id"
        toolbar={<button type="button">刷新</button>}
        total={0}
        onPageChange={vi.fn()}
      />
    );

    const toolbar = document.querySelector('.data-table__toolbar');
    const scrollArea = document.querySelector('.data-table__scroll-area');

    expect(toolbar).not.toBeNull();
    expect(scrollArea).not.toBeNull();
    expect(scrollArea?.contains(toolbar)).toBe(false);
    expect(document.querySelector('.ant-table-title')).toBeNull();
    expect(
      within(toolbar as HTMLElement).getByRole('button', { name: '刷新' })
    ).toBeInTheDocument();
  });

  test('searches fields without losing hidden selections, keeps one column and restores defaults', async () => {
    function Fixture() {
      const [visibleColumnKeys, setVisibleColumnKeys] = useState([
        'name',
        'owner'
      ]);
      const [columnWidths, setColumnWidths] = useState<Record<string, number>>({
        name: 240,
        owner: 180
      });
      return (
        <>
          <DataTableColumnSettings
            columns={columns}
            configuration={{
              visibleColumnKeys,
              setVisibleColumnKeys,
              columnWidths,
              setColumnWidths
            }}
          />
          <output>{JSON.stringify({ visibleColumnKeys, columnWidths })}</output>
        </>
      );
    }
    render(<Fixture />);
    const trigger = screen.getByRole('button', { name: '字段配置' });
    expect(trigger).toHaveTextContent('2/2');
    fireEvent.click(trigger);
    const panel = await screen.findByRole('dialog', { name: '自定义显示字段' });
    fireEvent.change(within(panel).getByRole('textbox'), {
      target: { value: '负责' }
    });
    expect(
      within(panel).queryByRole('checkbox', { name: '名称' })
    ).not.toBeInTheDocument();
    fireEvent.click(within(panel).getByRole('checkbox', { name: '负责人' }));
    expect(trigger).toHaveTextContent('1/2');
    fireEvent.change(within(panel).getByRole('textbox'), {
      target: { value: '' }
    });
    expect(within(panel).getByRole('checkbox', { name: '名称' })).toBeChecked();
    expect(
      within(panel).getByRole('checkbox', { name: '名称' })
    ).toBeDisabled();
    fireEvent.click(
      within(panel).getByRole('button', { name: '重置默认字段' })
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      '"visibleColumnKeys":["name","owner"]'
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      '"columnWidths":{"name":180,"owner":140}'
    );
    fireEvent.keyDown(within(panel).getByRole('textbox'), { key: 'Escape' });
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
    expect(trigger).toHaveFocus();
  });
});
