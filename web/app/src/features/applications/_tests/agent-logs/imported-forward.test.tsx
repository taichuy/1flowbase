import '../../../../test/fixtures/rc-util-unique-ids';
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor
} from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from 'antd';
import { beforeEach, expect, test, vi } from 'vitest';
import type {
  ConsoleApplicationLogRecordOverview,
  ApplicationLogRecordConversationPage
} from '@1flowbase/api-client';
import { ApplicationRunDetailPanel } from '../../components/logs/ApplicationRunDetailPanel';
import { useApplicationLogRecordConversation } from '../../hooks/useApplicationLogRecordConversation';
import { appI18n } from '../../../../shared/i18n/app-i18n';

const api = vi.hoisted(() => ({
  fetchApplicationLogRecordConversationMessages: vi.fn()
}));
vi.mock('../../api/trajectory', async (original) => ({
  ...(await original<typeof import('../../api/trajectory')>()),
  ...api
}));
beforeEach(async () => {
  api.fetchApplicationLogRecordConversationMessages.mockReset();
  await appI18n.changeLanguage('zh_Hans');
});
const turn = (number: number): ConsoleApplicationLogRecordOverview => ({
  record_id: 'record-' + number,
  log_conversation_id: 'canonical-session',
  parent_task_run_id: null,
  child_task_count: number === 7 ? 9 : 0,
  status: 'succeeded',
  source_id: 'source',
  source_kind: 'imported',
  source_client: 'codex',
  source_session_id: 'main-session',
  source_task_id: 'main-turn-' + number,
  native_run_id: null,
  title: 'Main question ' + number,
  outcome: 'final_answer_observed',
  started_at: new Date(Date.UTC(2026, 9, 12, 0, 0, number)).toISOString(),
  finished_at: null,
  requested_model_id: null,
  reasoning_effort: null,
  messages: [
    { role: 'system', content: 'Main system ' + number, sequence: 1 },
    { role: 'user', content: 'Main question ' + number, sequence: 2 },
    { role: 'assistant', content: 'Main final ' + number, sequence: 3 }
  ],
  total_tokens: 10,
  input_tokens: 7,
  output_tokens: 3,
  input_cache_hit_tokens: 0,
  cost_breakdown: { total_cost: '0' },
  available_views: ['conversation', 'client_trajectory']
});
function page(
  numbers: number[],
  has_after = false
): ApplicationLogRecordConversationPage {
  return {
    items: numbers.map(turn),
    page: {
      has_before: numbers[0] > 1,
      has_after,
      before_cursor: 'cursor-' + numbers[0],
      after_cursor: has_after ? 'cursor-' + numbers.at(-1) : null,
      newest_cursor: 'cursor-' + numbers.at(-1)
    }
  };
}
function mount() {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <App>
        <ApplicationRunDetailPanel
          applicationId="app"
          runId="child-anchor"
          recordId="child-anchor"
          onClose={vi.fn()}
        />
      </App>
    </QueryClientProvider>
  );
}

test.each([false, true])(
  'main transcript retains loaded older turns and catches more than five arrivals (first after request fails: %s)',
  async (failFirstAfter) => {
    // Timers control only refresh intervals; UI/query scheduling remains real.
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    let summaryReads = 0;
    let failed = false;
    api.fetchApplicationLogRecordConversationMessages.mockImplementation(
      async (_app, _anchor, input) => {
        if (input.before) return page([1, 2]);
        if (input.after === 'cursor-7') {
          if (failFirstAfter && !failed) {
            failed = true;
            throw new Error('temporary forward failure');
          }
          return page([8, 9, 10, 11, 12], true);
        }
        if (input.after === 'cursor-12') return page([13, 14, 15]);
        summaryReads += 1;
        return summaryReads === 1
          ? page([3, 4, 5, 6, 7])
          : page([11, 12, 13, 14, 15]);
      }
    );
    const view = mount();
    try {
      expect(await screen.findByText('Main final 7')).toBeInTheDocument();
      expect(screen.queryByText('Main final 1')).not.toBeInTheDocument();
      expect(
        api.fetchApplicationLogRecordConversationMessages.mock.calls.some(
          (call) => call[2].before
        )
      ).toBe(false);
      fireEvent.scroll(screen.getByTestId('debug-conversation-messages'), {
        target: { scrollTop: 0 }
      });
      expect(await screen.findByText('Main final 1')).toBeInTheDocument();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_000);
      });
      if (failFirstAfter) {
        await screen.findByRole('alert');
        expect(screen.getByText('Main final 3')).toBeInTheDocument();
        await act(async () => {
          await vi.advanceTimersByTimeAsync(1_000);
        });
      }
      expect(await screen.findByText('Main final 8')).toBeInTheDocument();
      for (let number = 1; number <= 15; number += 1) {
        expect(screen.getAllByText('Main system ' + number)).toHaveLength(1);
        expect(screen.getAllByText('Main question ' + number)).toHaveLength(1);
        expect(screen.getAllByText('Main final ' + number)).toHaveLength(1);
      }
      expect(
        api.fetchApplicationLogRecordConversationMessages
      ).toHaveBeenCalledWith('app', 'child-anchor', {
        after: 'cursor-7',
        limit: 5
      });
      expect(
        api.fetchApplicationLogRecordConversationMessages
      ).toHaveBeenCalledWith('app', 'child-anchor', {
        after: 'cursor-12',
        limit: 5
      });
      expect(
        api.fetchApplicationLogRecordConversationMessages.mock.calls
          .filter((call) => call[2].before)
          .map((call) => call[2].before)
      ).toEqual(['cursor-3']);
      expect(screen.getByText('Main final 2')).toBeInTheDocument();
      expect(
        view.container.querySelector('[data-parent-record-id]')
      ).toBeNull();
      expect(
        api.fetchApplicationLogRecordConversationMessages.mock.calls.every(
          (call) => !('scope' in call[2])
        )
      ).toBe(true);
    } finally {
      view.unmount();
      vi.useRealTimers();
    }
  }
);

