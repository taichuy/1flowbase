import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { StrictMode, useLayoutEffect, type ReactNode } from 'react';
import { afterEach, beforeAll, expect, test, vi } from 'vitest';

import { loadApplicationI18nResources } from '../../../../shared/i18n/app-i18n';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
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
                ...(removeAnswer
                  ? [{ key: 'extra', defaultValue: 'new field' }]
                  : [])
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

function mountSession(
  onCommit?: (session: ReturnType<typeof useAgentFlowDebugSession>) => void
) {
  const client = new QueryClient();
  function useObservedSession(
    props: Parameters<typeof useAgentFlowDebugSession>[0]
  ) {
    const session = useAgentFlowDebugSession(props);
    useLayoutEffect(() => {
      onCommit?.(session);
    }, [session]);
    return session;
  }
  return renderHook(useObservedSession, {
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

function deferred<T = runtimeApi.DebugVariableSnapshot>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

beforeAll(() => loadApplicationI18nResources());

afterEach(() => {
  cleanup();
  resetAuthStore();
  vi.restoreAllMocks();
});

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
      draft_id: 'draft-a',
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
  expect(
    result.current.runContext.fields.some(({ key }) => key === 'extra')
  ).toBe(false);
  const edited = (document: ReturnType<typeof createDocument>) =>
    rerender({ applicationId: 'app-a', draftId: 'draft-a', document });

  await act(async () => {
    result.current.setRunContextValue('node-start', 'query', 'local-a');
  });
  expect(preview()['node-llm']?.text).toBe('old output');
  expect(preview()['node-answer']?.answer).toBe('old answer');
  const remembered = result.current.runContext.remembered;
  expect(remembered).toBe(false);

  const superseded = deferred();
  fetchSnapshot.mockReturnValue(superseded.promise);
  await act(async () => {
    edited(createDocument('Intermediate Start A', 'intermediate'));
  });

  const latest = deferred();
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
    expect.arrayContaining([
      expect.objectContaining({ key: 'extra', value: 'new field' })
    ])
  );
  expect(result.current.runContext.remembered).toBe(remembered);
  expect(preview()['node-llm']).toBeUndefined();
  expect(preview()['node-answer']).toBeUndefined();

  await act(async () => {
    latest.resolve({
      draft_id: 'draft-a',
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
      draft_id: 'draft-a',
      variable_cache: { 'node-llm': { text: 'stale output' } }
    });
  });
  expect(preview()['node-llm']?.text).toBe('new output');
});

function snapshot(
  draft_id: string,
  text: string
): runtimeApi.DebugVariableSnapshot {
  return { draft_id, variable_cache: { 'node-llm': { text } } };
}

function expectOutput(
  session: ReturnType<typeof useAgentFlowDebugSession>,
  value: string | undefined
) {
  expect(session.getNodePreviewVariableCache()['node-llm']?.text).toBe(value);
  const item = session.variableGroups
    .flatMap(({ items }) => items)
    .find(({ key }) => key === 'node-llm.text');
  expect(item?.value).toBe(value);
}

test('the first commit of a replacement draft exposes only its own state', async () => {
  const fetchSnapshot = vi
    .spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
    .mockResolvedValue(snapshot('draft-a', 'output A'));
  const commits: ReturnType<typeof useAgentFlowDebugSession>[] = [];
  const { result, rerender } = mountSession((session) => commits.push(session));
  await act(async () => {
    result.current.setRunContextValue('node-start', 'query', 'edited A');
    result.current.selectRunScope('run-a');
    result.current.setMcpInstanceIds(['mcp-a']);
    result.current.rememberNodePreviewInputs({
      'node-start': { extra: 'input A' }
    });
  });
  expectOutput(result.current, 'output A');
  expect(
    result.current.getNodePreviewVariableCache()['node-start']?.extra
  ).toBe('input A');
  const previousId = result.current.debugSessionId;
  const next = deferred();
  fetchSnapshot.mockReturnValue(next.promise);
  commits.length = 0;
  rerender({
    applicationId: 'app-a',
    draftId: 'draft-b',
    document: createDocument('Start B', 'default-b')
  });
  const first = commits[0]!;
  expect(first.debugSessionId).not.toBe(previousId);
  expect(first.activeRunId).toBeNull();
  expect(first.mcp_instance_ids).toEqual([]);
  const start = first.getNodePreviewVariableCache()['node-start'];
  expect(start?.query).toBe('default-b');
  expect(start?.extra).toBeUndefined();
  expectOutput(first, undefined);
  await act(async () => next.resolve(snapshot('draft-b', 'output B')));
  expectOutput(result.current, 'output B');
});

