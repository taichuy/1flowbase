import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, test } from 'vitest';
import { i18nText } from '../../../../../../../shared/i18n/text';
import { JsonSchemaEditorContent } from '../JsonSchemaSettingsPanel';

test('the named field action group deletes only its own schema row', () => {
  render(<JsonSchemaEditorContent schema={{ type: 'object', properties: {
    keep: { type: 'string' }, remove: { type: 'string' }
  } }} />);
  const label = (key: string) => i18nText('agentFlow', key, { value1: 'remove' });
  const group = screen.getByRole('group', { name: label('auto.schema_field_actions') });
  fireEvent.click(within(group).getByRole('button', { name: label('auto.delete_schema_field') }));
  expect(screen.queryByDisplayValue('remove')).not.toBeInTheDocument();
  expect(screen.getByDisplayValue('keep')).toBeInTheDocument();
});
