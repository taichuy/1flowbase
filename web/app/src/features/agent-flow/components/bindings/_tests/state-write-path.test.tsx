import { fireEvent, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { StateWriteField } from '../StateWriteField';

test('normalizes the edited dotted path without changing its operator, source or sibling row', () => {
  const sibling = { path: ['unchanged'], operator: 'clear', source: null } as const;
  const otherRow = { ...sibling, path: [...sibling.path] };
  const edited = { path: ['old'], operator: 'append' as const, source: ['input'] };
  const onChange = vi.fn();
  render(
    <StateWriteField ariaLabel="state" onChange={onChange} options={[]} value={[otherRow, edited]} />
  );

  const pathInput = screen.getByRole('textbox', { name: 'state-1-path' });
  fireEvent.change(pathInput, { target: { value: '.   record .  .. value . ' } });
  fireEvent.change(pathInput, { target: { value: ' ..  . ' } });

  expect(onChange.mock.calls).toEqual([
    [[otherRow, { ...edited, path: ['record', 'value'] }]],
    [[otherRow, { ...edited, path: [] }]]
  ]);
  expect(onChange.mock.calls[0][0][0]).toBe(otherRow);
  expect(onChange.mock.calls[1][0][0]).toBe(otherRow);
});