test('a deferred after request survives multiple summary polls and drains later pages without parallel requests', async () => {
  vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
  let releaseForward!: (page: ApplicationLogRecordConversationPage) => void;
  const pendingForward = new Promise<ApplicationLogRecordConversationPage>(
    (resolve) => {
      releaseForward = resolve;
    }
  );
  let summaryReads = 0;
  api.fetchApplicationLogRecordConversationMessages.mockImplementation(
    async (_app, _anchor, input) => {
      if (input.before) return page([1, 2]);
      if (input.after === 'cursor-7') return pendingForward;
      if (input.after === 'cursor-12') return page([13, 14, 15, 16, 17], true);
      if (input.after === 'cursor-17') return page([18, 19, 20, 21, 22], true);
      if (input.after === 'cursor-22') return page([23]);
      summaryReads += 1;
      if (summaryReads === 1) return page([3, 4, 5, 6, 7]);
      return summaryReads === 2
        ? page([11, 12, 13, 14, 15])
        : page([19, 20, 21, 22, 23]);
    }
  );
  const view = mount();
  try {
    await screen.findByText('Main final 7');
    fireEvent.scroll(screen.getByTestId('debug-conversation-messages'), {
      target: { scrollTop: 0 }
    });
    await screen.findByText('Main final 1');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000);
    });
    await waitFor(() =>
      expect(
        api.fetchApplicationLogRecordConversationMessages
      ).toHaveBeenCalledWith('app', 'child-anchor', {
        after: 'cursor-7',
        limit: 5
      })
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2_000);
    });
    await screen.findByText('Main final 23');
    expect(summaryReads).toBeGreaterThanOrEqual(3);
    expect(screen.queryByText('Main final 8')).not.toBeInTheDocument();
    expect(
      api.fetchApplicationLogRecordConversationMessages.mock.calls
        .filter((call) => call[2].after)
        .map((call) => call[2].after)
    ).toEqual(['cursor-7']);
    await act(async () => {
      releaseForward(page([8, 9, 10, 11, 12], true));
      await pendingForward;
    });
    await screen.findByText('Main final 8');
    await screen.findByText('Main final 18');
    for (let number = 1; number <= 23; number += 1) {
      expect(screen.getAllByText('Main final ' + number)).toHaveLength(1);
    }
    expect(
      api.fetchApplicationLogRecordConversationMessages.mock.calls
        .filter((call) => call[2].after)
        .map((call) => call[2].after)
    ).toEqual(['cursor-7', 'cursor-12', 'cursor-17', 'cursor-22']);
    expect(
      api.fetchApplicationLogRecordConversationMessages.mock.calls
        .filter((call) => call[2].before)
        .map((call) => call[2].before)
    ).toEqual(['cursor-3']);
    expect(view.container.querySelector('[data-parent-record-id]')).toBeNull();
  } finally {
    view.unmount();
    vi.useRealTimers();
  }
});

