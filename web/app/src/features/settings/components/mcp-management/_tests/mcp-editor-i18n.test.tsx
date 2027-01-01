import { fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';

import { appI18n } from '../../../../../shared/i18n/app-i18n';
import { McpInputMappingEditor } from '../McpInputMappingEditor';
import { McpToolDebugPanel } from '../McpToolDebugPanel';

vi.mock('../../../../../state/console-operation-access', () => ({
  useConsoleOperationAccess: () => (code: string) => code === 'mcp.debug.execute'
}));
vi.mock('../../../../../shared/code-block/monaco-runtime', () => ({
  loadMonacoEditorModule: async () => ({ default: () => null })
}));

afterEach(async () => {
  await appI18n.changeLanguage('zh_Hans');
});

const parameter = { name: 'payload', field_type: 'object', required: true };

const locales = [
  {
    locale: 'zh_Hans', actions: '调试操作', run: '运行', details: '查看完整内容',
    result: '返回值', full: '完整内容', required: 'body.data 是必填参数',
    invalid: 'body.data 请输入有效 JSON', mapping: '映射层', add: '添加', all: '全部', form: 'form'
  },
  {
    locale: 'en_US', actions: 'Debug actions', run: 'Run', details: 'View full content',
    result: 'Return value', full: 'Full content', required: 'body.data is required',
    invalid: 'Enter valid JSON for body.data', mapping: 'Mapping layer', add: 'Add', all: 'All', form: 'Form'
  }
];

test.each(locales)('$locale debug validation and results preserve argument paths and response modes', async (copy) => {
  await appI18n.changeLanguage(copy.locale);
  const executeDebug = vi.fn().mockResolvedValue({ ok: true });
  render(
    <McpToolDebugPanel
      interfaceId="test.echo"
      executeDebug={executeDebug}
      inputMapping={{
        interface_parameters: [{ ...parameter, parameter_type: 'json_body' }],
        mappings: [{ interface_param: 'payload', mcp_param: 'body.data', required: true }]
      }}
      outputMapping={{}}
    />
  );
  const actions = within(screen.getByRole('group', { name: copy.actions }));
  const run = actions.getByRole('button', { name: copy.run });
  const details = actions.getByRole('button', { name: copy.details });
  expect(run.textContent?.replace(/\s/g, '')).toBe(copy.run);
  expect(details).toHaveTextContent(copy.details);
  const input = screen.getByRole('textbox', { name: 'body.data' });
  fireEvent.click(run);
  expect(screen.getByRole('alert')).toHaveTextContent(copy.required);
  fireEvent.change(input, { target: { value: '{' } });
  fireEvent.click(details);
  expect(screen.getByRole('alert')).toHaveTextContent(copy.invalid);
  expect(executeDebug).not.toHaveBeenCalled();

  fireEvent.change(input, { target: { value: '{"id":1}' } });
  fireEvent.click(run);
  expect(await screen.findByLabelText(`${copy.result} JSON`)).toHaveTextContent('"ok": true');
  expect(executeDebug.mock.calls[0][0]).not.toHaveProperty('debug_response_mode');
  fireEvent.click(details);
  expect(await screen.findByLabelText(`${copy.full} JSON`)).toHaveTextContent('"ok": true');
  expect(executeDebug.mock.calls[1][0]).toMatchObject({
    debug_response_mode: 'debug_details',
    mcp_arguments: { body: { data: { id: 1 } } }
  });
});

test.each(locales)('$locale mapping actions keep the form wire value', async (copy) => {
  await appI18n.changeLanguage(copy.locale);
  const onChange = vi.fn();
  render(
    <McpInputMappingEditor
      value={{ interface_parameters: [{ ...parameter, parameter_type: 'form' }], mappings: [] }}
      onChange={onChange}
    />
  );
  expect(screen.getByText(copy.form)).toBeInTheDocument();
  fireEvent.click(screen.getByRole('tab', { name: copy.mapping }));
  const add = screen.getByRole('button', { name: copy.add });
  const all = screen.getByRole('button', { name: copy.all });
  expect(add).toHaveTextContent(copy.add);
  expect(add).toBeDisabled();
  expect(all).toHaveTextContent(copy.all);
  fireEvent.click(all);
  expect(onChange.mock.lastCall?.[0]).toMatchObject({
    interface_parameters: [{ name: 'payload', parameter_type: 'form' }],
    mappings: [{ interface_param: 'payload', mcp_param: 'payload' }]
  });
});
