import { act, renderHook } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { useAssistantRunResource } from '../use-assistant-run-resource';

function resource() {
  const requests: {
    applicationId: string;
    runId: string;
    resolve: (value: string) => void;
    reject: (error: Error) => void;
  }[] = [];
  const load = vi.fn((applicationId: string, runId: string) =>
    new Promise<string>((resolve, reject) => {
      requests.push({ applicationId, runId, resolve, reject });
    })
  );
  const view = renderHook(
    ({ runId, refresh, enabled }) => useAssistantRunResource({
      applicationId: 'app', runId, refresh, enabled, load
    }),
    { initialProps: { runId: 'a', refresh: 'running', enabled: true } }
  );
  const ids = () => requests.map(({ applicationId, runId }) => [applicationId, runId]);
  return { ...view, ids, requests };
}

const pending = { value: null, loading: true, failed: false };
const idle = { value: null, loading: false, failed: false };

test('a return to the same run ID starts a different visit', async () => {
  const { result, rerender, ids, requests } = resource();
  rerender({ runId: 'b', refresh: 'running', enabled: true });
  rerender({ runId: 'a', refresh: 'running', enabled: true });
  expect(ids()).toEqual([['app', 'a'], ['app', 'b'], ['app', 'a']]);
  await act(async () => {
    requests[0].resolve('retired A');
    requests[1].reject(new Error('retired B'));
  });
  expect(result.current).toEqual(pending);
  await act(async () => requests[2].resolve('latest A'));
  expect(result.current).toEqual({ value: 'latest A', loading: false, failed: false });
});

test('status refresh retains same-run data; disabled snapshot hides all retired receipts', async () => {
  const { result, rerender, ids, requests } = resource();
  await act(async () => requests[0].resolve('current activity'));
  rerender({ runId: 'a', refresh: 'terminal', enabled: true });
  expect(result.current).toEqual({ value: 'current activity', loading: true, failed: false });
  await act(async () => requests[1].reject(new Error('refresh failed')));
  expect(result.current).toEqual({ value: 'current activity', loading: false, failed: true });
  rerender({ runId: 'a', refresh: 'terminal', enabled: false });
  expect(result.current).toEqual(idle);
  expect(ids()).toEqual([['app', 'a'], ['app', 'a']]);
  rerender({ runId: 'a', refresh: 'terminal', enabled: true });
  expect(result.current).toEqual(pending);
  await act(async () => requests[2].resolve('new snapshot'));
  expect(result.current).toEqual({ value: 'new snapshot', loading: false, failed: false });
});