test('late forward page stays fenced after a record switch and retry uses the active record committed cursor', async () => {
  let releaseForwardA!: (value: ApplicationLogRecordConversationPage) => void;
  const forwardA = new Promise<ApplicationLogRecordConversationPage>(
    (resolve) => {
      releaseForwardA = resolve;
    }
  );
  let releaseForwardB!: (value: ApplicationLogRecordConversationPage) => void;
  const forwardB = new Promise<ApplicationLogRecordConversationPage>(
    (resolve) => {
      releaseForwardB = resolve;
    }
  );
  let readsA = 0;
  let readsB = 0;
  let attemptsAtB29 = 0;
  const fetch = api.fetchApplicationLogRecordConversationMessages;
  fetch.mockImplementation(async (_app, record, input) => {
    if (record === 'record-7') {
      if (input.after === 'cursor-7') return forwardA;
      if (!input.after)
        return ++readsA === 1
          ? page([3, 4, 5, 6, 7])
          : page([11, 12, 13, 14, 15]);
    }
    if (record === 'record-24') {
      if (input.after === 'cursor-24') return forwardB;
      if (input.after === 'cursor-29') {
        if (++attemptsAtB29 === 1) throw new Error('temporary forward failure');
        return page([30, 31, 32, 33, 34], true);
      }
      if (input.after === 'cursor-34') return page([35]);
      if (!input.after) {
        readsB += 1;
        if (readsB === 1) return page([20, 21, 22, 23, 24]);
        if (readsB === 2) return page([29, 30, 31, 32, 33]);
        if (readsB === 3) return page([30, 31, 32, 33, 34]);
        return page([31, 32, 33, 34, 35]);
      }
    }
    throw new Error('unexpected forward request');
  });
  const afterRequests = () =>
    fetch.mock.calls
      .filter(([, , input]) => input.after)
      .map(([, record, input]) => [record, input.after]);
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } }
  });
  const poll = () =>
    act(async () => {
      await client.refetchQueries({
        queryKey: ['application-log-record-conversation'],
        type: 'active'
      });
    });
  // Rerender one hook instance: remounting would hide a broken identity fence.
  const { result, rerender, unmount } = renderHook(
    ({ recordId }) => useApplicationLogRecordConversation('app', recordId),
    {
      initialProps: { recordId: 'record-7' },
      wrapper: ({ children }) => (
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      )
    }
  );
  const recordIds = () =>
    result.current.records.map((record) => record.record_id);
  const firstRequests = [
    ['record-7', 'cursor-7'],
    ['record-24', 'cursor-24']
  ];
  try {
    await waitFor(() => expect(recordIds()).toContain('record-7'));
    await poll();
    await waitFor(() => expect(afterRequests()).toEqual([firstRequests[0]]));

    rerender({ recordId: 'record-24' });
    await waitFor(() =>
      expect(recordIds()).toEqual(
        [20, 21, 22, 23, 24].map((n) => `record-${n}`)
      )
    );
    await poll();
    await waitFor(() => expect(afterRequests()).toEqual(firstRequests));

    const beforeRelease = recordIds();
    await act(async () => {
      releaseForwardA(page([8, 9, 10, 11, 12], true));
      await forwardA;
    });
    expect(recordIds()).toEqual(beforeRelease);
    expect(result.current.isError).toBe(false);
    // A's completion must not clear B's in-flight lock on a later summary.
    await poll();
    await waitFor(() => expect(recordIds()).toContain('record-34'));
    expect(afterRequests()).toEqual(firstRequests);

    await act(async () => {
      releaseForwardB(page([25, 26, 27, 28, 29], true));
      await forwardB;
    });
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(recordIds()).toContain('record-25');
    expect(afterRequests()).toEqual([
      ...firstRequests,
      ['record-24', 'cursor-29']
    ]);

    await poll();
    await waitFor(() =>
      expect(recordIds()).toEqual(
        Array.from({ length: 16 }, (_, i) => `record-${i + 20}`)
      )
    );
    expect(result.current.isError).toBe(false);
    expect(afterRequests()).toEqual([
      ...firstRequests,
      ['record-24', 'cursor-29'],
      ['record-24', 'cursor-29'],
      ['record-24', 'cursor-34']
    ]);
  } finally {
    unmount();
    client.clear();
  }
});

test.each([true, false])(
  'only a fresh tail follows arrivals when the selected cursor stays fixed (historical: %s)',
  async (historical) => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } }
    });
    const key = [
      'application-log-record-conversation',
      'app',
      'record-7',
      'latest'
    ];
    // A cached tail from an earlier visit cannot opt this visit into live mode.
    if (historical) client.setQueryData(key, page([3, 4, 5, 6, 7]));
    const fetch = api.fetchApplicationLogRecordConversationMessages;
    let reads = 0;
    fetch.mockImplementation(async (_app, _record, input) => {
      if (input.before) return page([1, 2]);
      if (input.after) return page([8]);
      reads += 1;
      const summary = page([3, 4, 5, 6, 7], historical || reads > 1);
      summary.items = summary.items.map((item) => ({
        ...item,
        total_tokens: reads
      }));
      return summary;
    });
    const { result, unmount } = renderHook(
      () => useApplicationLogRecordConversation('app', 'record-7'),
      {
        wrapper: ({ children }) => (
          <QueryClientProvider client={client}>{children}</QueryClientProvider>
        )
      }
    );
    try {
      await waitFor(() => expect(result.current.hasNextPage).toBe(true));
      await act(async () => {
        await result.current.fetchNextPage();
      });
      await act(async () => {
        await client.refetchQueries({ queryKey: key });
      });
      await waitFor(() =>
        expect(
          result.current.records.find((r) => r.record_id === 'record-7')
            ?.total_tokens
        ).toBe(2)
      );
      await waitFor(() =>
        expect(result.current.records.map((item) => item.record_id)).toEqual(
          Array.from(
            { length: historical ? 7 : 8 },
            (_, i) => `record-${i + 1}`
          )
        )
      );
      expect(
        fetch.mock.calls
          .filter(([, , input]) => input.after)
          .map(([, , input]) => input.after)
      ).toEqual(historical ? [] : ['cursor-7']);
    } finally {
      unmount();
      client.clear();
    }
  }
);
