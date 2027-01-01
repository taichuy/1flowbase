// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import {
  discardDocumentLoginEntryDiscovery,
  startDocumentAuthDiscovery,
  takeDocumentLoginEntryDiscovery,
  takeDocumentSessionDiscovery
} from '../document-start-discovery';
import {
  consumeLoginEntryDiscovery,
  discardLoginEntryDiscovery,
  startLoginEntryDiscovery
} from '../login-entry-discovery';
import {
  resetAuthSessionDiscovery,
  startAuthSessionDiscovery
} from '../auth-session-discovery';
import {
  fetchCurrentMe,
  fetchCurrentSession,
  fetchLoginEntries
} from '../session';

vi.mock('../session', () => ({
  fetchCurrentMe: vi.fn(),
  fetchCurrentSession: vi.fn(),
  fetchLoginEntries: vi.fn()
}));

const entries = { default_login_entry_id: 'local', login_entries: [] };
beforeEach(() => {
  window.history.replaceState({}, '', '/sign-in');
  Reflect.deleteProperty(window, '__oneflowbaseSignInDiscovery');
  vi.mocked(fetchLoginEntries).mockResolvedValue(entries);
});
afterEach(() => {
  discardLoginEntryDiscovery();
  resetAuthSessionDiscovery();
  Reflect.deleteProperty(window, '__oneflowbaseSignInDiscovery');
  vi.resetAllMocks();
});

test('starts session and entries together, exactly once per document, outside React', async () => {
  const pendingSession = new Promise<
    Awaited<ReturnType<typeof fetchCurrentSession>>
  >(() => {});
  vi.mocked(fetchCurrentSession).mockReturnValue(pendingSession);
  startDocumentAuthDiscovery();
  startDocumentAuthDiscovery();
  expect(fetchCurrentSession).toHaveBeenCalledTimes(1);
  expect(fetchLoginEntries).toHaveBeenCalledTimes(1);
  expect(takeDocumentSessionDiscovery()).toBe(pendingSession);
  expect(takeDocumentSessionDiscovery()).toBeUndefined();
  await expect(takeDocumentLoginEntryDiscovery()).resolves.toBe(entries);
  expect(takeDocumentLoginEntryDiscovery()).toBeUndefined();
  startDocumentAuthDiscovery();
  expect(fetchCurrentSession).toHaveBeenCalledTimes(1);
});

test('starts session and entries on root / when served the credential-free opening document', async () => {
  window.history.replaceState({}, '', '/');
  const pendingSession = new Promise<
    Awaited<ReturnType<typeof fetchCurrentSession>>
  >(() => {});
  vi.mocked(fetchCurrentSession).mockReturnValue(pendingSession);
  startDocumentAuthDiscovery();
  expect(fetchCurrentSession).toHaveBeenCalledTimes(1);
  expect(fetchLoginEntries).toHaveBeenCalledTimes(1);
  expect(takeDocumentSessionDiscovery()).toBe(pendingSession);
  await expect(takeDocumentLoginEntryDiscovery()).resolves.toBe(entries);
});

test('does not speculate session or entries for unrelated routes', () => {
  window.history.replaceState({}, '', '/mcp/authorize?request_id=one');
  startDocumentAuthDiscovery();
  expect(fetchCurrentSession).not.toHaveBeenCalled();
  expect(fetchLoginEntries).not.toHaveBeenCalled();
});

test('resolved inline entries reach bootstrap and StrictMode consumers without a duplicate', async () => {
  vi.mocked(fetchCurrentSession).mockRejectedValue(new Error('anonymous'));
  startDocumentAuthDiscovery();
  await Promise.resolve();
  startLoginEntryDiscovery();
  const firstMount = consumeLoginEntryDiscovery();
  const strictRemount = consumeLoginEntryDiscovery();
  expect(strictRemount).toBe(firstMount);
  await expect(firstMount).resolves.toBe(entries);
  expect(fetchLoginEntries).toHaveBeenCalledTimes(1);
  await consumeLoginEntryDiscovery();
  expect(fetchLoginEntries).toHaveBeenCalledTimes(2);
});

test('consumes the inline session with existing anonymous/error semantics', async () => {
  vi.mocked(fetchCurrentSession).mockRejectedValue({ status: 401 });
  startDocumentAuthDiscovery();
  await expect(startAuthSessionDiscovery()).resolves.toEqual({
    status: 'anonymous'
  });
  expect(fetchCurrentSession).toHaveBeenCalledTimes(1);
  expect(fetchCurrentMe).not.toHaveBeenCalled();
});

test('failed inline entry discovery reaches its consumer and does not poison a revisit', async () => {
  vi.mocked(fetchCurrentSession).mockRejectedValue({ status: 401 });
  vi.mocked(fetchLoginEntries).mockRejectedValueOnce(new Error('offline'));
  startDocumentAuthDiscovery();
  await expect(consumeLoginEntryDiscovery()).rejects.toThrow('offline');
  await expect(consumeLoginEntryDiscovery()).resolves.toEqual(entries);
  expect(fetchLoginEntries).toHaveBeenCalledTimes(2);
});

test('discard on authentication prevents later consumers from using anonymous data', async () => {
  vi.mocked(fetchCurrentSession).mockRejectedValue({ status: 401 });
  startDocumentAuthDiscovery();
  discardDocumentLoginEntryDiscovery();
  await consumeLoginEntryDiscovery();
  expect(fetchLoginEntries).toHaveBeenCalledTimes(2);
});

for (const path of ['/sign-in', '/route/pages/42']) {
  for (const endpoint of ['session', 'me']) {
    test.each([200, 401, 403, 408, 500, 502, 503, 504, 'offline', 'empty'])(
      path + ' ' + endpoint + ' response %s',
      async (code) => {
        history.replaceState({}, '', path);
        const session = vi.mocked(fetchCurrentSession);
        const me = vi.mocked(fetchCurrentMe);
        session.mockResolvedValue({ actor: {} } as Awaited<
          ReturnType<typeof session>
        >);
        me.mockResolvedValue({ id: 'me' } as Awaited<ReturnType<typeof me>>);
        const request = endpoint === 'session' ? session : me;
        if (code === 'empty') request.mockResolvedValue(null as never);
        else if (code !== 200)
          request.mockRejectedValue(
            code === 'offline' ? new TypeError() : { status: code }
          );
        const status =
          code === 200
            ? 'authenticated'
            : code === 401
              ? 'anonymous'
              : 'unavailable';
        await expect(startAuthSessionDiscovery()).resolves.toMatchObject({
          status
        });
      }
    );
  }
}

test('explicit me 401 takes precedence over concurrent session failure', async () => {
  history.replaceState({}, '', '/route/pages/42');
  vi.mocked(fetchCurrentSession).mockRejectedValue({ status: 503 });
  vi.mocked(fetchCurrentMe).mockRejectedValue({ status: 401 });
  await expect(startAuthSessionDiscovery()).resolves.toEqual({
    status: 'anonymous'
  });
});
