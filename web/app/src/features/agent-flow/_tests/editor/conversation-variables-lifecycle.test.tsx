import { authenticateEditor } from '../fixtures/editor-auth';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';

import { ConversationVariablesPanel } from '../../components/editor/ConversationVariablesPanel';
import { appI18n } from '../../../../shared/i18n/app-i18n';

describe('ConversationVariablesPanel lifecycle', () => {
  beforeEach(async () => {
    authenticateEditor();
    await appI18n.changeLanguage('zh_Hans');
  });

  test('keeps cancelled edits private, commits locally, and adopts incoming definitions', async () => {
    const a = { name: 'FirstValue', valueType: 'string', description: 'first description' } as const;
    const b = { name: 'SecondValue', valueType: 'string', description: 'second description' } as const;
    const onSave = vi.fn();
    const onClose = vi.fn();
    const view = (variables: Array<typeof a | typeof b | typeof replacement>) => (
      <ConversationVariablesPanel variables={variables} onClose={onClose} onSave={onSave} />
    );
    const replacement = { name: 'ExternalValue', valueType: 'string', description: 'external description' } as const;
    const { rerender } = render(view([a, b]));
    const edit = () => fireEvent.click(screen.getByRole('button', { name: /编辑.*FirstValue/ }));
    const input = () => within(screen.getByRole('dialog')).getByPlaceholderText('ApiBaseUrl');
    edit();
    fireEvent.change(input(), { target: { value: 'Abandoned' } });
    expect(onSave).not.toHaveBeenCalled();
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: /取\s*消/ }));
    expect(onSave).not.toHaveBeenCalled();
    edit();
    expect(input()).toHaveValue(a.name);
    fireEvent.change(input(), { target: { value: 'CommittedValue' } });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: /保\s*存/ }));
    await waitFor(() => expect(onSave).toHaveBeenCalledExactlyOnceWith([{ ...a, name: 'CommittedValue' }, b]));
    expect(screen.getByRole('button', { name: /编辑.*CommittedValue/ })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /编辑.*FirstValue/ })).not.toBeInTheDocument();
    rerender(view([replacement]));
    expect(screen.getByRole('button', { name: /编辑.*ExternalValue/ })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /编辑.*CommittedValue/ })).not.toBeInTheDocument();
    expect(onSave).toHaveBeenCalledTimes(1);
  });
});
