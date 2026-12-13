import { beforeEach, describe, expect, test, vi } from 'vitest';
import { requestManagedService, fetchRecordCapabilities } from '@1flowbase/api-client';
import { request, peekCachedResponse, getRecordCapabilities } from '../runtime';
import {
  resetAuthStore,
  useAuthStore
} from '../../../../../../state/auth-store';

vi.mock('@1flowbase/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@1flowbase/api-client')>()),
  requestManagedService: vi.fn(),
  fetchRecordCapabilities: vi.fn()
}));

beforeEach(() => {
  vi.clearAllMocks();
  resetAuthStore();
});

describe('plugin settings capabilities bridge', () => {
  test('reads the current session for each call and forwards only resource identity', async () => {
    vi.mocked(fetchRecordCapabilities).mockResolvedValue({
      items: [
        {
          record_id: 'h1',
          allowed_actions: ['view'],
          can_manage_permissions: false
        }
      ]
    });
    const signal = new AbortController().signal;
    useAuthStore.setState({ csrfToken: 'session-a' });
    const first = await getRecordCapabilities('ssh', 'hosts', ['h1'], signal);
    expect(first.items[0].allowed_actions).toEqual(['view']);
    expect(fetchRecordCapabilities).toHaveBeenNthCalledWith(
      1,
      { plugin_code: 'ssh', resource_code: 'hosts', record_ids: ['h1'] },
      'session-a',
      undefined,
      signal
    );
    useAuthStore.setState({ csrfToken: 'session-b' });
    await getRecordCapabilities('ssh', 'hosts', ['h1']);
    expect(fetchRecordCapabilities).toHaveBeenNthCalledWith(
      2,
      { plugin_code: 'ssh', resource_code: 'hosts', record_ids: ['h1'] },
      'session-b',
      undefined,
      undefined
    );
  });
});

test('reload, TTL boundary, writes and scope changes preserve cache ownership', async () => {
  const options = { path: '/api/console/managed-services/demo/config' };
  const scope = JSON.stringify([null, null, null, null]);
  useAuthStore.setState({ sessionStatus: 'authenticated' });
  const storageKey = `1fb:ps:${scope}:${options.path}`;
  sessionStorage.setItem(storageKey, '"saved"');
  expect(request.peek).toBe(peekCachedResponse);
  expect(request.peek(options)).toBe('saved');
  const clock = vi.spyOn(Date, 'now').mockReturnValue(100_000);
  const fetch = vi.mocked(requestManagedService).mockResolvedValue('live');
  try {
    expect(await Promise.all([request(options), request(options)])).toEqual(['live','live']);
    clock.mockReturnValue(129_999);
    expect(await request(options)).toBe('live');
    expect(fetch).toHaveBeenCalledTimes(1);
    clock.mockReturnValue(130_000);
    let finish!: (v: string) => void;
    fetch.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    const stale = request(options);
    fetch.mockResolvedValueOnce('new');
    await request({ ...options, method: 'PUT' });
    finish('old');
    await stale;
    expect(await request(options)).toBe('new');
    expect(fetch).toHaveBeenCalledTimes(3);
    useAuthStore.setState({ actor: { id: 'other', account: 'other', current_workspace_id: 'w', effective_display_role: 'member' } });
    expect(request.peek(options)).toBeUndefined();
    expect(sessionStorage.getItem(storageKey)).toBeNull();
  } finally { clock.mockRestore(); }
});

test('no-store reads bypass snapshots, cached values and pending deduplication', async () => {
  useAuthStore.setState({ sessionStatus: 'authenticated' });
  const path = '/api/console/managed-services/demo/live';
  const fetch = vi.mocked(requestManagedService).mockResolvedValueOnce('cached').mockResolvedValueOnce('a').mockResolvedValueOnce('b');
  await request({ path });
  const read = () => request({ path, cache: 'no-store' });
  expect(await Promise.all([read(), read()])).toEqual(['a', 'b']);
  expect(fetch).toHaveBeenCalledTimes(3);
  expect(request.peek({ path })).toBe('cached');
  expect(await request({ path })).toBe('cached');
  const privatePath = `${path}/details`;
  fetch.mockResolvedValueOnce('private');
  expect(await request({ path: privatePath, cache: 'no-store' })).toBe('private');
  expect(request.peek({ path: privatePath })).toBeUndefined();
});
