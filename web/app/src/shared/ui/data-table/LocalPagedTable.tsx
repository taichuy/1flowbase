import { Table, type TableProps } from 'antd';
import { useState } from 'react';
import { NumberedPaginationBar } from './NumberedPaginationBar';

/** For complete, already sorted/filtered collections (never server pages). */
export function LocalPagedTable<T extends object>({
  dataSource = [],
  defaultPageSize,
  hideOnSinglePage,
  pageSizeOptions,
  ...props
}: Omit<TableProps<T>, 'pagination'> & {
  defaultPageSize: number;
  hideOnSinglePage?: boolean;
  pageSizeOptions?: number[];
}) {
  const [pageSize, setPageSize] = useState(defaultPageSize);
  const [requestedPage, setPage] = useState(1);
  const page = Math.min(
    requestedPage,
    Math.max(1, Math.ceil(dataSource.length / pageSize))
  );
  if (page !== requestedPage) setPage(page);
  return (
    <>
      <Table<T>
        {...props}
        dataSource={dataSource.slice((page - 1) * pageSize, page * pageSize)}
        pagination={false}
      />
      <NumberedPaginationBar
        page={page}
        pageSize={pageSize}
        total={dataSource.length}
        size={props.size === 'small' ? 'small' : 'default'}
        hideOnSinglePage={hideOnSinglePage}
        pageSizeOptions={
          pageSizeOptions ??
          (dataSource.length > 50
            ? [...new Set([defaultPageSize, 10, 20, 50, 100])].sort(
                (a, b) => a - b
              )
            : undefined)
        }
        onPageChange={(nextPage, nextSize) => {
          setPage(nextPage);
          setPageSize(nextSize);
        }}
      />
    </>
  );
}
