import '../../../../test/fixtures/rc-util-unique-ids';
import type { ReactNode } from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from 'antd';
import { beforeEach, expect, test, vi } from 'vitest';
import { appI18n } from '../../../../shared/i18n/app-i18n';
import { ApplicationLogsWorkspace } from '../../components/logs/workspace/ApplicationLogsWorkspace';
import { ApplicationRunLogViewer } from '../../components/logs/ApplicationRunLogViewer';
import { ApplicationRunDetailPanel } from '../../components/logs/ApplicationRunDetailPanel';
import { ConversationLogPanel } from '../../../agent-flow/components/debug-console/ConversationLogPanel';
import {
  buildApplicationRunTraceMessage,
  createApplicationLogTraceLoader
} from '../../components/logs/application-log-trace-loader';

const api = vi.hoisted(() => ({
  fetchConversationClientTrajectory: vi.fn(),
  fetchConversationClientTrajectorySection: vi.fn(),
  fetchApplicationLogRecordTraceTree: vi.fn(),
  fetchApplicationLogRecordTraceChildren: vi.fn(),
  fetchApplicationLogRecord: vi.fn(),
  fetchApplicationLogRecordInstructions: vi.fn(),
  fetchApplicationLogRecordConversationMessages: vi.fn(),
  fetchApplicationLogRecordClientTrajectory: vi.fn(),
  fetchApplicationLogRecordClientTrajectorySection: vi.fn()
}));
const native = vi.hoisted(() => ({
  fetchApplicationRunConversationMessages: vi.fn(),
  fetchApplicationRuns: vi.fn(),
  fetchApplicationLogConversations: vi.fn()
}));
vi.mock('../../api/trajectory', async (original) => ({
  ...(await original<typeof import('../../api/trajectory')>()),
  ...api
}));
vi.mock('../../api/runtime', async (original) => ({
  ...(await original<typeof import('../../api/runtime')>()),
  ...native
}));
const record = {
  parent_task_run_id: null,
  child_task_count: 0,
  record_id: 'record-1',
  log_conversation_id: 'canonical-main-session',
  status: 'succeeded',
  source_id: 'source-1',
  started_at: '2026-10-12T00:00:00Z',
  finished_at: '2026-10-12T00:00:01Z',
  requested_model_id: 'gpt-6-luna',
  reasoning_effort: 'max',
  source_kind: 'imported',
  source_client: 'codex',
  source_session_id: 'session-1',
  source_task_id: 'turn-1',
  native_run_id: null,
  title: 'Question',
  outcome: 'final_answer_observed',
  messages: [
    { role: 'user', content: 'Question', sequence: 2 },
    { role: 'assistant', content: 'Final answer', sequence: 4 }
  ],
  total_tokens: 0,
  input_tokens: 0,
  output_tokens: 0,
  input_cache_hit_tokens: 0,
  cost_breakdown: { total_cost: '0' },
  available_views: ['conversation', 'client_trajectory']
};
function renderWithClient(element: ReactNode) {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <App>{element}</App>
    </QueryClientProvider>
  );
}
beforeEach(async () => {
  vi.clearAllMocks();
  await appI18n.changeLanguage('zh_Hans');
  api.fetchApplicationLogRecord.mockResolvedValue(record);
  api.fetchApplicationLogRecordTraceTree.mockResolvedValue({
    nodes: [
      {
        trace_node_id: 'record-1',
        record_id: 'record-1',
        parent_trace_node_id: null,
        node_kind: 'task_round',
        node_alias: 'Imported task root',
        status: 'succeeded',
        started_at: record.started_at,
        finished_at: null,
        duration_ms: null,
        metrics_payload: {},
        has_children: false,
        child_count: 0,
        has_content: true
      }
    ]
  });
  api.fetchApplicationLogRecordConversationMessages.mockImplementation(
    async (appId, recordId) => ({
      items: [await api.fetchApplicationLogRecord(appId, recordId)],
      page: {
        has_before: false,
        has_after: false,
        before_cursor: null,
        after_cursor: null,
        newest_cursor: 'record-1'
      }
    })
  );
  api.fetchConversationClientTrajectory.mockResolvedValue({
    log_conversation_id: 'canonical-main-session',
    items: [],
    matches: [],
    previous_cursor: null,
    next_cursor: null,
    search_sections: [],
    integrity: 'complete'
  });
});
test('existing message UI renders backend question/final projection and never reads native conversation', async () => {
  renderWithClient(
    <ApplicationRunDetailPanel
      applicationId="app-1"
      runId="record-1"
      recordId="record-1"
      traceLoader={createApplicationLogTraceLoader('app-1', 'imported')}
      onClose={vi.fn()}
    />
  );
  expect(await screen.findByText('Final answer')).toBeInTheDocument();
  expect(screen.getByText('Question')).toBeInTheDocument();
  expect(screen.queryByText('System context')).not.toBeInTheDocument();
  expect(native.fetchApplicationRunConversationMessages).not.toHaveBeenCalled();
  expect(api.fetchApplicationLogRecordClientTrajectory).not.toHaveBeenCalled();
  expect(screen.queryByText('Intermediate reasoning')).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '总轨迹' }));
  await waitFor(() =>
    expect(api.fetchConversationClientTrajectory).toHaveBeenCalledWith(
      'app-1',
      'canonical-main-session',
      expect.objectContaining({
        focus_record_id: 'record-1',
        index_only: true
      })
    )
  );
  expect(api.fetchApplicationLogRecordTraceTree).not.toHaveBeenCalled();
  expect(api.fetchApplicationLogRecordClientTrajectory).not.toHaveBeenCalled();
  expect(screen.queryByText('内部调用')).not.toBeInTheDocument();
});
test('viewer opens the record conversation and places a status between unanswered and answered turns', async () => {
  api.fetchApplicationLogRecordConversationMessages.mockResolvedValue({
    items: [
      {
        ...record,
        record_id: 'earlier',
        started_at: '2026-10-11T00:00:00Z',
        status: 'failed',
        messages: [{ role: 'user', content: 'Earlier question', sequence: 1 }]
      },
      {
        ...record,
        messages: [
          record.messages[0],
          {
            role: 'assistant',
            content: '## Final heading\\n\\nFinal body',
            sequence: 4
          }
        ]
      }
    ],
    page: {
      has_before: false,
      has_after: false,
      newest_cursor: record.record_id
    }
  });
  renderWithClient(
    <ApplicationRunLogViewer
      applicationId="app-1"
      runId="unused-run"
      recordId={record.record_id}
      view="detail"
      onClose={vi.fn()}
    />
  );
  const heading = await screen.findByRole('heading', { name: 'Final heading' });
  const status = screen.getByText('failed');
  expect(status.closest('article')).toHaveClass(
    'agent-flow-editor__debug-message--status'
  );
  expect(
    screen.getByText('Earlier question').compareDocumentPosition(status) &
      Node.DOCUMENT_POSITION_FOLLOWING
  ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(
    status.compareDocumentPosition(heading) & Node.DOCUMENT_POSITION_FOLLOWING
  ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(
    document.querySelectorAll('.agent-flow-editor__debug-message--status')
  ).toHaveLength(1);
  expect(native.fetchApplicationRunConversationMessages).not.toHaveBeenCalled();
});
test('original detail panel shows zero fee with existing formatting and uses record overview', async () => {
  renderWithClient(
    <ConversationLogPanel
      message={buildApplicationRunTraceMessage('record-1')}
      onClose={vi.fn()}
      overviewLoader={{
        loadRecordOverview: () =>
          api.fetchApplicationLogRecord('app-1', 'record-1')
      }}
    />
  );
  expect(await screen.findByText('0 $')).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: '重算费用' })).toBeNull();
  expect(screen.getByText('codex')).toBeInTheDocument();
});
test('empty record and API error remain observable in existing detail surface', async () => {
  api.fetchApplicationLogRecord.mockResolvedValue({ ...record, messages: [] });
  const view = renderWithClient(
    <ApplicationRunDetailPanel
      applicationId="app-1"
      runId="record-1"
      recordId="record-1"
      onClose={vi.fn()}
    />
  );
  await waitFor(() =>
    expect(view.container.querySelector('.ant-empty')).not.toBeNull()
  );
  view.unmount();
  api.fetchApplicationLogRecord.mockRejectedValue(new Error('unavailable'));
  renderWithClient(
    <ApplicationRunDetailPanel
      applicationId="app-1"
      runId="record-error"
      recordId="record-error"
      onClose={vi.fn()}
    />
  );
  expect(await screen.findByRole('alert')).toBeInTheDocument();
});