test('returning to the same run cannot revive a superseded output restore', async () => {
  const fetchSnapshot = vi
    .spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
    .mockResolvedValue(snapshot('draft-a', 'initial'));
  const { result } = mountSession();
  await waitFor(() => expectOutput(result.current, 'initial'));
  const first = deferred();
  const latest = deferred();
  fetchSnapshot.mockReturnValue(first.promise);
  act(() => result.current.selectRunScope('run-a'));
  fetchSnapshot.mockResolvedValue(snapshot('draft-a', 'output B'));
  await act(async () => result.current.selectRunScope('run-b'));
  expectOutput(result.current, 'output B');
  fetchSnapshot.mockReturnValue(latest.promise);
  act(() => result.current.selectRunScope('run-a'));
  expectOutput(result.current, undefined);
  await act(async () => first.resolve(snapshot('draft-a', 'retired A')));
  expectOutput(result.current, undefined);
  await act(async () => latest.resolve(snapshot('draft-a', 'current A')));
  expectOutput(result.current, 'current A');
});

test.each([
  ['different draft', { draft_id: 'draft-b' }],
  ['missing draft', {}],
  ['null draft', { draft_id: null }]
] as const)(
  'rejects an unbound snapshot (%s) and restores a matching one',
  async (_, owner) => {
    const unbound = deferred();
    const valid = deferred();
    const fetchSnapshot = vi
      .spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
      .mockReturnValue(unbound.promise);
    const { result, rerender } = mountSession();

    await act(async () => {
      // A runtime wire payload can violate the TS contract, including null.
      unbound.resolve({
        variable_cache: { 'node-llm': { text: 'unbound output' } },
        ...owner
      } as runtimeApi.DebugVariableSnapshot);
    });
    expectOutput(result.current, undefined);

    fetchSnapshot.mockReturnValue(valid.promise);
    rerender({
      applicationId: 'app-a',
      draftId: 'draft-a',
      document: createDocument('Edited A', 'default-a')
    });
    await act(async () => {
      valid.resolve({
        ...snapshot('draft-a', 'valid A'),
        document_hash: 'run-hash'
      });
    });
    expectOutput(result.current, 'valid A');
  }
);

function deferDelete() {
  useAuthStore.setState({
    sessionStatus: 'authenticated',
    csrfToken: 'csrf-123',
    actor: {
      id: 'user-1',
      account: 'root',
      effective_display_role: 'root',
      current_workspace_id: 'workspace-1'
    }
  });
  const deletion = deferred<{ ok: boolean }>();
  const deleteCache = vi
    .spyOn(runtimeApi, 'deleteDebugVariableCacheEntries')
    .mockReturnValue(deletion.promise);
  return { deletion, deleteCache };
}

