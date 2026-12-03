import { act, renderHook } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import type { FlowDocumentAnalysis } from '@1flowbase/api-client';
import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';
import type { FlowAuthoringDocument } from '@1flowbase/flow-schema';

import { analyzeNodeVariables } from '../node-variable-catalog';
import { useNodeVariableCatalog } from '../use-node-variable-catalog';

vi.mock('../node-variable-catalog', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../node-variable-catalog')>()),
  analyzeNodeVariables: vi.fn()
}));

const saved = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
const node = { ...saved.graph.nodes[1], id: 'new-node' };
const disconnected = {
  ...saved,
  graph: { ...saved.graph, nodes: [...saved.graph.nodes, node] }
};
const connect = (source: string) => ({
  ...disconnected,
  graph: {
    ...disconnected.graph,
    edges: [
      ...disconnected.graph.edges,
      {
        id: 'new-edge',
        source,
        target: node.id,
        sourceHandle: 'output',
        targetHandle: null,
        containerId: null,
        points: []
      }
    ]
  }
});
const empty: FlowDocumentAnalysis = {
  diagnostics: [],
  node_outputs: [],
  variable_catalogs: []
};
const catalog: FlowDocumentAnalysis = {
  ...empty,
  variable_catalogs: [
    {
      node_id: node.id,
      field_path: '',
      variables: [
        {
          node_id: 'visible_internal_llm_tool',
          node_label: 'tool',
          output_key: 'task',
          output_label: 'task',
          value_type: 'string',
          json_schema: null,
          selector: ['visible_internal_llm_tool', 'arguments', 'task']
        }
      ]
    }
  ]
};

afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

const tick = () =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(350);
  });

function setup() {
  vi.useFakeTimers();
  return renderHook(
    ({
      document,
      selected,
      lastSaved
    }: {
      document: FlowAuthoringDocument;
      selected: string;
      lastSaved: FlowAuthoringDocument;
    }) => useNodeVariableCatalog('app', document, lastSaved, selected, empty),
    {
      initialProps: { document: saved, selected: 'node-llm', lastSaved: saved }
    }
  );
}

test('refreshes a newly added node before it is wired or saved', async () => {
  vi.mocked(analyzeNodeVariables).mockResolvedValue(catalog);
  const { result, rerender } = setup();
  rerender({ document: disconnected, selected: node.id, lastSaved: saved });
  expect(result.current.status).toBe('pending');
  await tick();
  expect(analyzeNodeVariables).toHaveBeenCalledExactlyOnceWith(
    'app', disconnected, node.id, expect.any(AbortSignal)
  );
  expect(result.current.analysis).toBe(catalog);
});

test('batches connect changes, sends the latest draft and does not fetch on text or selection changes', async () => {
  vi.mocked(analyzeNodeVariables).mockResolvedValue(catalog);
  const { result, rerender } = setup();
  rerender({ document: disconnected, selected: node.id, lastSaved: saved });
  rerender({
    document: connect('node-start'),
    selected: node.id,
    lastSaved: saved
  });
  const connected = connect('node-llm');
  rerender({ document: connected, selected: node.id, lastSaved: saved });
  const typed = { ...connected, meta: { ...connected.meta, name: 'Typing' } };
  rerender({ document: typed, selected: node.id, lastSaved: saved });
  expect(result.current).toMatchObject({
    status: 'pending',
    isRefreshing: true,
    analysis: null
  });
  await tick();
  expect(analyzeNodeVariables).toHaveBeenCalledExactlyOnceWith(
    'app',
    typed,
    node.id,
    expect.any(AbortSignal)
  );
  expect(result.current.analysis).toBe(catalog);
  rerender({ document: typed, selected: 'node-llm', lastSaved: saved });
  rerender({ document: typed, selected: node.id, lastSaved: saved });
  await tick();
  expect(analyzeNodeVariables).toHaveBeenCalledTimes(1);
  expect(result.current.analysis).toBe(catalog);
});

test('withdraws old candidates immediately and rejects an obsolete response after a disconnect', async () => {
  let resolveOld!: (value: FlowDocumentAnalysis) => void;
  const obsolete = new Promise<FlowDocumentAnalysis>((resolve) => {
    resolveOld = resolve;
  });
  vi.mocked(analyzeNodeVariables)
    .mockReturnValueOnce(obsolete)
    .mockResolvedValueOnce(empty);
  const { result, rerender } = setup();
  rerender({
    document: connect('node-llm'),
    selected: node.id,
    lastSaved: saved
  });
  await tick();
  const signal = vi.mocked(analyzeNodeVariables).mock.calls[0][3];
  rerender({ document: disconnected, selected: node.id, lastSaved: saved });
  expect(result.current.analysis).toBeNull();
  expect(signal.aborted).toBe(true);
  await tick();
  await act(async () => resolveOld(catalog));
  expect(result.current.analysis).toBe(empty);
  expect(analyzeNodeVariables).toHaveBeenCalledTimes(2);
});

test('ignores unrelated edits and prefers a just-saved snapshot to pending analysis', async () => {
  vi.mocked(analyzeNodeVariables).mockResolvedValue(catalog);
  const { result, rerender } = setup();
  const connected = connect('node-llm');
  rerender({ document: connected, selected: 'node-llm', lastSaved: saved });
  rerender({ document: connected, selected: node.id, lastSaved: saved });
  await tick();
  expect(analyzeNodeVariables).not.toHaveBeenCalled();
  expect(result.current.status).toBe('unconfirmed');
  const reconnected = connect('node-start');
  rerender({ document: reconnected, selected: node.id, lastSaved: saved });
  rerender({
    document: reconnected,
    selected: node.id,
    lastSaved: reconnected
  });
  await tick();
  expect(analyzeNodeVariables).not.toHaveBeenCalled();
  expect(result.current).toEqual({ status: 'ready', analysis: empty });
});
