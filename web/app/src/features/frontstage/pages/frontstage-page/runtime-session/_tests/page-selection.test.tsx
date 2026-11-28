import { act, renderHook, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { usePageTreeWorkspace } from '../../use-page-tree-workspace';

const initialPageTree = [
  { id: 'a', title: 'A', kind: 'page' as const },
  { id: 'b', title: 'B', kind: 'page' as const }
];

test('route navigation does not temporarily replace the outgoing page runtime scope', async () => {
  const onNavigatePage = vi.fn();
  const { result, rerender } = renderHook(
    ({ pageId }) =>
      usePageTreeWorkspace({
        autoSelectFirstPage: true,
        pageId,
        initialPageTree,
        onNavigatePage
      }),
    { initialProps: { pageId: 'a' } }
  );
  act(() => result.current.handleSelectPage('b'));
  expect(onNavigatePage).toHaveBeenCalledWith('b');
  expect(result.current.selectedPageId).toBe('a');
  rerender({ pageId: 'b' });
  await waitFor(() => expect(result.current.selectedPageId).toBe('b'));
});

test('standalone page selection without a route owner remains interactive', () => {
  const { result } = renderHook(() =>
    usePageTreeWorkspace({ initialPageTree, autoSelectFirstPage: true })
  );
  act(() => result.current.handleSelectPage('b'));
  expect(result.current.selectedPageId).toBe('b');
});

test('drag reordering retains the scoped route parent in the backend request', async () => {
  const onMovePageNode = vi.fn().mockResolvedValue(undefined);
  const { result } = renderHook(() =>
    usePageTreeWorkspace({
      initialPageTree,
      autoSelectFirstPage: true,
      pageTreeRootId: 'route-1',
      onMovePageNode
    })
  );
  await act(async () =>
    result.current.handleMoveNodeToPosition('b', 'a', 'before')
  );
  expect(result.current.pageTree.map((node) => node.id)).toEqual(['b', 'a']);
  expect(onMovePageNode).toHaveBeenCalledWith('b', {
    parentId: 'route-1',
    rank: '000000'
  });
});

function deferredTreeWrite() {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<void>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

test('a fresh tree snapshot does not settle an in-flight tree write', async () => {
  const write = deferredTreeWrite();
  const { result, rerender } = renderHook(
    ({ tree }) =>
      usePageTreeWorkspace({
        initialPageTree: tree,
        autoSelectFirstPage: true,
        onMovePageNode: () => write.promise
      }),
    { initialProps: { tree: initialPageTree } }
  );
  act(() => {
    void result.current.handleMoveNodeToPosition('b', 'a', 'before');
  });
  expect(result.current.isOperationPending).toBe(true);
  const freshTree = [
    initialPageTree[0],
    { ...initialPageTree[1], title: 'New B' }
  ];
  rerender({ tree: freshTree });
  expect(result.current.pageTree[1]?.title).toBe('New B');
  expect(result.current.isOperationPending).toBe(true);
  await act(async () => write.reject(new Error('failed move')));
  expect(result.current.operationStatus).toBe('error');
  rerender({ tree: [...freshTree] });
  expect(result.current.operationStatus).toBe('idle');
});

test('replacing the tree form closes its picker and ignores the prior form completion', async () => {
  const write = deferredTreeWrite();
  const { result } = renderHook(() =>
    usePageTreeWorkspace({
      initialPageTree,
      autoSelectFirstPage: true,
      onCreateGroupNode: () => write.promise
    })
  );
  vi.spyOn(result.current.pageTreeForm, 'validateFields').mockResolvedValue({
    title: 'A'
  });
  act(() => result.current.handleAddGroup());
  act(() => result.current.setIsPageTreeIconPickerOpen(true));
  expect(result.current.isPageTreeIconPickerOpen).toBe(true);
  await act(async () => {
    void result.current.handleSubmitPageTreeForm();
  });
  expect(result.current.isOperationPending).toBe(true);
  act(() => {
    result.current.setPageTreeFormDialog(null);
    result.current.handleRenameNode(initialPageTree[1]);
  });
  expect(result.current.pageTreeFormDialog).toMatchObject({
    kind: 'rename',
    nodeId: 'b'
  });
  expect(result.current.isPageTreeIconPickerOpen).toBe(false);
  await act(async () => write.resolve());
  expect(result.current.pageTreeFormDialog).toMatchObject({
    kind: 'rename',
    nodeId: 'b'
  });
});
