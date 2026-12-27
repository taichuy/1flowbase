import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { getNotificationUnreadCount } from '@1flowbase/api-client';
import { seedStyleBoundaryCommonFetch } from '../scene-fixtures/common-fetch';

let originalFetch: typeof fetch;

beforeEach(() => {
  originalFetch = globalThis.fetch;
});

afterEach(() => {
  globalThis.fetch = originalFetch;
  vi.restoreAllMocks();
});

test('common shell fixture serves the real unread consumer without an API server', async () => {
  const fallback = vi.fn(
    async () => new Response('unhandled', { status: 503 })
  );
  globalThis.fetch = fallback;
  seedStyleBoundaryCommonFetch();

  expect(await getNotificationUnreadCount()).toEqual({ unread_count: 1 });
  expect(fallback).not.toHaveBeenCalled();
});

test('unrelated HTTP URLs and methods keep the original transport and errors', async () => {
  const fallback = vi.fn(
    async () => new Response('unhandled', { status: 503 })
  );
  globalThis.fetch = fallback;
  seedStyleBoundaryCommonFetch();
  const requests: Array<[string, RequestInit?]> = [
    ['/api/console/other'],
    ['https://other.example/api/console/notifications/messages/unread-count'],
    ['/api/console/notifications/messages/unread-count', { method: 'POST' }]
  ];
  for (const [url, init] of requests) {
    expect((await fetch(url, init)).status).toBe(503);
    expect(fallback).toHaveBeenLastCalledWith(url, init);
  }
});
