import {
  setupEmbeddedAssistantFixture,
  renderSettled,
  getConsoleAssistantRunActivity,
  rerenderSettled
} from './assistant-fixture';
import { act, screen } from '@testing-library/react';
import { type ReactNode, useLayoutEffect, useRef } from 'react';
import { describe, expect, test, vi } from 'vitest';

import { AppProviders } from '../../../../app/AppProviders';
import {
  AssistantRunNodePanel,
  AssistantRunTimeline
} from '../../components/embedded-assistant/AssistantRunActivityPanel';
import * as runtimeApi from '../../api/runtime';
import type { AgentFlowDebugMessage } from '../../api/runtime';
import { i18nText } from '../../../../shared/i18n/text';

function CommitTextProbe({
  children,
  onCommit
}: {
  children: ReactNode;
  onCommit?: (text: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (ref.current) {
      onCommit?.(ref.current.textContent ?? '');
    }
  }, [onCommit]);
  return <div ref={ref}>{children}</div>;
}

function deferredFailure() {
  let reject!: (error: Error) => void;
  const promise = new Promise<never>((_resolve, rejectPromise) => {
    reject = rejectPromise;
  });
  return { promise, reject };
}

function completedRunMessage(runId: string): AgentFlowDebugMessage {
  return {
    id: `${runId}:assistant`,
    role: 'assistant',
    content: '',
    status: 'completed',
    runId,
    rawOutput: null,
    traceSummary: [],
    presentation: 'answer'
  };
}