test('record loading stays in the original detail panel without fetching native facts', async () => {
  api.fetchApplicationLogRecord.mockImplementation(() => new Promise(() => {}));
  const view = renderWithClient(
    <ApplicationRunDetailPanel
      applicationId="app-1"
      runId="pending-record"
      recordId="pending-record"
      onClose={vi.fn()}
    />
  );
  await waitFor(() =>
    expect(view.container.querySelector('.ant-spin')).not.toBeNull()
  );
  expect(native.fetchApplicationRunConversationMessages).not.toHaveBeenCalled();
});

test('first-layer existing log table opens the original record conversation and third-layer trajectory', async () => {
  native.fetchApplicationLogConversations.mockResolvedValue({
    items: [
      {
        id: 'record-1',
        record_id: 'record-1',
        application_id: 'app-1',
        source_kind: 'imported',
        source_id: 'source-1',
        source_client: 'codex',
        source_session_id: 'session-1',
        source_task_id: 'turn-1',
        native_run_id: null,
        log_conversation_id: 'canonical-main-session',
        title: 'Question',
        status: 'succeeded',
        total_cost: 0,
        cost_breakdown: { total_cost: '0' },
        total_tokens: 0,
        input_tokens: 0,
        output_tokens: 0,
        input_cache_hit_tokens: 0,
        started_at: '2026-10-07T08:00:00Z',
        finished_at: null,
        created_at: '2026-10-07T08:00:00Z',
        updated_at: '2026-10-07T08:00:00Z',
        requested_model_id: null,
        reasoning_effort: null,
        outcome: 'final_answer_observed',
        available_views: ['conversation', 'client_trajectory']
      }
    ],
    total: 1,
    page: 1,
    page_size: 20
  });
  window.history.replaceState(null, '', '/applications/app-1/logs');
  renderWithClient(
    <ApplicationLogsWorkspace
      applicationId="app-1"
      applicationType="agent_logs"
    />
  );
  expect(await screen.findByText('0 $')).toBeInTheDocument();
  expect(screen.getByRole('button', { name: '重算费用' })).toBeInTheDocument();
  expect(native.fetchApplicationLogConversations).toHaveBeenCalled();
  expect(native.fetchApplicationRuns).not.toHaveBeenCalled();
  expect(screen.getByText('codex')).toBeInTheDocument();
  expect(
    screen
      .getByTestId('application-logs-list')
      .querySelector('.application-runs-table')
  ).not.toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '查看运行详情' }));
  expect(await screen.findByText('Final answer')).toBeInTheDocument();
  expect(
    screen.getByTestId('application-logs-floating-run-detail')
  ).toBeInTheDocument();
  expect(native.fetchApplicationRunConversationMessages).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: '总轨迹' }));
  expect(await screen.findByTestId('trajectory-window')).toBeInTheDocument();
});

