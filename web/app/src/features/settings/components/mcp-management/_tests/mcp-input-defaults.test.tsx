import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { expect, test, vi } from 'vitest';
import { McpInputMappingEditor } from '../McpInputMappingEditor';
import {
  normalizeInputMapping,
  parseMappingDefault,
  mappingDefaultError
} from '../mcp-input-mapping-model';

vi.mock(
  '../../../../agent-flow/components/detail/fields/json-schema/JsonSchemaSettingsPanel',
  () => ({
    InlineJsonCodeEditor: ({ ariaLabel, value, onChange }: {
      ariaLabel: string;
      value: string;
      onChange: (value: string) => void;
    }) => <textarea aria-label={ariaLabel} value={value} onChange={(event) => onChange(event.target.value)} />
  })
);

const initial = {
  interface_parameters: [
    {
      name: 'count',
      field_type: 'integer',
      parameter_type: 'json_body',
      required: true
    }
  ],
  mappings: [
    { interface_param: 'count', mcp_param: 'body.count', required: true }
  ]
};

test('editing defaults and hidden state survives parent updates and reports missing required defaults', async () => {
  const changed = vi.fn();
  const valid = vi.fn();
  function Editor() {
    const [value, setValue] = useState<unknown>(initial);
    return (
      <McpInputMappingEditor
        value={value}
        onValidityChange={valid}
        onChange={(next) => {
          changed(next);
          setValue(next);
        }}
      />
    );
  }
  render(<Editor />);
  const tabs = screen.getAllByRole('tab');
  fireEvent.click(tabs[1]);
  fireEvent.click(screen.getByRole('checkbox', { name: 'hidden count' }));
  expect(valid).toHaveBeenLastCalledWith(false);
  fireEvent.change(
    screen.getByRole('textbox', { name: 'default_value count' }),
    { target: { value: '0' } }
  );
  expect(valid).toHaveBeenLastCalledWith(true);
  expect(changed.mock.lastCall?.[0].mappings[0]).toMatchObject({
    hidden: true,
    default_value: 0
  });
  expect(
    screen.getByRole('textbox', { name: 'default_value count' })
  ).toHaveValue('0');
  fireEvent.change(
    screen.getByRole('textbox', { name: 'default_value count' }),
    { target: { value: 'nope' } }
  );
  expect(valid).toHaveBeenLastCalledWith(false);
});

test('publishes externally loaded validity and keeps invalid JSON out of the committed mapping', async () => {
  const invalid = { ...initial, mappings: [{ ...initial.mappings[0], hidden: true }] };
  const onChange = vi.fn();
  function SaveGate({ mapping, revision }: { mapping: unknown; revision: number }) {
    const [valid, setValid] = useState(true);
    return (
      <>
        <McpInputMappingEditor value={mapping} resetKey={revision} onChange={onChange} onValidityChange={setValid} />
        <button disabled={!valid}>Save mapping</button>
      </>
    );
  }
  const view = render(<SaveGate mapping={invalid} revision={1} />);
  const save = screen.getByRole('button', { name: 'Save mapping' });
  expect(save).toBeDisabled();
  view.rerender(<SaveGate mapping={initial} revision={2} />);
  expect(save).toBeEnabled();

  await act(async () => { fireEvent.click(screen.getByRole('tab', { name: 'JSON 解析' })); });
  const json = await screen.findByRole('textbox', { name: 'input_mapping JSON' });
  fireEvent.change(json, { target: { value: '{' } });
  expect(save).toBeDisabled();
  expect(onChange).not.toHaveBeenCalled();

  view.rerender(<SaveGate mapping={initial} revision={3} />);
  expect(save).toBeEnabled();
  expect(json).not.toHaveValue('{');
  expect(onChange).not.toHaveBeenCalled();
});

test('mapping options preserve repeated descriptor order and omit mapped and hidden call parameters', async () => {
  const descriptor = initial.interface_parameters[0]!;
  const value = {
    ...initial,
    interface_parameters: [
      { ...descriptor, name: 'first' },
      descriptor,
      { ...descriptor, name: 'des_id', source: { kind: 'mcp_call' } },
      { ...descriptor, name: 'second' },
      { ...descriptor, name: 'first', parameter_type: 'url' }
    ]
  };
  render(<McpInputMappingEditor value={value} onChange={vi.fn()} />);
  fireEvent.click(screen.getByRole('tab', { name: '映射层' }));
  const picker = screen.getByRole('combobox', { name: 'interface_param' });
  await act(async () => { fireEvent.mouseDown(picker); });
  const options = document.querySelectorAll('.ant-select-item-option-content');
  expect(Array.from(options, (option) => option.textContent)).toEqual(['first', 'second', 'first']);
});

test('normalization preserves configured values and parser retains JSON types', () => {
  for (const value of [false, 0, [], {}, 'hello']) {
    const normalized = normalizeInputMapping({
      ...initial,
      mappings: [{ ...initial.mappings[0], hidden: true, default_value: value }]
    });
    expect(normalized.mappings[0]).toMatchObject({
      hidden: true,
      default_value: value
    });
  }
  expect(parseMappingDefault('false', 'boolean')).toBe(false);
  expect(parseMappingDefault('[]', 'array<string>')).toEqual([]);
  expect(parseMappingDefault('0', 'string')).toBe('0');
  expect(parseMappingDefault('', 'string')).toBeNull();
  expect(
    mappingDefaultError(normalizeInputMapping(initial).mappings[0])
  ).toBeUndefined();
});
