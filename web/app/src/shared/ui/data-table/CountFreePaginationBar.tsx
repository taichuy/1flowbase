import { Button, Select } from 'antd';
import { i18nText } from '../../i18n/text';
import './data-table.css';

export interface CountFreePaginationBarProps {
  page: number;
  hasPreviousPage: boolean;
  hasNextPage: boolean;
  pageSize?: number;
  pageSizeOptions?: number[];
  total?: number | null;
  loading?: boolean;
  previousLabel?: string;
  nextLabel?: string;
  onPreviousPage: () => void;
  onNextPage: () => void;
  onPageSizeChange?: (size: number) => void;
  className?: string;
}

export function CountFreePaginationBar({
  page,
  hasPreviousPage,
  hasNextPage,
  pageSize,
  pageSizeOptions,
  total,
  loading,
  previousLabel,
  nextLabel,
  onPreviousPage,
  onNextPage,
  onPageSizeChange,
  className
}: CountFreePaginationBarProps) {
  return (
    <div
      className={[
        'data-table__pagination',
        'data-table__cursor-pagination',
        className
      ]
        .filter(Boolean)
        .join(' ')}
      data-current-page={page}
    >
      <span className="data-table__pagination-total">
        {total == null
          ? i18nText('sharedUi', 'pagination.page_indicator', { page })
          : i18nText('sharedUi', 'auto.total_items', { value1: total })}
      </span>
      <div className="data-table__pagination-controls">
        {Boolean(pageSizeOptions?.length) && (
          <Select
            size="small"
            value={pageSize}
            disabled={loading || !onPageSizeChange}
            onChange={onPageSizeChange}
            options={pageSizeOptions?.map((size) => ({
              value: size,
              label: i18nText('sharedUi', 'pagination.page_size_option', {
                size
              })
            }))}
          />
        )}
        <Button
          size="small"
          disabled={loading || !hasPreviousPage}
          onClick={onPreviousPage}
        >
          {previousLabel ?? i18nText('sharedUi', 'pagination.previous_page')}
        </Button>
        <Button
          size="small"
          disabled={loading || !hasNextPage}
          onClick={onNextPage}
        >
          {nextLabel ?? i18nText('sharedUi', 'pagination.next_page')}
        </Button>
      </div>
    </div>
  );
}
