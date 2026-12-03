import { Pagination, Select } from 'antd';
import type { ReactNode } from 'react';
import { i18nText } from '../../i18n/text';
import './data-table.css';

export interface NumberedPaginationBarProps {
  page: number;
  pageSize: number;
  total: number;
  pageSizeOptions?: number[];
  size?: 'default' | 'small';
  hideOnSinglePage?: boolean;
  showTotal?: (total: number, range: [number, number]) => ReactNode;
  onPageChange: (page: number, pageSize: number) => void;
  className?: string;
}

export function NumberedPaginationBar({
  page,
  pageSize,
  total,
  pageSizeOptions,
  size,
  hideOnSinglePage,
  showTotal = (count) =>
    i18nText('sharedUi', 'auto.total_items', { value1: count }),
  onPageChange,
  className
}: NumberedPaginationBarProps) {
  if (hideOnSinglePage && total <= pageSize && page <= 1) return null;
  return (
    <div
      className={['data-table__pagination', className]
        .filter(Boolean)
        .join(' ')}
    >
      <span className="data-table__pagination-total">
        {showTotal(
          total,
          total === 0
            ? [0, 0]
            : [
                Math.min((page - 1) * pageSize + 1, total),
                Math.min(page * pageSize, total)
              ]
        )}
      </span>
      <div className="data-table__pagination-controls">
        {!!pageSizeOptions?.length && (
          <Select
            size={size === 'small' ? 'small' : 'middle'}
            value={pageSize}
            options={pageSizeOptions.map((size) => ({
              value: size,
              label: i18nText('sharedUi', 'pagination.page_size_option', {
                size
              })
            }))}
            onChange={(nextSize) => onPageChange(1, nextSize)}
          />
        )}
        <Pagination
          current={page}
          pageSize={pageSize}
          total={total}
          size={size === 'default' ? 'middle' : size}
          showSizeChanger={false}
          onChange={(nextPage) => onPageChange(nextPage, pageSize)}
        />
      </div>
    </div>
  );
}
