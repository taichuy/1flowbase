import { useState } from 'react';
import CheckOutlined from '@ant-design/icons/es/icons/CheckOutlined';
import DownOutlined from '@ant-design/icons/es/icons/DownOutlined';
import { Popover } from 'antd';
import './extension-center.css';

export interface ExtensionFilterOption<T extends string> {
  value: T;
  label: string;
}

export function ExtensionFilterSelect<T extends string>({
  prefix,
  ariaLabel,
  value,
  defaultValue,
  options,
  onChange
}: {
  prefix: string;
  ariaLabel: string;
  value: T;
  defaultValue: T;
  options: ReadonlyArray<ExtensionFilterOption<T>>;
  onChange: (nextValue: T) => void;
}) {
  const [open, setOpen] = useState(false);
  const currentOption =
    options.find((option) => option.value === value) ?? options[0];
  const isFiltered = value !== defaultValue;

  return (
    <div className="ext-filter-select">
      <span className="ext-filter-select__prefix">{prefix}</span>
      <Popover
        open={open}
        onOpenChange={setOpen}
        trigger="click"
        placement="bottomRight"
        arrow={false}
        styles={{
          container: {
            padding: 4,
            borderRadius: 10
          }
        }}
        content={
          <div className="ext-filter-menu">
            {options.map((option) => {
              const selected = option.value === value;
              return (
                <button
                  key={option.value}
                  type="button"
                  className="ext-filter-menu__item"
                  data-selected={selected ? 'true' : 'false'}
                  onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                      event.stopPropagation();
                      setOpen(false);
                    }
                  }}
                  onClick={() => {
                    onChange(option.value);
                    setOpen(false);
                  }}
                >
                  <span>{option.label}</span>
                  {selected ? (
                    <CheckOutlined className="ext-filter-menu__check" />
                  ) : null}
                </button>
              );
            })}
          </div>
        }
      >
        <button
          type="button"
          className="ext-filter-select__trigger"
          aria-label={ariaLabel}
          aria-expanded={open}
          data-filtered={isFiltered ? 'true' : 'false'}
        >
          <span>{currentOption?.label ?? value}</span>
          <DownOutlined className="ext-filter-select__chevron" />
        </button>
      </Popover>
    </div>
  );
}
