import { useLayoutEffect, type ReactNode } from 'react';
import { act, renderHook, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import type { NotificationChannel } from '@1flowbase/api-client';
import { resetAuthStore, useAuthStore } from '../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../state/navigation-query-scope';
import { subscribeHost } from '../../../shared/surface/host-control';
import { useNotificationInbox } from '../hooks/use-notification-inbox';

vi.mock('../../../shared/surface/host-control', () => ({
  hostState: () => undefined,
  subscribeHost: vi.fn(() => () => {})
}));
vi.mock('../../../state/console-operation-access', () => ({
  useConsoleOperationAccess: () => () => true,
  ensureConsoleOperationAccess: async ([operation]: string[]) => ({
    [operation]: true
  })
}));

const channel: NotificationChannel = {
  instance_id: 'instance-1',
  display_name: 'System notifications',
  type_code: 'system',
  deleted: false,
  latest_title: '',
  latest_content: '',
  latest_created_at: '2026-12-02T00:00:00Z',
  unread_count: 0
};

function setup() {
  const source = vi.fn();
  vi.stubGlobal('EventSource', source);
  useAuthStore.setState({ sessionStatus: 'authenticated', csrfToken: 'csrf' });
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string) => {
      const data = url.includes('/channels?')
        ? { items: [channel], next_cursor: 'channel-next' }
        : { items: [], unread_count: 0, next_cursor: 'message-next' };
      return new Response(JSON.stringify({ data, meta: null }), {
        headers: { 'content-type': 'application/json' }
      });
    })
  );
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } }
  });
  return {
    client,
    source,
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    )
  };
}

afterEach(() => {
  resetAuthStore();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

test('pulls on open, resume, refresh and writes without a stream', async () => {
  const { client, source, wrapper } = setup();
  client.setDefaultOptions({ queries: { staleTime: Infinity, retry: false } });
  const { result, rerender, unmount } = renderHook(
    (open) => useNotificationInbox(open),
    { initialProps: false, wrapper }
  );
  const calls = (path: string) =>
    vi.mocked(fetch).mock.calls.filter(([url]) => String(url).includes(path))
      .length;
  const pull = async (trigger: () => void) => {
    const before = ['/unread-count', '/channels?', '/messages?'].map(calls);
    act(trigger);
    await waitFor(() => {
      expect(['/unread-count', '/channels?', '/messages?'].map(calls)).toEqual(
        before.map((n) => n + 1)
      );
      expect(client.isFetching()).toBe(0);
    });
  };
  try {
    await waitFor(() => expect(result.current.unread.isSuccess).toBe(true));
    expect(source).not.toHaveBeenCalled();
    expect(calls('/channels?')).toBe(0);
    rerender(true);
    await waitFor(() => expect(result.current.channels.isSuccess).toBe(true));
    act(() => result.current.select(channel));
    await waitFor(() => expect(result.current.messages.isSuccess).toBe(true));
    rerender(false);
    await pull(() => rerender(true));
    const visibility = vi.spyOn(document, 'visibilityState', 'get');
    const change = () => document.dispatchEvent(new Event('visibilitychange'));
    visibility.mockReturnValue('hidden');
    act(() => {
      change();
    });
    expect(client.isFetching()).toBe(0);
    visibility.mockReturnValue('visible');
    await pull(() => {
      change();
    });
    const host = vi.mocked(subscribeHost).mock.calls.at(-1)![0];
    const resume = (foreground: boolean, resumeSeq: number) =>
      host({
        seq: 1,
        documentId: 1,
        state: {
          foreground,
          resumeSeq,
          settingsVisible: false,
          network: { online: true, networkSeq: 0 },
          memory: { pressure: 'none', pressureSeq: 0 }
        }
      });
    act(() => resume(false, 0));
    await pull(() => resume(true, 1));
    act(() => resume(true, 1));
    expect(client.isFetching()).toBe(0);
    await pull(() => {
      void result.current.refresh();
    });
    await pull(() => result.current.markRead('message'));
    await pull(() => result.current.markUnread('message'));
    await pull(() => result.current.readAll());
    expect(source).not.toHaveBeenCalled();
  } finally {
    unmount();
    client.clear();
  }
});

test('resets inbox interaction when authentication restarts in the same scope', async () => {
  const { client, wrapper } = setup();
  const scope = selectNavigationQueryScope(useAuthStore.getState());
  const beforePassiveEffects: Array<{
    selected: string | undefined;
    status: string;
    channelsHasPrevious: boolean;
    messagesHasPrevious: boolean;
  }> = [];
  const { result, unmount } = renderHook(
    () => {
      const inbox = useNotificationInbox(true);
      useLayoutEffect(() => {
        if (!inbox.authenticated) {
          beforePassiveEffects.push({
            selected: inbox.selected?.instance_id,
            status: inbox.read_status,
            channelsHasPrevious: inbox.channelsHasPrevious,
            messagesHasPrevious: inbox.messagesHasPrevious
          });
        }
      }, [inbox]);
      return inbox;
    },
    { wrapper }
  );
  try {
    act(() => {
      result.current.setReadStatus('unread');
      result.current.select(channel);
    });
    await waitFor(() =>
      expect(result.current.channels.data?.next_cursor).toBe('channel-next')
    );
    await waitFor(() =>
      expect(result.current.messages.data?.next_cursor).toBe('message-next')
    );
    act(() => {
      result.current.nextChannels();
      result.current.nextMessages();
    });
    expect(result.current.messagesHasPrevious).toBe(true);
    expect(result.current.channelsHasPrevious).toBe(true);
    expect(result.current.selected?.instance_id).toBe(channel.instance_id);
    expect(result.current.read_status).toBe('unread');

    await act(async () =>
      useAuthStore.setState({ sessionStatus: 'anonymous' })
    );
    expect(selectNavigationQueryScope(useAuthStore.getState())).toBe(scope);
    expect(beforePassiveEffects[0]).toEqual({
      selected: undefined,
      status: 'all',
      channelsHasPrevious: false,
      messagesHasPrevious: false
    });
    expect(result.current.selected).toBeUndefined();
    expect(result.current.read_status).toBe('all');
    expect(result.current.channelsHasPrevious).toBe(false);

    await act(async () =>
      useAuthStore.setState({ sessionStatus: 'authenticated' })
    );
    await waitFor(() => expect(result.current.channels.isSuccess).toBe(true));
    expect(result.current.selected).toBeUndefined();
  } finally {
    unmount();
    client.clear();
  }
});