test('keeps the active reset clear until DELETE settles, then accepts new output', async () => {
  const { deletion, deleteCache } = deferDelete();
  const pendingBeforeReset = deferred();
  const fetchSnapshot = vi
    .spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
    .mockResolvedValue(snapshot('draft-a', 'previous output'));
  const { result, rerender } = mountSession();
  const edit = (label: string) =>
    rerender({
      applicationId: 'app-a',
      draftId: 'draft-a',
      document: createDocument(label, 'default-a')
    });
  await act(async () => {
    result.current.setRunContextValue('node-start', 'query', 'local edit');
  });
  expectOutput(result.current, 'previous output');
  fetchSnapshot.mockReturnValue(pendingBeforeReset.promise);
  edit('Edited A');

  let deleted = false;
  fetchSnapshot.mockImplementation(async () =>
    deleted
      ? { draft_id: 'draft-a', variable_cache: {} }
      : snapshot('draft-a', 'read before DELETE')
  );
  const sessionId = result.current.debugSessionId;
  fetchSnapshot.mockClear();
  await act(async () => {
    result.current.resetVariableCache();
  });
  expect(deleteCache).toHaveBeenCalledWith('app-a', {}, 'csrf-123');
  expect(result.current.debugSessionId).not.toBe(sessionId);
  expect(
    result.current.runContext.fields.find(({ key }) => key === 'query')?.value
  ).toBe('default-a');
  expectOutput(result.current, undefined);
  expect(fetchSnapshot).not.toHaveBeenCalled();
  await act(async () => {
    pendingBeforeReset.resolve(snapshot('draft-a', 'late pre-reset output'));
  });
  expectOutput(result.current, undefined);

  fetchSnapshot.mockClear();
  await act(async () => {
    deleted = true;
    deletion.resolve({ ok: true });
  });
  expect(fetchSnapshot).toHaveBeenCalledWith('app-a');
  expectOutput(result.current, undefined);

  fetchSnapshot.mockResolvedValue(snapshot('draft-a', 'new valid output'));
  await act(async () => edit('Edited A again'));
  expectOutput(result.current, 'new valid output');
});

test.each(['app-a', 'app-b'])(
  'does not publish a retired reset restore after switching to %s/draft-b',
  async (nextApplication) => {
    const { deletion } = deferDelete();
    const oldGet = deferred();
    let serverDraft = 'draft-a';
    let deleted = false;
    const fetchSnapshot = vi
      .spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
      .mockReturnValue(oldGet.promise);
    const { result, rerender } = mountSession();
    fetchSnapshot.mockImplementation(async (appId) => {
      if (appId === 'app-b') return snapshot('draft-b', 'valid B');
      if (!deleted) return snapshot(serverDraft, 'read before DELETE');
      return snapshot(serverDraft, `valid ${serverDraft}`);
    });
    await act(async () => {
      result.current.resetVariableCache();
    });

    const nextDocument = createDocument('Start B', 'default-b');
    serverDraft = 'draft-b';
    fetchSnapshot.mockClear();
    rerender({
      applicationId: nextApplication,
      draftId: 'draft-b',
      document: nextDocument
    });
    const nextValue = nextApplication === 'app-b' ? 'valid B' : undefined;
    if (nextValue) {
      await waitFor(() => expectOutput(result.current, nextValue));
    } else {
      expectOutput(result.current, undefined);
      expect(fetchSnapshot).not.toHaveBeenCalled();
    }

    fetchSnapshot.mockClear();
    await act(async () => {
      deleted = true;
      deletion.resolve({ ok: true });
    });
    if (nextApplication === 'app-a') {
      expect(fetchSnapshot).toHaveBeenCalledWith('app-a');
    } else {
      expect(fetchSnapshot).not.toHaveBeenCalled();
    }
    expectOutput(result.current, nextValue ?? 'valid draft-b');

    serverDraft = 'draft-a';
    rerender({
      applicationId: 'app-a',
      draftId: 'draft-a',
      document: createDocument('Returned A', 'default-a')
    });
    await waitFor(() => expectOutput(result.current, 'valid draft-a'));
    await act(async () =>
      oldGet.resolve(snapshot('draft-a', 'retired A output'))
    );
    expectOutput(result.current, 'valid draft-a');
  }
);
