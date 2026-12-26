import { QueryClient } from '@tanstack/react-query';
import { afterEach, beforeEach, test, expect, vi } from 'vitest';
import { pageActivation } from '../../../features/frontstage/lib/runtime-cache/page-activation';
import { frontstagePageContentQueryKey } from '../../../features/frontstage/api/page-content';
import { resetAuthStore, useAuthStore } from '../../../state/auth-store';
import { startHostRevalidation } from '../host-revalidation';
import { installHostControl } from '../../../shared/surface/host-control';
import {
  clearCachedBootstrapSnapshots,
  isBootstrapEndpointMarkedUnsupported
} from '../early-console-startup-handoff';
const apply = vi.hoisted(() => vi.fn());
vi.mock('../frontstage-startup-prefetch', () => ({ applyBootstrap: apply }));
vi.mock('../../../features/frontstage/api/page-tree', () => ({
  getFrontstageApiBaseUrl: () => '/test',
  frontstagePageTreeQueryKey: () => ['tree']
}));
const key = frontstagePageContentQueryKey('w', 'p', 't');
const page = {
  slug: 'work',
  pageId: 'p',
  tabId: 't',
  isProtected: vi.fn(() => false),
  denied: vi.fn(),
  changed: vi.fn(),
  applied: vi.fn(),
  fallback: vi.fn(async () => {})
};
const session = { verify: vi.fn(async () => true), networkChanged: vi.fn() };
const request = vi.fn();
let client: QueryClient;
let stop: () => void;
const payload = {
  pages: [],
  page_detail: {},
  resolved_page_id: 'p',
  resolved_tab_id: 't',
  block_roots: [],
  block_codes: []
};
function ok() {
  return new Response(JSON.stringify(payload), {
    headers: { etag: '"version1"' }
  });
}
const tick = () => vi.advanceTimersByTimeAsync(201);
beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('fetch', request);
  client = new QueryClient();
  useAuthStore
    .getState()
    .setAuthenticated({
      actor: {
        id: 'u',
        account: 'account',
        current_workspace_id: 'w',
        effective_display_role: 'root'
      },
      csrfToken: 'test',
      me: null
    });
  client.setQueryData(key, { test: true });
  stop = startHostRevalidation(client, session);
});
afterEach(() => {
  stop();
  client.clear();
  clearCachedBootstrapSnapshots();
  resetAuthStore();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});
test('fresh activation skips HTTP, merged resume and refresh use ETag and 304 leaves data mounted', async () => {
  const owner = pageActivation.get(client)!;
  const deactivate = owner.activate(page);
  await tick();
  expect(request).not.toHaveBeenCalled();
  request
    .mockResolvedValueOnce(ok())
    .mockResolvedValueOnce(new Response(null, { status: 304 }));
  window.dispatchEvent(new Event('online'));
  owner.refresh();
  owner.refresh();
  await tick();
  expect(session.verify).toHaveBeenCalledOnce();
  expect(apply).toHaveBeenCalledOnce();
  deactivate();
  await vi.advanceTimersByTimeAsync(30001);
  owner.activate(page);
  await tick();
  expect(request.mock.calls[1][1].headers['if-none-match']).toBe('"version1"');
  expect(apply).toHaveBeenCalledOnce();
  expect(client.getQueryData(key)).toEqual({ test: true });
});
test('switching between two online networks supersedes an old flight; paused changes wait for start', async () => {
  let receive!: (e: unknown) => void;
  const win = {
    top: null as unknown,
    location,
    addEventListener: (name: string, fn: typeof receive) => {
      if (name === 'message') receive = fn;
    },
    removeEventListener: vi.fn()
  };
  win.top = win;
  const dispose = installHostControl(win as unknown as Window);
  try {
    const port = {
      postMessage: vi.fn(),
      close: vi.fn(),
      onmessage: null as null | ((e: { data: string }) => void)
    };
    receive({
      isTrusted: true,
      source: null,
      origin: '',
      ports: [port],
      data: '1flowbase.host.v1'
    });
    function send(seq: number, networkSeq: number, foreground = true) {
      port.onmessage!({
        data: JSON.stringify({
          protocolVersion: 1,
          documentId: 1,
          seq,
          type: 'host.snapshot',
          state: {
            foreground,
            settingsVisible: false,
            network: { online: true, networkSeq },
            memory: { pressure: 'none', pressureSeq: 0 }
          }
        })
      });
    }
    pageActivation.get(client)!.activate(page);
    send(1, 1);
    await tick();
    expect(request).not.toHaveBeenCalled();
    let resolve!: (v: Response) => void;
    request
      .mockReturnValueOnce(
        new Promise<Response>((done) => {
          resolve = done;
        })
      )
      .mockResolvedValueOnce(ok());
    send(2, 2);
    await tick();
    send(3, 3, false);
    await tick();
    expect(request).toHaveBeenCalledOnce();
    expect(request.mock.calls[0][1].signal.aborted).toBe(true);
    send(4, 4);
    await tick();
    resolve(ok());
    await tick();
    expect(apply).toHaveBeenCalledOnce();
    expect(request).toHaveBeenCalledTimes(2);
  } finally {
    dispose();
  }
});
test('draft protection never overrides access revocation; 403 does not disable bootstrap', async () => {
  const owner = pageActivation.get(client)!;
  owner.activate({ ...page, isProtected: () => true });
  request
    .mockResolvedValueOnce(ok())
    .mockResolvedValueOnce(new Response(null, { status: 403 }));
  owner.refresh();
  await tick();
  expect(page.changed).toHaveBeenCalledOnce();
  owner.refresh();
  await tick();
  expect(page.denied).toHaveBeenCalledOnce();
  expect(apply).not.toHaveBeenCalled();
  expect(isBootstrapEndpointMarkedUnsupported('/test', 'root')).toBe(false);
});
test('transient errors retain the page, unsupported endpoint falls back only on 404', async () => {
  const owner = pageActivation.get(client)!;
  owner.activate(page);
  request
    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockResolvedValueOnce(new Response(null, { status: 404 }));
  owner.refresh();
  await tick();
  expect(page.fallback).not.toHaveBeenCalled();
  owner.refresh();
  await tick();
  expect(page.fallback).toHaveBeenCalledOnce();
  expect(page.denied).not.toHaveBeenCalled();
});
