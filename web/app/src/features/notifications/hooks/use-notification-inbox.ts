import { useCallback, useEffect, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import type {
  NotificationChannel,
  NotificationReadStatus
} from '@1flowbase/api-client';
import { hostState, subscribeHost } from '../../../shared/surface/host-control';
import { useAuthStore } from '../../../state/auth-store';
import {
  ensureConsoleOperationAccess,
  useConsoleOperationAccess
} from '../../../state/console-operation-access';
import { selectNavigationQueryScope } from '../../../state/navigation-query-scope';
import {
  markNotificationChannelRead,
  markNotificationRead,
  markNotificationUnread,
  notificationChannelsOptions,
  notificationMessagesOptions,
  notificationQueryKey,
  notificationUnreadOptions
} from '../api/queries';

const writeOperations = {
  unread: 'notifications.messages.unread',
  channel: 'notifications.channels.read_all'
} as const;

type CursorState = { cursor?: string; previous: Array<string | undefined> };
const firstPage = (): CursorState => ({ previous: [] });
type InboxLifecycle = {
  scope: string;
  authenticated: boolean;
  client: ReturnType<typeof useQueryClient>;
  resetWrite: () => void;
};
type InboxState = {
  lifecycle: InboxLifecycle;
  selected?: NotificationChannel;
  read_status: NotificationReadStatus;
  channels: CursorState;
  messages: CursorState;
};
const initialState = (lifecycle: InboxLifecycle): InboxState => ({
  lifecycle,
  read_status: 'all',
  channels: firstPage(),
  messages: firstPage()
});

export function useNotificationInbox(open: boolean) {
  const canAccess = useConsoleOperationAccess();
  const canMarkUnread = canAccess(writeOperations.unread);
  const canReadAll = canAccess(writeOperations.channel);
  const scope = useAuthStore(selectNavigationQueryScope);
  const authenticated = useAuthStore(
    (state) => state.sessionStatus === 'authenticated'
  );
  // Reading one's own message is authenticated self-service, including readonly users.
  const canMarkRead = authenticated;
  const csrfToken = useAuthStore((state) => state.csrfToken) ?? '';
  const client = useQueryClient();
  const write = useMutation({
    mutationFn: async ({
      id,
      operation,
      requestScope
    }: {
      id: string;
      operation: 'read' | 'unread' | 'channel';
      requestScope: string;
    }) => {
      const auth = useAuthStore.getState();
      if (
        auth.sessionStatus !== 'authenticated' ||
        (operation !== 'read' && !(await ensureConsoleOperationAccess([writeOperations[operation]]))[writeOperations[operation]])
      )
        throw new Error('operation access denied');
      if (operation === 'read') await markNotificationRead(id, csrfToken);
      else if (operation === 'unread')
        await markNotificationUnread(id, csrfToken);
      else await markNotificationChannelRead(id, csrfToken);
      return requestScope;
    },
    onSuccess: (requestScope) =>
      client.invalidateQueries({ queryKey: notificationQueryKey(requestScope) })
  });
  const resetWrite = write.reset;
  const [stored, setStored] = useState(() =>
    initialState({ scope, authenticated, client, resetWrite })
  );
  let state = stored;
  const previous = stored.lifecycle;
  // Reset before queries observe old selection or cursors, even within the same scope.
  if (
    previous.scope !== scope ||
    previous.authenticated !== authenticated ||
    previous.client !== client ||
    previous.resetWrite !== resetWrite
  ) {
    state = initialState({
      scope,
      authenticated,
      client,
      resetWrite
    });
    setStored(state);
  }
  const { lifecycle } = state;
  const update = (change: (current: InboxState) => InboxState) =>
    setStored((current) =>
      current.lifecycle === lifecycle ? change(current) : current
    );
  const refresh = useCallback(
    () =>
      client.invalidateQueries(
        { queryKey: notificationQueryKey(scope) },
        { cancelRefetch: false }
      ),
    [client, scope]
  );
  const unread = useQuery({
    ...notificationUnreadOptions(scope),
    enabled: authenticated
  });
  const channels = useQuery({
    ...notificationChannelsOptions(scope, {
      cursor: state.channels.cursor,
      page_size: 20,
      read_status: state.read_status
    }),
    enabled: authenticated && open
  });
  const messages = useQuery({
    ...notificationMessagesOptions(scope, {
      cursor: state.messages.cursor,
      page_size: 20,
      read_status: state.read_status,
      instance_id: state.selected?.instance_id
    }),
    enabled: authenticated && open && !!state.selected
  });
  const channelsData = useSnapshot(
    channels.data,
    JSON.stringify([scope, state.read_status])
  );
  const messagesData = useSnapshot(
    messages.data,
    JSON.stringify([scope, state.read_status, state.selected?.instance_id])
  );
  const selected =
    channelsData?.items.find(
      (item) => item.instance_id === state.selected?.instance_id
    ) ?? state.selected;
  useEffect(() => {
    resetWrite();
  }, [lifecycle, resetWrite]);
  useEffect(() => {
    if (!authenticated) return;
    // Opening and resuming establish the same foreground snapshot. Capture
    // the current host sequence before subscribing so a replay cannot pull twice.
    let resumeSeq = hostState()?.state.resumeSeq ?? 0;
    if (open) void refresh();
    const unsubscribe = subscribeHost(({ state }) => {
      if (state.foreground && state.resumeSeq > resumeSeq) {
        resumeSeq = state.resumeSeq;
        void refresh();
      }
    });
    const onVisibilityChange = () => {
      if (document.visibilityState === 'visible') void refresh();
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      unsubscribe();
      document.removeEventListener('visibilitychange', onVisibilityChange);
    };
  }, [authenticated, open, refresh]);
  const paginate = (
    section: 'channels' | 'messages',
    direction: 'next' | 'previous'
  ) =>
    update((current) => {
      const pagination = current[section];
      const next_cursor =
        section === 'channels'
          ? channelsData?.next_cursor
          : messagesData?.next_cursor;
      if (direction === 'next' && !next_cursor) return current;
      return {
        ...current,
        [section]:
          direction === 'next'
            ? {
                cursor: next_cursor,
                previous: [...pagination.previous, pagination.cursor]
              }
            : {
                cursor: pagination.previous.at(-1),
                previous: pagination.previous.slice(0, -1)
              }
      };
    });
  return {
    authenticated,
    canMarkRead,
    canMarkUnread,
    canReadAll,
    unread,
    channels: {
      ...channels,
      data: channelsData,
      isPending: channels.isPending && !channelsData
    },
    messages: {
      ...messages,
      data: messagesData,
      isPending: messages.isPending && !messagesData
    },
    selected,
    write,
    refresh,
    read_status: state.read_status,
    setReadStatus: (read_status: NotificationReadStatus) => {
      resetWrite();
      update((current) => ({
        ...current,
        read_status,
        channels: firstPage(),
        messages: firstPage()
      }));
    },
    select: (selected?: NotificationChannel) => {
      resetWrite();
      update((current) => ({ ...current, selected, messages: firstPage() }));
    },
    markRead: (id: string) => {
      if (canMarkRead)
        write.mutate({ id, operation: 'read', requestScope: scope });
    },
    markUnread: (id: string) => {
      if (canMarkUnread)
        write.mutate({ id, operation: 'unread', requestScope: scope });
    },
    readAll: () => {
      if (selected && canReadAll)
        write.mutate({
          id: selected.instance_id,
          operation: 'channel',
          requestScope: scope
        });
    },
    channelsHasPrevious: state.channels.previous.length > 0,
    messagesHasPrevious: state.messages.previous.length > 0,
    previousChannels: () => paginate('channels', 'previous'),
    nextChannels: () => paginate('channels', 'next'),
    previousMessages: () => paginate('messages', 'previous'),
    nextMessages: () => paginate('messages', 'next')
  };
}

// Retain the last HTTP snapshot on a failed refresh or page fetch. The identity
// excludes the cursor, but includes scope and filters so data never crosses them.
function useSnapshot<T>(data: T | undefined, identity: string): T | undefined {
  const [last, setLast] = useState<{ identity: string; data: T }>();
  useEffect(() => {
    if (data !== undefined) setLast({ identity, data });
  }, [data, identity]);
  return data ?? (last?.identity === identity ? last.data : undefined);
}
