import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent
} from 'react';
import {
  Empty,
  Input,
  Button,
  Space,
  Tag,
  Tooltip,
  Typography
} from 'antd';

import { CollapseShell } from '../../../../../shared/ui/collapse-shell/CollapseShell';
import type { AgentFlowVariableGroup } from '../../../api/runtime';
import { i18nText } from '../../../../../shared/i18n/text';
import './debug-variables-pane.css';

function formatValue(value: unknown): string {
  if (typeof value === 'string') return value;
  if (
    typeof value === 'number' ||
    typeof value === 'boolean' ||
    value === null ||
    value === undefined
  ) {
    return String(value);
  }

  return JSON.stringify(value, null, 2);
}

function parseEditableValue(rawValue: string): unknown {
  if (rawValue === '') {
    return '';
  }

  try {
    return JSON.parse(rawValue);
  } catch {
    return rawValue;
  }
}

export interface SelectedVariableInfo {
  label: string;
  value: unknown;
  key: string;
  isReadOnly?: boolean;
}

const DEFAULT_SIDEBAR_WIDTH = 270;
const MIN_SIDEBAR_WIDTH = 140;

type VariableItem = AgentFlowVariableGroup['items'][number];

type Selection = {
  key: string;
  draft?: { source: unknown; artifactRef?: string; text: string };
};

function variableKey(groupIndex: number, itemIndex: number, item: VariableItem) {
  return `${groupIndex}:${itemIndex}:${item.key}`;
}

function resolveSelection(groups: AgentFlowVariableGroup[], key?: string) {
  let first: { item: VariableItem; selectionKey: string } | undefined;
  for (const [groupIndex, group] of groups.entries()) {
    for (const [itemIndex, item] of group.items.entries()) {
      const selectionKey = variableKey(groupIndex, itemIndex, item);
      if (!key || key === selectionKey) return { item, selectionKey };
      first ??= { item, selectionKey };
    }
  }
  return first;
}

