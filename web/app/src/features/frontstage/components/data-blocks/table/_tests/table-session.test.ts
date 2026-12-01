import { expect, it } from 'vitest';
import {
  createTableBlockConfig,
  emptyDataFilter
} from '../../../../lib/data-blocks/types';
import {
  createTableSession,
  tableSessionReducer
} from '../runtime/table-session';

it('preserves prior cursors on back, replaces the forward branch, and resets on query changes', () => {
  const context = {
    ownerKey: 'orders',
    idField: 'id',
    inputs: {},
    variables: {},
    config: createTableBlockConfig({
      model_id: 'id',
      model_code: 'orders',
      data_source_id: null
    })
  };
  const first = createTableSession(context);
  const second = tableSessionReducer(first, {
    type: 'nextCursorPage',
    nextCursor: 'c2'
  });
  const back = tableSessionReducer(second, { type: 'previousCursorPage' });
  expect(back).toMatchObject({ page: 1, cursorStack: [null, 'c2'] });
  expect(
    tableSessionReducer(back, { type: 'nextCursorPage', nextCursor: 'new' })
  ).toMatchObject({ page: 2, cursorStack: [null, 'new'] });
  for (const event of [
    { type: 'paginate', page: 2, pageSize: second.pageSize + 10 },
    { type: 'sort', sort: { field: 'id', direction: 'desc' } },
    { type: 'filter', filter: emptyDataFilter(), context }
  ] as const) {
    expect(tableSessionReducer(second, event)).toMatchObject({
      page: 1,
      cursorStack: [null]
    });
  }
});
