import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import { StrictMode, type ReactNode } from 'react';
import { afterEach, beforeAll, expect, test, vi } from 'vitest';

import { loadApplicationI18nResources } from '../../../../shared/i18n/app-i18n';
import * as runtimeApi from '../../api/runtime';
import { useAgentFlowDebugSession } from '../../hooks/runtime/useAgentFlowDebugSession';

function createDocument(
  label: string,
  defaultValue: string,
  removeAnswer = false
) {
  const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
  document.graph.nodes = document.graph.nodes
    .filter((node) => !removeAnswer || node.id !== 'node-answer')
    .map((node) =>
      node.type === 'start'
        ? {
            ...node,
            alias: label,
            config: {
              ...node.config,
              input_fields: [
                { key: 'query', defaultValue },
                ...(removeAnswer ? [{ key: 'extra', defaultValue: 'new field' }] : [])
              ]
            }
          }
        : node
    );
  if (removeAnswer) {
    document.graph.edges = document.graph.edges.filter(
      (edge) => edge.target !== 'node-answer'
    );
  }
  return document;
}

function mountSession() {
  const client = new QueryClient();
  return renderHook(useAgentFlowDebugSession, {
    initialProps: {
      applicationId: 'app-a',
      draftId: 'draft-a',
      document: createDocument('Start A', 'default-a')
    },
    wrapper: function Wrapper({ children }: { children: ReactNode }) {
      return (
        <StrictMode>
          <QueryClientProvider client={client}>{children}</QueryClientProvider>
        </StrictMode>
      );
    }
  });
}

function deferredSnapshot() {
  let resolve!: (snapshot: runtimeApi.DebugVariableSnapshot) => void;
  const promise = new Promise<runtimeApi.DebugVariableSnapshot>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

beforeAll(() => loadApplicationI18nResources());

afterEach(() => vi.restoreAllMocks());

test.each([
  { transition: 'application and draft', applicationId: 'app-b' },
  { transition: 'draft only', applicationId: 'app-a' }
])(
  'resets edited context in StrictMode when changing $transition',
  async ({ applicationId }) => {
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot').mockResolvedValue({
      variable_cache: {}
    });
    const { result, rerender } = mountSession();
    const query = () =>
      result.current.runContext.fields.find((field) => field.key === 'query');

    await act(async () => {
      result.current.setRunContextValue('node-start', 'query', 'local-a');
    });
    expect(query()?.value).toBe('local-a');

    rerender({
      applicationId,
      draftId: 'draft-b',
      document: createDocument('Start B', 'default-b')
    });

    expect(query()?.nodeLabel).toBe('Start B');
    expect(query()?.value).toBe('default-b');
  }
);

test('keeps local context on a same-draft edit while rebuilding fields and refreshing output', async () => {
  const fetchSnapshot = vi
    .spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
    .mockResolvedValue({
      variable_cache: {
        'node-llm': { text: 'old output' },
        'node-answer': { answer: 'old answer' }
      }
    });
  const { result, rerender } = mountSession();
  const preview = () => result.current.getNodePreviewVariableCache();
  const query = () =>
    result.current.runContext.fields.find((field) => field.key === 'query');
  const sessionId = result.current.debugSessionId;
  expect(result.current.runContext.fields.some(({ key }) => key === 'extra')).toBe(false);
  const edited = (document: ReturnType<typeof createDocument>) =>
    rerender({ applicationId: 'app-a', draftId: 'draft-a', document });

  await act(async () => {
    result.current.setRunContextValue('node-start', 'query', 'local-a');
  });
  expect(preview()['node-llm']?.text).toBe('old output');
  expect(preview()['node-answer']?.answer).toBe('old answer');
  const remembered = result.current.runContext.remembered;
  expect(remembered).toBe(false);

  const superseded = deferredSnapshot();
  fetchSnapshot.mockReturnValue(superseded.promise);
  await act(async () => {
    edited(createDocument('Intermediate Start A', 'intermediate'));
  });

  const latest = deferredSnapshot();
  fetchSnapshot.mockReturnValue(latest.promise);
  await act(async () => {
    edited(createDocument('Edited Start A', 'edited-default', true));
  });
  expect(result.current.debugSessionId).toBe(sessionId);
  expect(query()).toMatchObject({
    nodeLabel: 'Edited Start A',
    value: 'local-a'
  });
  expect(result.current.runContext.fields).toEqual(
    expect.arrayContaining([expect.objectContaining({ key: 'extra', value: 'new field' })])
  );
  expect(result.current.runContext.remembered).toBe(remembered);
  expect(preview()['node-llm']).toBeUndefined();
  expect(preview()['node-answer']).toBeUndefined();

  await act(async () => {
    latest.resolve({
      variable_cache: {
        'node-llm': { text: 'new output' },
        'node-answer': { answer: 'removed output' }
      }
    });
  });
  expect(preview()['node-llm']?.text).toBe('new output');
  expect(preview()['node-answer']).toBeUndefined();

  await act(async () => {
    superseded.resolve({
      variable_cache: { 'node-llm': { text: 'stale output' } }
    });
  });
  expect(preview()['node-llm']?.text).toBe('new output');
});
