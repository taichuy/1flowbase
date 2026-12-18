import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { DataModelTable } from '../../components/data-models/DataModelTable';
import './data-models-page.fixtures';
import { contactsModel, setDataModelsPageBreakpoint } from './support';

test('mobile model selection uses a native button separate from keyboard and click edit actions', () => {
  const mobile = { xs: true, md: false };
  setDataModelsPageBreakpoint(mobile);
  const select = vi.fn();
  const edit = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <DataModelTable
        models={[contactsModel]}
        selectedSource={null}
        selectedModelId={null}
        page={1}
        pageSize={20}
        total={1}
        onPageChange={vi.fn()}
        loading={false}
        saving={false}
        onSelectModel={select}
        onEditModel={edit}
        onDeleteModel={vi.fn()}
        onCreateModel={vi.fn()}
        onUpdateModel={vi.fn()}
      />
    </QueryClientProvider>
  );
  const open = screen.getByRole('button', { name: 'Contacts' });
  expect(open.tagName).toBe('BUTTON');
  const editButton = screen.getByRole('button', { name: '编辑' });
  for (const key of ['Enter', ' ']) fireEvent.keyDown(editButton, { key });
  fireEvent.click(editButton);
  expect(edit).toHaveBeenCalledExactlyOnceWith(contactsModel);
  expect(select).not.toHaveBeenCalled();
  fireEvent.click(open);
  expect(select).toHaveBeenCalledExactlyOnceWith(contactsModel);
});
