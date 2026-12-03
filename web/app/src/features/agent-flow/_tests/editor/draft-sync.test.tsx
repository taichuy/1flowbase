import type { SaveConsoleApplicationDraftInput } from '@1flowbase/api-client';
import { authenticateEditor } from '../fixtures/editor-auth';
import type { ReactNode } from 'react';
import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';

import { useDraftSync } from '../../hooks/interactions/use-draft-sync';
import { createNodeDocument } from '../../lib/document/node-factory';
import { AgentFlowEditorStoreProvider } from '../../store/editor/AgentFlowEditorStoreProvider';
import { useAgentFlowEditorStore } from '../../store/editor/provider';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';

function createInitialState(
  document = createDefaultAgentFlowDocument({ flowId: 'flow-1' })
) {
  return {
    flow_id: 'flow-1',
    messages: [],
    draft: {
      id: 'draft-1',
      flow_id: 'flow-1',
      updated_at: '2026-04-16T10:00:00Z',
      document
    },
    analysis: { diagnostics: [], node_outputs: [], variable_catalogs: [] },
    autosave_interval_seconds: 30,
    user_protection_limit: 10,
    versions: []
  };
}

function createVariableAggregatorDocument(valueType: 'string' | 'number') {
  const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
  const aggregator = createNodeDocument(
    'variable_aggregator',
    'node-variable-aggregator'
  );

  aggregator.bindings.groups = {
    kind: 'variable_groups',
    value: [
      {
        key: 'group1',
        valueType,
        candidates: [['node-llm', 'text']]
      }
    ]
  };
  aggregator.outputs = [{ key: 'group1', title: 'group1', valueType }];
  document.graph.nodes.push(aggregator);
  document.graph.edges.push({
    id: 'edge-llm-variable-aggregator',
    source: 'node-llm',
    target: aggregator.id,
    sourceHandle: null,
    targetHandle: null,
    containerId: null,
    points: []
  });

  return document;
}

function createVariableAggregatorDocumentWithInvalidKeys(keys: string[]) {
  const document = createVariableAggregatorDocument('string');
  const aggregator = document.graph.nodes.find(
    (node) => node.id === 'node-variable-aggregator'
  );

  if (!aggregator) {
    throw new Error('Variable Aggregator fixture is missing');
  }

  aggregator.bindings.groups = {
    kind: 'variable_groups',
    value: keys.map((key) => ({
      key,
      valueType: 'string',
      candidates: [['node-llm', 'text']]
    }))
  };

  return document;
}

beforeEach(() => {
  resetAuthStore();
  authenticateEditor();
  useAuthStore.setState({
    sessionStatus: 'authenticated',
    csrfToken: 'csrf-token'
  });
});

afterEach(() => {
  vi.useRealTimers();
});