describe('assistant run activity ownership', () => {
  setupEmbeddedAssistantFixture();

  test('timeline owner switch shows lower-sequence live output in the first commit', async () => {
    const a = completedRunMessage('timeline-a');
    const b = completedRunMessage('timeline-b');
    const aOutput = 'Run A durable answer';
    const bOutput = 'Run B live answer';
    const startedAt = '2026-08-16T00:00:00Z';
    const finishedAt = '2026-08-16T00:00:17Z';
    const aDuration = i18nText(
      'appShell',
      'auto.assistant_activity_duration_seconds',
      {
        value1: 17
      }
    );
    const aStatus = i18nText('appShell', 'auto.assistant_status_failed');
    const loadFailed = i18nText(
      'appShell',
      'auto.assistant_activity_load_failed'
    );
    const bActivity = deferredFailure();
    getConsoleAssistantRunActivity
      .mockResolvedValueOnce({
        status: 'failed',
        started_at: startedAt,
        finished_at: finishedAt,
        duration_ms: 17000,
        items: [
          {
            kind: 'reasoning',
            event_id: 'timeline-a:99',
            sequence_start: 99,
            sequence_end: 99,
            created_at: startedAt,
            text: 'Run A durable reasoning'
          },
          {
            kind: 'output',
            event_id: 'timeline-a:100',
            sequence_start: 100,
            sequence_end: 100,
            created_at: finishedAt,
            text: aOutput,
            segment_index: 0
          }
        ],
        trace_events: [],
        has_more: false,
        next_sequence: null
      })
      .mockReturnValue(bActivity.promise);

    const { container, rerender } = await renderSettled(
      <AppProviders>
        <CommitTextProbe>
          <AssistantRunTimeline applicationId="flow-1" message={a} />
        </CommitTextProbe>
      </AppProviders>
    );
    expect(await screen.findByText(aOutput)).toBeVisible();
    expect(screen.getByText(`${aDuration} · ${aStatus}`)).toBeVisible();

    let firstBCommit: string | undefined;
    await rerenderSettled(
      rerender,
      <AppProviders>
        <CommitTextProbe
          onCommit={(text) => {
            firstBCommit ??= text;
          }}
        >
          <AssistantRunTimeline
            applicationId="flow-1"
            message={{
              ...b,
              activityEvents: [
                {
                  type: 'text_delta',
                  run_id: 'timeline-b',
                  node_id: 'node-answer',
                  text: bOutput,
                  event_id: 'timeline-b:1',
                  sequence: 1,
                  presentation: {
                    kind: 'answer',
                    answer_node_id: 'node-answer',
                    segment_index: 0
                  }
                }
              ]
            }}
          />
        </CommitTextProbe>
      </AppProviders>
    );
    expect(getConsoleAssistantRunActivity).toHaveBeenCalledWith(
      'flow-1',
      'timeline-b',
      { pageSize: 500 }
    );
    const pendingB = container.textContent;
    await act(async () => {
      bActivity.reject(new Error('Run B activity failed'));
    });
    expect(await screen.findByText(loadFailed)).toBeVisible();

    // The layout observation cannot be repaired by a passive reset or by B settling.
    for (const text of [firstBCommit, pendingB, container.textContent]) {
      expect(text).toContain(bOutput);
      expect(text).not.toContain(aOutput);
      expect(text).not.toContain(aDuration);
      expect(text).not.toContain(aStatus);
    }
    expect(firstBCommit).not.toContain(loadFailed);
    expect(pendingB).not.toContain(loadFailed);
  });

  test('node panel owner switch uses terminal B fallback while its snapshot is pending and rejected', async () => {
    const a = completedRunMessage('nodes-a');
    const b = completedRunMessage('nodes-b');
    const aNode = 'Run A snapshot node';
    const bSummaryNode = 'Run B summary node';
    const bLiveNode = 'Run B live node';
    const startedAt = '2026-08-16T00:00:00Z';
    const finishedAt = '2026-08-16T00:00:01Z';
    const loadFailed = i18nText(
      'appShell',
      'auto.assistant_activity_load_failed'
    );
    const bSnapshot = deferredFailure();
    const fetchSnapshot = vi
      .spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot')
      .mockResolvedValueOnce({
        flow_run: {
          id: 'nodes-a',
          application_id: 'flow-1',
          flow_id: 'flow-1',
          draft_id: 'draft-1',
          compiled_plan_id: null,
          run_mode: 'assistant_execution',
          status: 'succeeded',
          target_node_id: null,
          input_payload: {},
          output_payload: {},
          error_payload: null,
          created_by: 'user-1',
          started_at: startedAt,
          finished_at: finishedAt,
          created_at: startedAt
        },
        node_runs: [
          {
            id: 'nodes-a:node-run',
            flow_run_id: 'nodes-a',
            node_id: 'node-a',
            node_type: 'llm',
            node_alias: aNode,
            status: 'succeeded',
            input_payload: {},
            output_payload: {},
            error_payload: null,
            metrics_payload: {},
            started_at: startedAt,
            finished_at: finishedAt
          }
        ],
        checkpoints: [],
        callback_tasks: [],
        events: []
      })
      .mockReturnValue(bSnapshot.promise);

    const { container, rerender } = await renderSettled(
      <AppProviders>
        <CommitTextProbe>
          <AssistantRunNodePanel applicationId="flow-1" message={a} />
        </CommitTextProbe>
      </AppProviders>
    );
    expect(await screen.findByText(aNode)).toBeVisible();

    let firstBCommit: string | undefined;
    await rerenderSettled(
      rerender,
      <AppProviders>
        <CommitTextProbe
          onCommit={(text) => {
            firstBCommit ??= text;
          }}
        >
          <AssistantRunNodePanel
            applicationId="flow-1"
            message={{
              ...b,
              traceSummary: [
                {
                  nodeId: 'node-b-summary',
                  nodeRunId: 'nodes-b:summary-run',
                  nodeAlias: bSummaryNode,
                  nodeType: 'llm',
                  status: 'succeeded',
                  startedAt,
                  finishedAt,
                  durationMs: 1000,
                  inputPayload: {},
                  outputPayload: {},
                  errorPayload: null,
                  metricsPayload: {}
                }
              ],
              activityEvents: [
                {
                  type: 'node_started',
                  run_id: 'nodes-b',
                  node_id: 'node-b-live',
                  node_run_id: 'nodes-b:live-run',
                  node_type: 'llm',
                  title: bLiveNode,
                  started_at: startedAt,
                  event_id: 'nodes-b:1',
                  sequence: 1
                }
              ]
            }}
          />
        </CommitTextProbe>
      </AppProviders>
    );
    expect(fetchSnapshot).toHaveBeenCalledWith('flow-1', 'nodes-b');
    const pendingB = container.textContent;
    await act(async () => {
      bSnapshot.reject(new Error('Run B snapshot failed'));
    });
    expect(await screen.findByText(loadFailed)).toBeVisible();

    for (const text of [firstBCommit, pendingB, container.textContent]) {
      expect(text).toContain(bSummaryNode);
      expect(text).toContain(bLiveNode);
      expect(text).not.toContain(aNode);
    }
    expect(firstBCommit).not.toContain(loadFailed);
    expect(pendingB).not.toContain(loadFailed);
  });

});
