import type { ReactNode } from 'react';
import { fireEvent, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { ApplicationRunLogViewer } from '../../components/logs/ApplicationRunLogViewer';

vi.mock('antd', () => ({
  ConfigProvider: ({ children }: { children: ReactNode }) => children
}));
vi.mock('../../components/logs/ApplicationLogsFloatingWindow', () => ({
  ApplicationLogsFloatingWindow: ({ children }: { children: ReactNode }) =>
    children
}));
vi.mock('../../components/logs/ApplicationRunDetailPanel', () => ({
  ApplicationRunDetailPanel: ({
    runId,
    onOpenRunTrace,
    onOpenResumeTimeline
  }: {
    runId: string;
    onOpenRunTrace: () => void;
    onOpenResumeTimeline: (message: {
      runId: string;
      detailRunId: string;
    }) => void;
  }) => (
    <>
      <p>Detail: {runId}</p>
      <button type="button" onClick={onOpenRunTrace}>
        Open trace
      </button>
      <button
        type="button"
        onClick={() =>
          onOpenResumeTimeline({
            runId: 'native-history',
            detailRunId: 'history-target'
          })
        }
      >
        Open timeline
      </button>
    </>
  )
}));
vi.mock('../../components/logs/ApplicationRunResumeTimelinePanel', () => ({
  ApplicationRunResumeTimelinePanel: ({ runId }: { runId: string }) => (
    <p>Timeline: {runId}</p>
  )
}));
vi.mock(
  '../../../agent-flow/components/debug-console/ConversationLogPanel',
  () => ({
    ConversationLogPanel: () => <p>Trace view</p>
  })
);
vi.mock('../../components/logs/application-log-trace-loader', () => ({
  buildApplicationRunTraceMessage: (runId: string) => ({ runId }),
  createApplicationLogTraceLoader: () => undefined
}));
vi.mock(
  '../../../frontstage/lib/native-modules/native-block-surface-context',
  () => ({
    useNativeBlockSurface: () => null
  })
);
vi.mock('../../../../shared/i18n/text', () => ({
  i18nText: (_namespace: string, key: string) => key
}));
vi.mock('../../components/logs/application-run-viewer-styles', () => ({
  shadowViewerStyles: ''
}));
vi.mock('../../api/runtime', () => ({
  fetchApplicationRunOverview: vi.fn(),
  fetchRuntimeDebugArtifact: vi.fn(),
  fetchRuntimeDebugArtifacts: vi.fn()
}));
vi.mock('../../api/trajectory', () => ({ fetchRunPayload: vi.fn() }));

const props = { applicationId: 'app-1', runId: 'run-1', onClose: () => {} };

test('the initial view does not control local navigation on the same mount', () => {
  const { rerender } = render(
    <ApplicationRunLogViewer {...props} view="detail" />
  );
  expect(screen.getByText('Detail: run-1')).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Open trace' }));
  expect(screen.getByText('Trace view')).toBeInTheDocument();

  rerender(<ApplicationRunLogViewer {...props} view="detail" runId="run-2" />);
  expect(screen.getByText('Trace view')).toBeInTheDocument();
  expect(screen.queryByText('Detail: run-2')).not.toBeInTheDocument();

  rerender(
    <ApplicationRunLogViewer
      key="fresh"
      {...props}
      view="detail"
      runId="run-2"
    />
  );
  expect(screen.getByText('Detail: run-2')).toBeInTheDocument();
});

test('the timeline keeps the selected historical run instead of the incoming runId', () => {
  const { rerender } = render(
    <ApplicationRunLogViewer {...props} view="detail" />
  );
  fireEvent.click(screen.getByRole('button', { name: 'Open timeline' }));
  expect(screen.getByText('Timeline: history-target')).toBeInTheDocument();
  expect(
    screen.queryByText('Timeline: native-history')
  ).not.toBeInTheDocument();

  rerender(<ApplicationRunLogViewer {...props} view="trace" runId="run-2" />);
  expect(screen.getByText('Timeline: history-target')).toBeInTheDocument();
  expect(screen.queryByText('Timeline: run-2')).not.toBeInTheDocument();
});