describe('useDraftSync', () => {
  test.each([
    { permissions: [], save: false, restore: false },
    { permissions: ['save_draft'], save: true, restore: false },
    {
      permissions: ['applications.orchestration.version.restore'],
      save: false,
      restore: true
    }
  ])(
    'does not expand draft grants: $permissions',
    async ({ permissions, save, restore }) => {
      vi.useFakeTimers();
      authenticateEditor(permissions, 'member');
      const initialState = createInitialState();
      const saveDraftOverride = vi.fn(async () => initialState);
      const restoreVersionOverride = vi.fn(async () => initialState);
      const wrapper = ({ children }: { children: ReactNode }) => (
        <AgentFlowEditorStoreProvider initialState={initialState}>
          {children}
        </AgentFlowEditorStoreProvider>
      );
      const { result } = renderHook(
        () => ({
          sync: useDraftSync({
            applicationId: 'app-1',
            saveDraftOverride,
            restoreVersionOverride
          }),
          setDocument: useAgentFlowEditorStore(
            (state) => state.setWorkingDocument
          )
        }),
        { wrapper }
      );
      act(() =>
        result.current.setDocument((document) => ({
          ...document,
          meta: { ...document.meta, name: 'Changed' }
        }))
      );
      await act(async () => {
        await vi.advanceTimersByTimeAsync(30_000);
      });
      expect(saveDraftOverride).toHaveBeenCalledTimes(save ? 1 : 0);
      await act(async () => {
        await result.current.sync.restoreVersion('version-1');
      });
      expect(restoreVersionOverride).toHaveBeenCalledTimes(restore ? 1 : 0);
      if (!save)
        await act(async () => {
          expect(await result.current.sync.saveNow()).toBe(false);
        });
      expect(saveDraftOverride).toHaveBeenCalledTimes(save ? 1 : 0);
    }
  );

  test('updates server candidates only from the autosave response', async () => {
    vi.useFakeTimers();
    const initialState = createInitialState();
    const catalog = {
      node_id: 'node-llm',
      field_path: '',
      variables: [{
        node_id: 'node-start',
        node_label: 'Start',
        output_key: 'saved',
        output_label: 'Saved variable',
        value_type: 'string',
        json_schema: null,
        selector: ['node-start', 'saved']
      }]
    };
    const saveDraftOverride = vi.fn(async ({ document }: SaveConsoleApplicationDraftInput) => ({
      ...createInitialState(document),
      analysis: { ...initialState.analysis, variable_catalogs: [catalog] }
    }));
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={initialState}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(() => ({
      sync: useDraftSync({ applicationId: 'app-1', saveDraftOverride }),
      setDocument: useAgentFlowEditorStore((state) => state.setWorkingDocument),
      analysis: useAgentFlowEditorStore((state) => state.analysis)
    }), { wrapper });
    act(() => result.current.setDocument((document) => ({
      ...document,
      meta: { ...document.meta, name: 'Unsaved' }
    })));
    await act(async () => { await vi.advanceTimersByTimeAsync(29_999); });
    expect(saveDraftOverride).not.toHaveBeenCalled();
    expect(result.current.analysis).toBe(initialState.analysis);

    await act(async () => { await vi.advanceTimersByTimeAsync(1); });
    expect(saveDraftOverride).toHaveBeenCalledOnce();
    expect(result.current.analysis.variable_catalogs).toEqual([catalog]);
  });

  test('stops pending autosave when undo restores equal saved content', async () => {
    vi.useFakeTimers();
    const initialState = createInitialState();
    const saveDraftOverride = vi.fn();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={initialState}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(
      () => ({
        draftSync: useDraftSync({ applicationId: 'app-1', saveDraftOverride }),
        setWorkingDocument: useAgentFlowEditorStore(
          (state) => state.setWorkingDocument
        ),
        restorePreviousDocument: useAgentFlowEditorStore(
          (state) => state.restorePreviousDocument
        )
      }),
      { wrapper }
    );

    act(() => {
      result.current.setWorkingDocument({ ...initialState.draft.document });
    });
    expect(result.current.draftSync.hasPendingChanges).toBe(false);
    act(() => {
      result.current.setWorkingDocument((document) => ({
        ...document,
        meta: { ...document.meta, name: 'Unsaved edit' }
      }));
    });
    expect(result.current.draftSync.hasPendingChanges).toBe(true);
    act(() => {
      result.current.restorePreviousDocument();
    });
    expect(result.current.draftSync.hasPendingChanges).toBe(false);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });
    expect(saveDraftOverride).not.toHaveBeenCalled();
  });

  test.each([false, true])(
    'compares the latest document with normalized server state (in-flight edit: %s)',
    async (editDuringSave) => {
      const initialState = createInitialState();
      let latestDocument = {
        ...initialState.draft.document,
        meta: { ...initialState.draft.document.meta, name: ' Submitted title ' }
      };
      const normalizedDocument = {
        ...latestDocument,
        meta: { ...latestDocument.meta, name: 'Submitted title' }
      };
      let finishSave!: (state: ReturnType<typeof createInitialState>) => void;
      const saveDraftOverride = vi.fn(
        () =>
          new Promise<ReturnType<typeof createInitialState>>((resolve) => {
            finishSave = resolve;
          })
      );
      const wrapper = ({ children }: { children: ReactNode }) => (
        <AgentFlowEditorStoreProvider initialState={initialState}>
          {children}
        </AgentFlowEditorStoreProvider>
      );
      const { result } = renderHook(
        () => ({
          draftSync: useDraftSync({
            applicationId: 'app-1',
            saveDraftOverride,
            getCurrentDocument: () => latestDocument
          }),
          workingDocument: useAgentFlowEditorStore(
            (state) => state.workingDocument
          ),
          lastSavedDocument: useAgentFlowEditorStore(
            (state) => state.lastSavedDocument
          ),
          viewport: useAgentFlowEditorStore((state) => state.viewport),
          setWorkingDocument: useAgentFlowEditorStore(
            (state) => state.setWorkingDocument
          )
        }),
        { wrapper }
      );
      act(() => {
        result.current.setWorkingDocument(latestDocument);
      });
      let saving!: Promise<boolean>;
      act(() => {
        saving = result.current.draftSync.saveNow();
      });
      if (editDuringSave) {
        latestDocument = {
          ...latestDocument,
          meta: { ...latestDocument.meta, name: 'Edited while saving' },
          editor: {
            ...latestDocument.editor,
            viewport: { x: 350, y: 90, zoom: 0.75 }
          }
        };
        act(() => {
          result.current.setWorkingDocument(latestDocument);
        });
      }
      await act(async () => {
        finishSave(createInitialState(normalizedDocument));
        expect(await saving).toBe(true);
      });

      expect(result.current.workingDocument).toBe(latestDocument);
      expect(result.current.lastSavedDocument).toBe(normalizedDocument);
      expect(result.current.viewport).toEqual(latestDocument.editor.viewport);
      expect(result.current.draftSync.hasPendingChanges).toBe(true);
      act(() => {
        result.current.setWorkingDocument({ ...normalizedDocument });
      });
      expect(result.current.draftSync.hasPendingChanges).toBe(false);
    }
  );

  test('saves an incompatible Variable Aggregator candidate as an editable draft', async () => {
    const currentDocument = createVariableAggregatorDocument('number');
    const saveDraftOverride = vi.fn(async (input) =>
      createInitialState(input.document)
    );
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(
      () =>
        useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride,
          getCurrentDocument: () => currentDocument
        }),
      { wrapper }
    );

    await act(async () => {
      expect(await result.current.saveNow()).toBe(true);
    });

    expect(saveDraftOverride).toHaveBeenCalledOnce();
  });

  test('autosaves an incompatible Variable Aggregator candidate as an editable draft', async () => {
    vi.useFakeTimers();
    const currentDocument = createVariableAggregatorDocument('number');
    const saveDraftOverride = vi.fn(async (input) =>
      createInitialState(input.document)
    );
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(
      () => ({
        draftSync: useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride
        }),
        setWorkingDocument: useAgentFlowEditorStore(
          (state) => state.setWorkingDocument
        )
      }),
      { wrapper }
    );

    act(() => {
      result.current.setWorkingDocument(currentDocument);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });

    expect(saveDraftOverride).toHaveBeenCalledOnce();
  });

  test('AC-011 keeps a compatible Variable Aggregator group saveable', async () => {
    const currentDocument = createVariableAggregatorDocument('string');
    const saveDraftOverride = vi.fn(async (input) => ({
      ...createInitialState(input.document),
      draft: {
        ...createInitialState(input.document).draft,
        document: input.document
      }
    }));
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(
      () =>
        useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride,
          getCurrentDocument: () => currentDocument
        }),
      { wrapper }
    );

    await act(async () => {
      expect(await result.current.saveNow()).toBe(true);
    });

    expect(saveDraftOverride).toHaveBeenCalledOnce();
  });

  test('saves invalid Variable Aggregator keys as an editable draft', async () => {
    const currentDocument = createVariableAggregatorDocumentWithInvalidKeys([
      'bad-key'
    ]);
    const saveDraftOverride = vi.fn(async (input) =>
      createInitialState(input.document)
    );
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(
      () =>
        useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride,
          getCurrentDocument: () => currentDocument
        }),
      { wrapper }
    );

    await act(async () => {
      expect(await result.current.saveNow()).toBe(true);
    });
    expect(saveDraftOverride).toHaveBeenCalledOnce();
  });

  test('autosaves duplicate Variable Aggregator keys as an editable draft', async () => {
    vi.useFakeTimers();
    const currentDocument = createVariableAggregatorDocumentWithInvalidKeys([
      'group1',
      'group1'
    ]);
    const saveDraftOverride = vi.fn(async (input) =>
      createInitialState(input.document)
    );
    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );
    const { result } = renderHook(
      () => ({
        draftSync: useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride
        }),
        setWorkingDocument: useAgentFlowEditorStore(
          (state) => state.setWorkingDocument
        )
      }),
      { wrapper }
    );

    act(() => {
      result.current.setWorkingDocument(currentDocument);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });

    expect(saveDraftOverride).toHaveBeenCalledOnce();
  });

  test('restores server draft and clears transient editor state', async () => {
    const restoreVersionOverride = vi.fn().mockResolvedValue({
      ...createInitialState({
        ...createDefaultAgentFlowDocument({ flowId: 'flow-1' }),
        meta: {
          ...createDefaultAgentFlowDocument({ flowId: 'flow-1' }).meta,
          name: 'Recovered flow'
        }
      }),
      draft: {
        ...createInitialState().draft,
        updated_at: '2026-04-16T10:20:00Z',
        document: {
          ...createDefaultAgentFlowDocument({ flowId: 'flow-1' }),
          meta: {
            ...createDefaultAgentFlowDocument({ flowId: 'flow-1' }).meta,
            name: 'Recovered flow'
          }
        }
      }
    });

    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );

    const { result } = renderHook(
      () => {
        const draftSync = useDraftSync({
          applicationId: 'app-1',
          restoreVersionOverride
        });

        return {
          draftSync,
          selectedNodeId: useAgentFlowEditorStore(
            (state) => state.selectedNodeId
          ),
          activeContainerPath: useAgentFlowEditorStore(
            (state) => state.activeContainerPath
          ),
          nodePickerOpen: useAgentFlowEditorStore(
            (state) => state.nodePickerState.open
          ),
          focusedFieldKey: useAgentFlowEditorStore(
            (state) => state.focusedFieldKey
          ),
          workingDocument: useAgentFlowEditorStore(
            (state) => state.workingDocument
          ),
          setSelection: useAgentFlowEditorStore((state) => state.setSelection),
          setPanelState: useAgentFlowEditorStore(
            (state) => state.setPanelState
          ),
          setInteractionState: useAgentFlowEditorStore(
            (state) => state.setInteractionState
          )
        };
      },
      { wrapper }
    );

    act(() => {
      result.current.setSelection({
        selectedNodeId: 'node-answer',
        selectedNodeIds: ['node-answer'],
        focusedFieldKey: 'bindings.answer_template'
      });
      result.current.setPanelState({
        historyOpen: true,
        nodePickerState: {
          open: true,
          anchorNodeId: 'node-llm',
          anchorEdgeId: null,
          anchorCanvasPosition: null
        }
      });
      result.current.setInteractionState({
        activeContainerPath: ['node-iteration-1']
      });
    });

    await act(async () => {
      await result.current.draftSync.restoreVersion('version-5');
    });

    expect(restoreVersionOverride).toHaveBeenCalledWith('version-5');
    expect(result.current.draftSync.status).toBe('idle');
    expect(result.current.workingDocument.meta.name).toBe('Recovered flow');
    expect(result.current.activeContainerPath).toEqual([]);
    expect(result.current.nodePickerOpen).toBe(false);
    expect(result.current.focusedFieldKey).toBe(null);
    expect(result.current.selectedNodeId).toBe(null);
  });

  test('manual save reads the latest viewport from the provided getter', async () => {
    const latestDocumentRef = {
      current: createDefaultAgentFlowDocument({ flowId: 'flow-1' })
    };
    const saveDraftOverride = vi.fn(async (input) => ({
      ...createInitialState(input.document),
      draft: {
        ...createInitialState(input.document).draft,
        id: 'draft-2',
        updated_at: '2026-04-16T10:10:00Z',
        document: input.document
      }
    }));

    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );

    const { result } = renderHook(
      () => ({
        draftSync: useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride,
          getCurrentDocument: () => latestDocumentRef.current
        }),
        workingDocument: useAgentFlowEditorStore(
          (state) => state.workingDocument
        )
      }),
      { wrapper }
    );

    latestDocumentRef.current = {
      ...latestDocumentRef.current,
      editor: {
        ...latestDocumentRef.current.editor,
        viewport: { x: 120, y: 48, zoom: 0.85 }
      }
    };

    await act(async () => {
      await result.current.draftSync.saveNow();
    });

    expect(saveDraftOverride).toHaveBeenCalledWith(
      expect.objectContaining({
        change_kind: 'layout',
        document: expect.objectContaining({
          editor: expect.objectContaining({
            viewport: { x: 120, y: 48, zoom: 0.85 }
          })
        })
      })
    );
    expect(result.current.workingDocument.editor.viewport).toEqual({
      x: 120,
      y: 48,
      zoom: 0.85
    });
  });

  test('save sync keeps the current editor surface unchanged', async () => {
    const saveDraftOverride = vi.fn(async (input) => ({
      ...createInitialState(input.document),
      draft: {
        ...createInitialState(input.document).draft,
        id: 'draft-2',
        updated_at: '2026-04-16T10:10:00Z',
        document: input.document
      }
    }));

    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );

    const { result } = renderHook(
      () => {
        const draftSync = useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride
        });

        return {
          draftSync,
          selectedNodeId: useAgentFlowEditorStore(
            (state) => state.selectedNodeId
          ),
          focusedFieldKey: useAgentFlowEditorStore(
            (state) => state.focusedFieldKey
          ),
          historyOpen: useAgentFlowEditorStore((state) => state.historyOpen),
          activeContainerPath: useAgentFlowEditorStore(
            (state) => state.activeContainerPath
          ),
          setSelection: useAgentFlowEditorStore((state) => state.setSelection),
          setPanelState: useAgentFlowEditorStore(
            (state) => state.setPanelState
          ),
          setInteractionState: useAgentFlowEditorStore(
            (state) => state.setInteractionState
          )
        };
      },
      { wrapper }
    );

    act(() => {
      result.current.setSelection({
        selectedNodeId: 'node-answer',
        selectedNodeIds: ['node-answer'],
        focusedFieldKey: 'bindings.answer_template'
      });
      result.current.setPanelState({
        historyOpen: true
      });
      result.current.setInteractionState({
        activeContainerPath: ['node-iteration-1']
      });
    });

    await act(async () => {
      await result.current.draftSync.saveNow();
    });

    expect(result.current.selectedNodeId).toBe('node-answer');
    expect(result.current.focusedFieldKey).toBe('bindings.answer_template');
    expect(result.current.historyOpen).toBe(true);
    expect(result.current.activeContainerPath).toEqual(['node-iteration-1']);
  });

  test('autosaves layout changes on interval and preserves layout classification', async () => {
    vi.useFakeTimers();
    const layoutChangedDocument = {
      ...createDefaultAgentFlowDocument({ flowId: 'flow-1' }),
      editor: {
        ...createDefaultAgentFlowDocument({ flowId: 'flow-1' }).editor,
        viewport: { x: 120, y: 48, zoom: 0.85 }
      }
    };
    const saveDraftOverride = vi.fn(async (input) => ({
      ...createInitialState(input.document),
      draft: {
        ...createInitialState(input.document).draft,
        updated_at: '2026-04-16T10:30:00Z',
        document: input.document
      }
    }));

    const wrapper = ({ children }: { children: ReactNode }) => (
      <AgentFlowEditorStoreProvider initialState={createInitialState()}>
        {children}
      </AgentFlowEditorStoreProvider>
    );

    const { result } = renderHook(
      () => ({
        draftSync: useDraftSync({
          applicationId: 'app-1',
          saveDraftOverride
        }),
        setWorkingDocument: useAgentFlowEditorStore(
          (state) => state.setWorkingDocument
        )
      }),
      { wrapper }
    );

    act(() => {
      result.current.setWorkingDocument(layoutChangedDocument);
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });

    expect(saveDraftOverride).toHaveBeenCalledWith(
      expect.objectContaining({
        change_kind: 'layout',
        document: expect.objectContaining({
          editor: expect.objectContaining({
            viewport: { x: 120, y: 48, zoom: 0.85 }
          })
        })
      })
    );
    expect(['idle', 'saved']).toContain(result.current.draftSync.status);
  });
});
