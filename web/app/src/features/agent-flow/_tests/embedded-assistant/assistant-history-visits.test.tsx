import type {
  ConsoleAssistantConversationPage,
  ConsoleAssistantConversationStreamHandlers
} from '@1flowbase/api-client';
import { act, screen, waitFor } from '@testing-library/react';
import { expect, test } from 'vitest';
import './embedded-agent-assistant.fixtures';
import { AppProviders } from '../../../../app/AppProviders';
import { i18nText } from '../../../../shared/i18n/text';
import { EmbeddedAgentAssistant } from '../../components/embedded-assistant/EmbeddedAgentAssistant';
import {
  domEvents,
  findReadyHistoryButton,
  listConsoleAssistantConversations,
  renderSettled,
  subscribeConsoleAssistantConversationsWebSocket
} from './assistant-fixture';

function historyPage(title: string, page = 1, total = 1): ConsoleAssistantConversationPage {
  return {
    items: [{
      conversation_id: title,
      legacy_flow_run_id: null,
      latest_flow_run_id: 'run-1',
      latest_flow_run_status: 'succeeded',
      title,
      created_at: '2026-08-07T00:00:00Z',
      updated_at: '2026-08-07T00:00:00Z'
    }],
    total,
    page,
    page_size: 20
  };
}

function deferHistoryPage() {
  let resolve!: (page: ConsoleAssistantConversationPage) => void;
  let reject!: (error: Error) => void;
  const response = new Promise<ConsoleAssistantConversationPage>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  listConsoleAssistantConversations.mockReturnValueOnce(response);
  return { resolve, reject };
}

function streamAt(index: number): ConsoleAssistantConversationStreamHandlers {
  return subscribeConsoleAssistantConversationsWebSocket.mock.calls[index]![2];
}

async function openHistory() {
  await renderSettled(<AppProviders><EmbeddedAgentAssistant /></AppProviders>);
  await domEvents.click(screen.getByRole('button', {
    name: i18nText('appShell', 'auto.assistant')
  }));
  await domEvents.click(await findReadyHistoryButton());
}

async function reopenHistory() {
  const name = i18nText('appShell', 'auto.assistant_history');
  await domEvents.click(screen.getByRole('button', {
    name: i18nText('agentFlow', 'auto.close', { value1: name })
  }));
  expect(screen.queryByTestId('embedded-agent-assistant-history')).not.toBeInTheDocument();
  await domEvents.click(await findReadyHistoryButton());
  const subscriptions = subscribeConsoleAssistantConversationsWebSocket.mock.calls;
  expect(subscriptions).toHaveLength(2);
  expect(subscriptions.map((call) => call.slice(0, 2))).toEqual([
    ['flow-1', 'csrf-token'], ['flow-1', 'csrf-token']
  ]);
}

function loadMoreButton() {
  return screen.getByRole('button', {
    name: i18nText('appShell', 'auto.assistant_load_more')
  });
}

test.each(['before', 'after'] as const)(
  'ignores same-owner fallback from the closed history %s the new snapshot',
  async (order) => {
    const previous = deferHistoryPage();
    subscribeConsoleAssistantConversationsWebSocket
      .mockRejectedValueOnce(new Error('socket unavailable'))
      .mockResolvedValue(undefined);

    await openHistory();
    await waitFor(() => expect(listConsoleAssistantConversations).toHaveBeenCalledExactlyOnceWith(
      'flow-1', { page: 1, pageSize: 20 }
    ));
    await reopenHistory();

    const publishSnapshot = () => act(async () =>
      streamAt(1).onSnapshot(historyPage('Current history'))
    );
    if (order === 'after') await publishSnapshot();
    await act(async () => previous.resolve(historyPage('Retired fallback')));
    expect(screen.queryByText('Retired fallback')).not.toBeInTheDocument();
    if (order === 'before') await publishSnapshot();
    expect(screen.getByText('Current history')).toBeVisible();
  }
);

test('ignores retired pagination and stream events, but appends pagination for the current visit', async () => {
  const previous = deferHistoryPage();
  subscribeConsoleAssistantConversationsWebSocket.mockResolvedValue(undefined);
  await openHistory();
  await act(async () => streamAt(0).onSnapshot(historyPage('First visit', 1, 30)));
  await domEvents.click(loadMoreButton());
  expect(listConsoleAssistantConversations).toHaveBeenCalledExactlyOnceWith(
    'flow-1', { page: 2, pageSize: 20 }
  );

  await reopenHistory();
  await act(async () => streamAt(1).onSnapshot(historyPage('Current first page', 1, 30)));
  await act(async () => {
    streamAt(0).onConversation(historyPage('Retired event').items[0]!, 'conversation.created');
    previous.resolve(historyPage('Retired second page', 2));
  });
  expect(screen.queryByText('Retired event')).not.toBeInTheDocument();
  expect(screen.queryByText('Retired second page')).not.toBeInTheDocument();
  expect(screen.getByText('Current first page')).toBeVisible();

  const next = deferHistoryPage();
  await domEvents.click(loadMoreButton());
  expect(listConsoleAssistantConversations).toHaveBeenLastCalledWith(
    'flow-1', { page: 2, pageSize: 20 }
  );
  await act(async () => next.resolve(historyPage('Current second page', 2, 2)));
  expect(screen.getByText('Current first page')).toBeVisible();
  expect(screen.getByText('Current second page')).toBeVisible();
});

test('a retired REST rejection does not unlock current pagination; a current rejection retains the page', async () => {
  const previous = deferHistoryPage();
  subscribeConsoleAssistantConversationsWebSocket.mockResolvedValue(undefined);
  await openHistory();
  await act(async () => streamAt(0).onSnapshot(historyPage('First visit', 1, 30)));
  await domEvents.click(loadMoreButton());
  await reopenHistory();
  await act(async () => streamAt(1).onSnapshot(historyPage('Current history', 1, 30)));

  const next = deferHistoryPage();
  await domEvents.click(loadMoreButton());
  expect(loadMoreButton()).toBeDisabled();
  await act(async () => previous.reject(new Error('retired REST failure')));
  expect(loadMoreButton()).toBeDisabled();
  expect(screen.getByText('Current history')).toBeVisible();

  await act(async () => next.reject(new Error('current REST failure')));
  expect(loadMoreButton()).toBeEnabled();
  expect(screen.getByText('Current history')).toBeVisible();
});