const copyText = vi.hoisted(() => vi.fn());
vi.mock('../../../../shared/ui/clipboard/copy-text', () => ({
  copyTextToClipboard: copyText
}));
vi.mock('../../../../state/console-operation-access', () => ({
  useConsoleOperationAccess: () => (code: string) =>
    code === 'get_log_record_instructions' || code === 'applications.logs.reprice'
}));
test('only imported turns lazily show additions and copy the visible ordered scope', async () => {
  const history = {
    items: [5, 6, 7].map((n) => ({
      ...record,
      record_id: `record-${n}`,
      messages: [
        { role: 'user', sequence: 1, content: `question ${n}` },
        { role: 'assistant', sequence: 2, content: `answer ${n}` }
      ]
    })),
    page: { has_before: false, has_after: false, newest_cursor: 'record-7' }
  };
  history.items[0].source_kind = 'native';
  api.fetchApplicationLogRecordConversationMessages.mockResolvedValue(history);
  api.fetchApplicationLogRecordInstructions
    .mockResolvedValueOnce({ items: [] })
    .mockResolvedValueOnce({
      items: [
        { record_id: 'record-5', sequence: 4, kind: 'base', content: 'prior' },
        {
          record_id: 'record-7',
          sequence: 1,
          kind: 'developer',
          content: 'first'
        },
        {
          record_id: 'record-7',
          sequence: 2,
          kind: 'context',
          content: 'second'
        }
      ]
    });
  renderWithClient(
    <ApplicationRunDetailPanel
      applicationId="app-1"
      runId="record-7"
      recordId="record-7"
      onClose={vi.fn()}
    />
  );
  const buttons = await screen.findAllByText('指令与上下文');
  expect(buttons).toHaveLength(2);
  expect(api.fetchApplicationLogRecordInstructions).not.toHaveBeenCalled();
  fireEvent.click(buttons[0]);
  expect(
    await screen.findByText('当前范围没有记录的指令或上下文。')
  ).toBeInTheDocument();
  expect(api.fetchApplicationLogRecordInstructions).toHaveBeenCalledWith(
    'app-1',
    'record-6'
  );
  expect(screen.getByRole('button', { name: '复制当前内容' })).toBeDisabled();
  fireEvent.click(buttons[0]);
  await waitFor(() => expect(screen.queryByText('复制当前内容')).toBeNull());
  fireEvent.click(buttons[1]);
  expect(await screen.findByText('first')).toBeInTheDocument();
  expect(api.fetchApplicationLogRecordInstructions).toHaveBeenCalledWith(
    'app-1',
    'record-7'
  );
  expect(screen.queryByText('prior')).toBeNull();
  fireEvent.click(screen.getByText('复制当前内容'));
  expect(copyText).toHaveBeenLastCalledWith('first\n\nsecond');
  fireEvent.click(screen.getByText('截至本轮全部'));
  expect(screen.getByText('prior')).toBeInTheDocument();
  fireEvent.click(screen.getByText('复制当前内容'));
  expect(copyText).toHaveBeenLastCalledWith('prior\n\nfirst\n\nsecond');
  expect(screen.getByText('answer 7')).toBeInTheDocument();
});
