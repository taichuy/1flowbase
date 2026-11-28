import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { McpToolDebugPanel } from '../McpToolDebugPanel';

vi.mock('../../../../../state/console-operation-access', () => ({
  useConsoleOperationAccess: () => (operation: string) => operation === 'mcp.debug.execute'
}));

test('projects only ordered business fields and retains the edited field during a debug request', async () => {
  let complete!: (result: { done: boolean }) => void;
  const executeDebug = vi.fn(() => new Promise<{ done: boolean }>((resolve) => { complete = resolve; }));
  render(
    <McpToolDebugPanel
      executeDebug={executeDebug}
      interfaceId="example.operation"
      inputMapping={{
        interface_parameters: [
          { name: 'label', field_type: 'string', parameter_type: 'url' },
          { name: 'enabled', field_type: 'boolean', parameter_type: 'json_body' },
          { name: 'enabled', field_type: 'string', parameter_type: 'url' }
        ],
        mappings: [
          { interface_param: 'label', mcp_param: 'label' },
          { interface_param: 'des_id', mcp_param: 'des_id', source: { kind: 'mcp_call', path: 'des_id' } },
          { interface_param: 'enabled', mcp_param: 'body.enabled' }
        ]
      }}
      outputMapping={{}}
    />
  );
  const edit = screen.getByRole('textbox', { name: 'label' });
  const enabled = screen.getByRole('checkbox', { name: 'body.enabled' });
  expect(edit.compareDocumentPosition(enabled) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(screen.queryByLabelText('des_id')).not.toBeInTheDocument();
  fireEvent.click(enabled);
  await act(async () => { edit.focus(); });
  fireEvent.change(edit, { target: { value: 'updated' } });
  expect(screen.getByRole('textbox', { name: 'label' })).toBe(edit);
  expect(edit).toHaveFocus();

  const run = screen.getByRole('button', { name: '运行' });
  fireEvent.click(run);
  expect(executeDebug).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ mcp_arguments: { label: 'updated', body: { enabled: true } } }),
    ''
  );
  expect(run).toBeDisabled();
  await act(async () => { complete({ done: true }); });
  await waitFor(() => expect(screen.getByLabelText('返回值 JSON')).toHaveTextContent('"done"'));
  expect(run).toBeEnabled();
  expect(screen.getByRole('textbox', { name: 'label' })).toBe(edit);
  expect(edit).toHaveValue('updated');
  expect(edit).toHaveFocus();
});
