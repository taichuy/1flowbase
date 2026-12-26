import {
  StudioWindow,
  StudioPending
} from '../../../shared/code-block/window/StudioWindow';
import CodeOutlined from '@ant-design/icons/es/icons/CodeOutlined';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import DragOutlined from '@ant-design/icons/es/icons/DragOutlined';
import MenuOutlined from '@ant-design/icons/es/icons/MenuOutlined';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import { App as AntdApp, Button, Divider, Tooltip } from 'antd';
import type { FC, MouseEvent } from 'react';
import { useState } from 'react';

import { i18nText } from '../../../shared/i18n/text';
import { copyTextToClipboard } from '../../../shared/ui/clipboard/copy-text';
import { FrontstageNodeActionButton } from './FrontstageNodeActionButton';
import { useBlockSettings } from '../lib/block-settings/registry-store';
import { prewarmFrontstageStudioEditor } from '../lib/jsx-studio/studio-demand';

// Deliver the window with the design action, never with the ordinary page.
const studioShell = { StudioWindow, StudioPending };
export type StudioShell = typeof studioShell;

type BlockHoverToolbarProps = {
  blockId: string;
  onEditCode: (shell: StudioShell) => void;
  onDelete: () => void;
  onRefresh?: () => void;
  isVisible: boolean;
  disabled?: boolean;
};

export const BlockHoverToolbar: FC<BlockHoverToolbarProps> = ({
  blockId,
  onEditCode,
  onDelete,
  onRefresh,
  isVisible,
  disabled = false
}) => {
  const { message } = AntdApp.useApp();
  const { modal } = AntdApp.useApp();
  const [isMoreMenuOpen, setIsMoreMenuOpen] = useState(false);
  const settings = useBlockSettings();

  const copyBlockUid = () => {
    void copyTextToClipboard(blockId).then(
      () => message.success(i18nText('frontstage', 'auto.uid_copied')),
      () => message.warning(i18nText('frontstage', 'auto.copy_uid_failed'))
    );
  };

  const menuAction = (action: () => void) => (event: MouseEvent) => {
    event.stopPropagation();
    setIsMoreMenuOpen(false);
    action();
  };

  return (
    <div
      className="frontstage-block-hover-actions"
      data-testid="frontstage-block-hover-actions"
      data-visible={isVisible ? 'true' : 'false'}
      onClick={(event) => event.stopPropagation()}
    >
      <Tooltip title={i18nText('frontstage', 'auto.move_or_sort_block')}>
        <FrontstageNodeActionButton
          aria-label={i18nText('frontstage', 'auto.move_or_sort_block')}
          className="frontstage-block-drag-handle"
          disabled={disabled}
          icon={<DragOutlined />}
        />
      </Tooltip>
      <Tooltip title={i18nText('frontstage', 'auto.edit_block')}>
        <FrontstageNodeActionButton
          aria-label={i18nText('frontstage', 'auto.edit_block')}
          disabled={disabled}
          icon={<CodeOutlined />}
          onFocus={prewarmFrontstageStudioEditor}
          onPointerEnter={disabled ? undefined : prewarmFrontstageStudioEditor}
          onClick={(event) => {
            event.stopPropagation();
            onEditCode(studioShell);
          }}
        />
      </Tooltip>
      <span className="frontstage-block-hover-actions__more-trigger">
        <FrontstageNodeActionButton
          aria-expanded={isMoreMenuOpen}
          aria-haspopup="menu"
          aria-label={i18nText('frontstage', 'auto.more_block_operations')}
          disabled={disabled}
          icon={<MenuOutlined />}
          onClick={(event) => {
            event.stopPropagation();
            setIsMoreMenuOpen((open) => !open);
          }}
        />
        {isMoreMenuOpen ? (
          <div className="frontstage-block-hover-actions__menu" role="menu">
            {settings.map((setting) => (
              <Button
                key={setting.id}
                block
                type="text"
                role="menuitem"
                disabled={disabled || setting.disabled}
                onClick={menuAction(setting.onSelect)}
              >
                {setting.label}
              </Button>
            ))}
            {settings.length > 0 && <Divider />}
            <Button
              block
              type="text"
              role="menuitem"
              disabled={disabled}
              onClick={menuAction(copyBlockUid)}
            >
              {i18nText('frontstage', 'auto.copy_uid')}
            </Button>
            {onRefresh ? (
              <Button
                block
                type="text"
                role="menuitem"
                icon={<ReloadOutlined />}
                disabled={disabled}
                onClick={menuAction(onRefresh)}
              >
                {i18nText('frontstage', 'auto.refresh')}
              </Button>
            ) : null}
            <Divider />
            <Button
              block
              danger
              type="text"
              role="menuitem"
              icon={<DeleteOutlined />}
              disabled={disabled}
              onClick={menuAction(() => {
                modal.confirm({
                  title: i18nText(
                    'frontstage',
                    'auto.confirm_delete_this_block'
                  ),
                  okText: i18nText('frontstage', 'auto.delete'),
                  cancelText: i18nText('frontstage', 'auto.cancel'),
                  okButtonProps: { danger: true },
                  onOk: onDelete
                });
              })}
            >
              {i18nText('frontstage', 'auto.delete')}
            </Button>
          </div>
        ) : null}
      </span>
    </div>
  );
};
