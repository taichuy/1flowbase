import { useLayoutEffect, type ReactNode } from 'react';
import { act, renderHook, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { expect, test, vi } from 'vitest';
import type { NotificationChannel } from '@1flowbase/api-client';
import { resetAuthStore, useAuthStore } from '../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../state/navigation-query-scope';
import { subscribeNotificationChanges } from '../api/queries';
import { useNotificationInbox } from '../hooks/use-notification-inbox';

vi.mock('../api/queries', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api/queries')>()),
  subscribeNotificationChanges: vi.fn()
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

test('resets inbox interaction and connection when authentication restarts in the same scope', async () => {
  const subscribe = vi.mocked(subscribeNotificationChanges);
  const disconnect = vi.fn();
  subscribe.mockReturnValue(disconnect);
  useAuthStore.setState({ sessionStatus: 'authenticated', csrfToken: 'csrf' });
  const scope = selectNavigationQueryScope(useAuthStore.getState());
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
  const beforePassiveEffects: Array<{
    selected: string | undefined;
    status: string;
    channelsHasPrevious: boolean;
    messagesHasPrevious: boolean;
    connected: boolean;
  }> = [];
  const { result, unmount } = renderHook(() => {
    const inbox = useNotificationInbox(true);
    useLayoutEffect(() => {
      if (!inbox.authenticated) {
        beforePassiveEffects.push({
          selected: inbox.selected?.instance_id,
          status: inbox.read_status,
          channelsHasPrevious: inbox.channelsHasPrevious,
          messagesHasPrevious: inbox.messagesHasPrevious,
          connected: inbox.connected
        });
      }
    }, [inbox]);
    return inbox;
  }, {
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    )
  });
  try {
    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(1));
    act(() => {
      subscribe.mock.calls[0][1](true);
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
    expect(result.current.connected).toBe(true);

    await act(async () => useAuthStore.setState({ sessionStatus: 'anonymous' }));
    expect(selectNavigationQueryScope(useAuthStore.getState())).toBe(scope);
    expect(beforePassiveEffects[0]).toEqual({
      selected: undefined,
      status: 'all',
      channelsHasPrevious: false,
      messagesHasPrevious: false,
      connected: false
    });
    expect(disconnect).toHaveBeenCalledTimes(1);
    expect(subscribe).toHaveBeenCalledTimes(1);
    expect(result.current.selected).toBeUndefined();
    expect(result.current.read_status).toBe('all');
    expect(result.current.channelsHasPrevious).toBe(false);
    expect(result.current.connected).toBe(false);

    await act(async () => useAuthStore.setState({ sessionStatus: 'authenticated' }));
    expect(subscribe).toHaveBeenCalledTimes(2);
    expect(result.current.connected).toBe(false);
    act(() => subscribe.mock.calls[0][1](true));
    expect(result.current.connected).toBe(false);
    act(() => subscribe.mock.calls[1][1](true));
    expect(result.current.connected).toBe(true);
  } finally {
    unmount();
    client.clear();
    resetAuthStore();
    vi.unstubAllGlobals();
    subscribe.mockReset();
  }
});