export function DebugVariablesPane({
  groups,
  onSelectedChange,
  onSelectedValueChange,
  onLoadFullValue,
  sidebarWidth,
  sidebarMinWidth,
  sidebarMaxWidth,
  onSidebarResizeStart,
  onSidebarResizeKeyDown
}: {
  groups: AgentFlowVariableGroup[];
  onSelectedChange?: (info: SelectedVariableInfo | null) => void;
  onSelectedValueChange?: (key: string, value: unknown) => void;
  onLoadFullValue?: (artifactRef: string) => Promise<unknown>;
  sidebarWidth?: number;
  sidebarMinWidth?: number;
  sidebarMaxWidth?: number;
  onSidebarResizeStart?: (event: ReactMouseEvent<HTMLDivElement>) => void;
  onSidebarResizeKeyDown?: (event: ReactKeyboardEvent<HTMLDivElement>) => void;
}) {
  const [selection, setSelection] = useState<Selection>();
  const selected = resolveSelection(groups, selection?.key);
  const selectedItem = selected?.item;
  const selectedKey = selected?.selectionKey;
  const draft = selection?.draft;
  const value = selectedItem?.value;
  const artifactRef = selectedItem?.artifactRef;
  // Forget removed selections and obsolete edits, even if their source returns later.
  if (selection && selection.key !== selectedKey) {
    setSelection(undefined);
  } else if (
    draft &&
    selectedKey &&
    (!Object.is(draft.source, value) || draft.artifactRef !== artifactRef)
  ) {
    setSelection({ key: selectedKey });
  }
  const selectedValueText = draft?.text ?? formatValue(value);
  const effectiveSidebarWidth = Math.max(
    sidebarMinWidth ?? MIN_SIDEBAR_WIDTH,
    Math.min(sidebarWidth ?? DEFAULT_SIDEBAR_WIDTH, sidebarMaxWidth ?? Infinity)
  );

  const pendingLoad = useRef<{ request?: symbol }>({});
  useLayoutEffect(() => {
    const load = pendingLoad.current;
    return () => {
      load.request = undefined;
    };
  }, [selectedKey, artifactRef, value]);

  // The cache header also observes runtime refreshes/removals without a click.
  const key = selectedItem?.key;
  const label = selectedItem?.label;
  const isReadOnly = selectedItem?.isReadOnly;
  useEffect(() => {
    onSelectedChange?.(
      key !== undefined && label !== undefined
        ? { key, label, value, isReadOnly }
        : null
    );
  }, [selectedKey, key, label, value, isReadOnly, onSelectedChange]);

  function handleVariableValueBlur() {
    if (!selectedItem || selectedItem.isReadOnly) {
      return;
    }

    const nextValue = parseEditableValue(selectedValueText);

    onSelectedValueChange?.(selectedItem.key, nextValue);
  }

  async function handleLoadFullValue() {
    if (!selectedKey || !selectedItem?.artifactRef || !onLoadFullValue) {
      return;
    }

    const request = Symbol();
    pendingLoad.current.request = request;
    const fullValue = await onLoadFullValue(selectedItem.artifactRef);
    // Only the still-selected request may commit after the async read.
    if (pendingLoad.current.request === request) {
      setSelection({
        key: selectedKey,
        draft: { source: value, artifactRef, text: formatValue(fullValue) }
      });
      onSelectedValueChange?.(selectedItem.key, fullValue);
      onSelectedChange?.({
        label: selectedItem.label,
        value: fullValue,
        key: selectedItem.key,
        isReadOnly: selectedItem.isReadOnly
      });
    }
  }

  if (groups.length === 0) {
    return (
      <div className="agent-flow-editor__debug-console-pane">
        <Empty
          description={i18nText(
            'agentFlow',
            'auto.currently_variable_snapshot'
          )}
          image={Empty.PRESENTED_IMAGE_SIMPLE}
        />
      </div>
    );
  }

  const defaultGroupKeys = groups.map(
    (group, index) => `${index}:${group.title}`
  );

  return (
    <div className="agent-flow-editor__debug-console-pane agent-flow-editor__debug-variables-pane">
      <div
        className="agent-flow-editor__debug-variables-sidebar"
        style={{ width: effectiveSidebarWidth }}
        data-testid="agent-flow-editor-variable-cache-sidebar"
      >
        <CollapseShell
          defaultActiveKey={defaultGroupKeys}
          expandIconPosition="end"
          className="agent-flow-editor__debug-variables-collapse"
          variant="compact"
          items={groups.map((group, groupIndex) => {
            const groupKey = `${groupIndex}:${group.title}`;

            return {
              key: groupKey,
              header: (
                <Typography.Text
                  ellipsis={{ tooltip: false }}
                  className="agent-flow-editor__debug-variables-group-title"
                >
                  {group.title}
                </Typography.Text>
              ),
              children: (
                <div className="agent-flow-editor__debug-variables-group">
                  {group.items.map((item, itemIndex) => {
                    const selectionKey = variableKey(groupIndex, itemIndex, item);

                    return (
                      <button
                        type="button"
                        aria-pressed={selectedKey === selectionKey}
                        key={selectionKey}
                        className={`agent-flow-editor__debug-variables-item ${
                          selectedKey === selectionKey ? 'is-selected' : ''
                        }`}
                        onClick={() => {
                          if (selectionKey !== selectedKey) {
                            setSelection({ key: selectionKey });
                          }
                        }}
                      >
                        <Tooltip title={item.label} placement="top">
                          <span className="agent-flow-editor__debug-variables-item-text">
                            <Typography.Text ellipsis={{ tooltip: false }}>
                              {item.label}
                            </Typography.Text>
                            {item.helperText ? (
                              <Typography.Text
                                className="agent-flow-editor__debug-variables-item-helper"
                                ellipsis={{ tooltip: false }}
                                type="secondary"
                              >
                                {item.helperText}
                              </Typography.Text>
                            ) : null}
                          </span>
                        </Tooltip>
                      </button>
                    );
                  })}
                </div>
              )
            };
          })}
        />
      </div>
      <div
        aria-label={i18nText('agentFlow', 'auto.adjust_variable_list_width')}
        aria-orientation="vertical"
        className="agent-flow-editor__debug-variables-resize-handle"
        onMouseDown={onSidebarResizeStart}
        onKeyDown={onSidebarResizeKeyDown}
        tabIndex={0}
        aria-valuenow={effectiveSidebarWidth}
        aria-valuemin={sidebarMinWidth ?? MIN_SIDEBAR_WIDTH}
        aria-valuemax={sidebarMaxWidth}
        role="separator"
      />
      <div className="agent-flow-editor__debug-variables-detail">
        {selectedItem && selectedKey ? (
          <>
            {selectedItem.isTruncated && selectedItem.artifactRef ? (
              <Space
                className="agent-flow-editor__debug-variables-artifact-toolbar"
                size={8}
                wrap
              >
                <Tag color="warning">
                  {i18nText('agentFlow', 'auto.truncated')}
                </Tag>
                <Button size="small" onClick={handleLoadFullValue}>
                  {i18nText('agentFlow', 'auto.load_full_value')}
                </Button>
              </Space>
            ) : null}
            <Input.TextArea
              key={selectedKey}
              style={{ height: '100%' }}
              aria-label={i18nText('agentFlow', 'auto.variable_value_edit_box')}
              className="agent-flow-editor__debug-variables-detail-value"
              disabled={selectedItem.isReadOnly || selectedItem.isTruncated}
              onBlur={handleVariableValueBlur}
              onChange={(event) =>
                setSelection({
                  key: selectedKey,
                  draft: { source: value, artifactRef, text: event.target.value }
                })
              }
              value={selectedValueText}
              placeholder={
                selectedItem.isReadOnly
                  ? i18nText('agentFlow', 'auto.system_variables_edited')
                  : undefined
              }
            />
          </>
        ) : (
          <div className="agent-flow-editor__debug-variables-detail-empty">
            <Empty
              description={i18nText(
                'agentFlow',
                'auto.select_variable_left_view_details'
              )}
              image={Empty.PRESENTED_IMAGE_SIMPLE}
            />
          </div>
        )}
      </div>
    </div>
  );
}
