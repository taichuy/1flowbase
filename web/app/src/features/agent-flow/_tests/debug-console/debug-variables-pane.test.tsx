import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, test, vi } from 'vitest';

import type { AgentFlowVariableGroup } from '../../api/runtime';
import { DebugVariablesPane } from '../../components/debug-console/variables/DebugVariablesPane';

describe('DebugVariablesPane', () => {
  test('keeps duplicate variable paths selectable across groups', async () => {
    const groups: AgentFlowVariableGroup[] = [
      {
        title: 'Input Variables',
        items: [
          {
            key: 'node-start.query',
            label: 'Start/query',
            value: 'input query'
          }
        ]
      },
      {
        title: 'Node Outputs',
        items: [
          {
            key: 'node-start.query',
            label: 'Start/query',
            helperText: '用户问题',
            value: 'output query'
          }
        ]
      }
    ];
    const onSelectedChange = vi.fn();

    render(
      <DebugVariablesPane groups={groups} onSelectedChange={onSelectedChange} />
    );

    expect(screen.getByLabelText('变量值编辑框')).toHaveValue('input query');

    const group = screen.getByRole('button', { name: /Input Variables/ });
    fireEvent.click(group);
    expect(group).toHaveAttribute('aria-expanded', 'false');
    expect(screen.getByLabelText('变量值编辑框')).toHaveValue('input query');
    fireEvent.click(group);
    expect(group).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(screen.getAllByText('Start/query')[1]);

    expect(screen.getByLabelText('变量值编辑框')).toHaveValue('output query');
    expect(screen.getByText('用户问题')).toBeInTheDocument();
    expect(onSelectedChange).toHaveBeenLastCalledWith({
      key: 'node-start.query',
      label: 'Start/query',
      value: 'output query',
      isReadOnly: undefined
    });
  });

  test('publishes updated selection, falls back after removal, and commits edits only on blur', () => {
    const a = { key: 'query', label: 'First', value: 'first' };
    const b = { key: 'query', label: 'Second', value: 'second' };
    const onSelectedChange = vi.fn();
    const onSelectedValueChange = vi.fn();
    const pane = (items: AgentFlowVariableGroup['items']) => (
      <DebugVariablesPane
        groups={items.length ? [{ title: 'Inputs', items }] : []}
        onSelectedChange={onSelectedChange}
        onSelectedValueChange={onSelectedValueChange}
      />
    );
    const editor = () => screen.getByLabelText('变量值编辑框');
    const { rerender } = render(pane([a, b]));
    expect(editor()).toHaveValue('first');
    expect(onSelectedChange).toHaveBeenCalledExactlyOnceWith({ ...a, isReadOnly: undefined });
    fireEvent.click(screen.getByRole('button', { name: 'Second' }));
    fireEvent.change(editor(), { target: { value: '{"draft":true}' } });
    expect(onSelectedValueChange).not.toHaveBeenCalled();
    expect(onSelectedChange).toHaveBeenLastCalledWith({ ...b, isReadOnly: undefined });
    rerender(pane([{ ...a }, { ...b }]));
    expect(editor()).toHaveValue('{"draft":true}');
    fireEvent.blur(editor());
    expect(onSelectedValueChange).toHaveBeenCalledExactlyOnceWith('query', { draft: true });

    const refreshed = { ...b, value: 'second from runtime' };
    rerender(pane([a, refreshed]));
    expect(editor()).toHaveValue(refreshed.value);
    expect(onSelectedChange).toHaveBeenLastCalledWith({ ...refreshed, isReadOnly: undefined });
    rerender(pane([a]));
    expect(editor()).toHaveValue(a.value);
    expect(onSelectedChange).toHaveBeenLastCalledWith({ ...a, isReadOnly: undefined });
    rerender(pane([a, b]));
    expect(editor()).toHaveValue(a.value);
    rerender(pane([]));
    expect(screen.queryByLabelText('变量值编辑框')).not.toBeInTheDocument();
    expect(onSelectedChange).toHaveBeenLastCalledWith(null);
  });

  test('ignores a late artifact after selecting another variable', async () => {
    const pending = Promise.resolve('late value');
    const commit = vi.fn();
    const notify = vi.fn();
    render(
      <DebugVariablesPane
        groups={[{
          title: 'Outputs',
          items: [
            { key: 'a', label: 'A', value: 'preview', artifactRef: 'ref', isTruncated: true },
            { key: 'b', label: 'B', value: 'current' }
          ]
        }]}
        onLoadFullValue={() => pending}
        onSelectedValueChange={commit}
        onSelectedChange={notify}
      />
    );
    fireEvent.click(screen.getByRole('button', { name: '加载完整值' }));
    fireEvent.click(screen.getByRole('button', { name: 'B' }));
    await act(async () => { await pending; });
    expect(screen.getByRole('textbox')).toHaveValue('current');
    expect(commit).not.toHaveBeenCalled();
    expect(notify).toHaveBeenLastCalledWith(expect.objectContaining({ key: 'b' }));
  });

  test('loads full runtime artifact value on explicit action', async () => {
    const groups: AgentFlowVariableGroup[] = [
      {
        title: 'Node Outputs',
        items: [
          {
            key: 'node-llm.text',
            label: 'LLM/text',
            value: {
              __runtime_debug_artifact: true,
              is_truncated: true,
              original_size_bytes: 4096,
              preview_size_bytes: 32,
              content_type: 'application/json',
              artifact_ref: 'artifact-1',
              preview: '{"text":"preview'
            },
            isTruncated: true,
            artifactRef: 'artifact-1'
          }
        ]
      }
    ];
    const onLoadFullValue = vi.fn().mockResolvedValue({ text: '完整内容' });
    const onSelectedValueChange = vi.fn();

    render(
      <DebugVariablesPane
        groups={groups}
        onLoadFullValue={onLoadFullValue}
        onSelectedValueChange={onSelectedValueChange}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: '加载完整值' }));

    expect(onLoadFullValue).toHaveBeenCalledWith('artifact-1');
    await waitFor(() =>
      expect(screen.getByLabelText('变量值编辑框')).toHaveValue(
        JSON.stringify({ text: '完整内容' }, null, 2)
      )
    );
    expect(onSelectedValueChange).toHaveBeenCalledWith('node-llm.text', {
      text: '完整内容'
    });
  });
});
