import { act, renderHook } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { FrontstageNativePreparationScheduler } from '../../../../lib/page-canvas/native-runtime-preparation';
import { useFrontstagePageRefresh } from '../use-frontstage-page-refresh';

function pendingRefresh() {
  let reject!: (error: Error) => void;
  const promise = new Promise<void>((_resolve, fail) => {
    reject = fail;
  });
  return { promise, reject };
}

test('a tab change clears pending or failed refresh state and fences outgoing receipts', async () => {
  const first = pendingRefresh();
  const second = pendingRefresh();
  const onRefreshPage = vi
    .fn<() => Promise<void>>()
    .mockReturnValueOnce(first.promise)
    .mockReturnValueOnce(second.promise)
    .mockResolvedValueOnce(undefined);
  const nativePreparations = {
    isValidating: false,
    validationError: null,
    preparations: new FrontstageNativePreparationScheduler(),
    retryValidation: vi.fn(),
    noteInteraction: vi.fn(),
    retryBlock: vi.fn(),
    refreshBlock: vi.fn()
  };
  const setSavedPageContent = vi.fn();
  const { result, rerender } = renderHook(
    ({ tabId }) =>
      useFrontstagePageRefresh({
        selectedPageId: 'page-1',
        tabId,
        onRefreshPage,
        isOperationPending: false,
        isPageContentSavePending: false,
        setSavedPageContent,
        rootBlocks: [],
        assemblyBlocks: [],
        pageCanvasNativePreparations: nativePreparations,
        assemblyRuntime: nativePreparations
      }),
    { initialProps: { tabId: 'tab-a' } }
  );

  const refresh = () =>
    act(() => {
      void result.current.handlePageRefresh();
    });
  refresh();
  expect(result.current.isPageRefreshPending).toBe(true);
  rerender({ tabId: 'tab-b' });
  expect(result.current.isPageRefreshPending).toBe(false);

  refresh();
  expect(onRefreshPage).toHaveBeenCalledTimes(2);
  await act(async () => first.reject(new Error('outgoing refresh failed')));
  expect(result.current.isPageRefreshPending).toBe(true);
  expect(result.current.pageRefreshError).toBeNull();
  await act(async () => second.reject(new Error('current refresh failed')));
  expect(result.current.isPageRefreshPending).toBe(false);
  expect(result.current.pageRefreshError).toBe('current refresh failed');
  rerender({ tabId: 'tab-c' });
  expect(result.current.pageRefreshError).toBeNull();
  await act(async () => result.current.handlePageRefresh());
  expect(onRefreshPage).toHaveBeenCalledTimes(3);
});
