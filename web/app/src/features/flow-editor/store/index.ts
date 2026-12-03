import type { ConsoleApplicationOrchestrationState } from '@1flowbase/api-client';
import type { FlowAuthoringDocument } from '@1flowbase/flow-schema';
import { createStore } from 'zustand/vanilla';

import { NODE_DETAIL_DEFAULT_WIDTH } from './detail-panel-width';
import type { DocumentSlice } from './slices/document-slice';
import type { InteractionSlice } from './slices/interaction-slice';
import type { PanelSlice } from './slices/panel-slice';
import type { SelectionSlice } from './slices/selection-slice';
import type { SyncSlice } from './slices/sync-slice';
import type { ViewportSlice } from './slices/viewport-slice';

const MAX_UNDO_STACK_SIZE = 50;

function getDefaultSelectedNodeId() {
  return null;
}

function hasDocumentChanged(
  current: DocumentSlice['workingDocument'],
  lastSaved: DocumentSlice['lastSavedDocument']
) {
  return JSON.stringify(current) !== JSON.stringify(lastSaved);
}

function hasOwnProperty<Key extends PropertyKey>(
  value: object,
  key: Key
): value is object & Record<Key, unknown> {
  return Object.prototype.hasOwnProperty.call(value, key);
}

export interface FlowEditorState
  extends
    DocumentSlice,
    SelectionSlice,
    ViewportSlice,
    PanelSlice,
    InteractionSlice,
    SyncSlice {
  autosaveIntervalMs: number;
  userProtectionLimit: number;
  messages: ConsoleApplicationOrchestrationState['messages'];
  analysis: ConsoleApplicationOrchestrationState['analysis'];
  setWorkingDocument: (
    update:
      | FlowAuthoringDocument
      | ((document: FlowAuthoringDocument) => FlowAuthoringDocument)
  ) => void;
  redoStack: FlowAuthoringDocument[];
  restorePreviousDocument: () => void;
  restoreNextDocument: () => void;
  setSelection: (payload: Partial<SelectionSlice>) => void;
  setViewportState: (payload: Partial<ViewportSlice>) => void;
  setPanelState: (
    payload: Partial<
      Pick<
        FlowEditorState,
        'issuesOpen' | 'historyOpen' | 'nodeDetailWidth' | 'nodePickerState'
      >
    >
  ) => void;
  setInteractionState: (payload: Partial<InteractionSlice>) => void;
  setAutosaveStatus: (status: SyncSlice['autosaveStatus']) => void;
  setSyncState: (payload: Partial<SyncSlice>) => void;
  focusIssueField: (payload: {
    nodeId: string;
    sectionKey: SelectionSlice['openInspectorSectionKey'];
    fieldKey: string | null;
  }) => void;
  syncSavedServerState: (
    state: ConsoleApplicationOrchestrationState,
    workingDocument?: FlowAuthoringDocument
  ) => void;
  replaceFromServerState: (state: ConsoleApplicationOrchestrationState) => void;
  clearRunEntryTransientState: () => void;
  resetTransientInteractionState: () => void;
}

export function createFlowEditorStore(
  state: ConsoleApplicationOrchestrationState
) {
  const selectedNodeId = getDefaultSelectedNodeId();

  return createStore<FlowEditorState>((set) => ({
    workingDocument: state.draft.document,
    lastSavedDocument: state.draft.document,
    undoStack: [],
    redoStack: [],
    draftMeta: {
      draftId: state.draft.id,
      flowId: state.flow_id,
      updatedAt: state.draft.updated_at
    },
    versions: state.versions,
    selectedNodeId,
    selectedEdgeId: null,
    selectedNodeIds: selectedNodeId ? [selectedNodeId] : [],
    selectionMode: 'single',
    focusedFieldKey: null,
    openInspectorSectionKey: null,
    viewport: state.draft.document.editor.viewport,
    controlMode: 'pointer',
    isFittingView: false,
    issuesOpen: false,
    historyOpen: false,
    nodeDetailWidth: NODE_DETAIL_DEFAULT_WIDTH,
    nodePickerState: {
      open: false,
      anchorNodeId: null,
      anchorEdgeId: null,
      anchorCanvasPosition: null
    },
    activeContainerPath: [],
    connectingPayload: {
      sourceNodeId: null,
      sourceHandleId: null,
      sourceNodeType: null
    },
    hoveredNodeId: null,
    hoveredEdgeId: null,
    highlightedIssueId: null,
    pendingLocateNodeId: null,
    autosaveStatus: 'idle',
    isRestoringVersion: false,
    isDirty: false,
    lastChangeKind: null,
    lastChangeSummary: null,
    autosaveIntervalMs: state.autosave_interval_seconds * 1000,
    userProtectionLimit: state.user_protection_limit,
    messages: state.messages,
    analysis: state.analysis,
    setWorkingDocument: (update) =>
      set((current) => {
        const workingDocument =
          typeof update === 'function'
            ? update(current.workingDocument)
            : update;

        if (workingDocument === current.workingDocument) {
          return current;
        }

        const undoStack = [
          ...current.undoStack.slice(-(MAX_UNDO_STACK_SIZE - 1)),
          current.workingDocument
        ];

        return {
          workingDocument,
          activeContainerPath: current.activeContainerPath.filter((id) =>
            workingDocument.graph.nodes.some((node) => node.id === id)
          ),
          undoStack,
          redoStack: [],
          viewport: workingDocument.editor.viewport,
          isDirty: hasDocumentChanged(
            workingDocument,
            current.lastSavedDocument
          )
        };
      }),
    restorePreviousDocument: () =>
      set((current) => {
        const previousDocument = current.undoStack.at(-1);

        if (!previousDocument) {
          return current;
        }

        const nextNodeIds = new Set(
          previousDocument.graph.nodes.map((node) => node.id)
        );
        const nextEdgeIds = new Set(
          previousDocument.graph.edges.map((edge) => edge.id)
        );
        const selectedNodeId =
          current.selectedNodeId && nextNodeIds.has(current.selectedNodeId)
            ? current.selectedNodeId
            : null;
        const selectedEdgeId =
          current.selectedEdgeId && nextEdgeIds.has(current.selectedEdgeId)
            ? current.selectedEdgeId
            : null;
        const selectedNodeIds = current.selectedNodeIds.filter((nodeId) =>
          nextNodeIds.has(nodeId)
        );

        return {
          workingDocument: previousDocument,
          activeContainerPath: current.activeContainerPath.filter((id) =>
            nextNodeIds.has(id)
          ),
          undoStack: current.undoStack.slice(0, -1),
          redoStack: [
            ...current.redoStack.slice(-(MAX_UNDO_STACK_SIZE - 1)),
            current.workingDocument
          ],
          viewport: previousDocument.editor.viewport,
          selectedNodeId,
          selectedEdgeId,
          selectedNodeIds,
          focusedFieldKey: selectedNodeId ? current.focusedFieldKey : null,
          openInspectorSectionKey: selectedNodeId
            ? current.openInspectorSectionKey
            : null,
          isDirty: hasDocumentChanged(
            previousDocument,
            current.lastSavedDocument
          )
        };
      }),
    restoreNextDocument: () =>
      set((current) => {
        const document = current.redoStack.at(-1);
        if (!document) return current;
        const nodeIds = new Set(document.graph.nodes.map((node) => node.id));
        const selectedNodeId =
          current.selectedNodeId && nodeIds.has(current.selectedNodeId)
            ? current.selectedNodeId
            : null;
        return {
          workingDocument: document,
          activeContainerPath: current.activeContainerPath.filter((id) =>
            nodeIds.has(id)
          ),
          viewport: document.editor.viewport,
          undoStack: [
            ...current.undoStack.slice(-(MAX_UNDO_STACK_SIZE - 1)),
            current.workingDocument
          ],
          redoStack: current.redoStack.slice(0, -1),
          selectedNodeId,
          selectedNodeIds: current.selectedNodeIds.filter((id) =>
            nodeIds.has(id)
          ),
          selectedEdgeId: document.graph.edges.some(
            (edge) => edge.id === current.selectedEdgeId
          )
            ? current.selectedEdgeId
            : null,
          focusedFieldKey: selectedNodeId ? current.focusedFieldKey : null,
          openInspectorSectionKey: selectedNodeId
            ? current.openInspectorSectionKey
            : null,
          isDirty: hasDocumentChanged(document, current.lastSavedDocument)
        };
      }),
    setSelection: (payload) =>
      set((current) => ({
        selectedNodeId: Object.prototype.hasOwnProperty.call(
          payload,
          'selectedNodeId'
        )
          ? payload.selectedNodeId
          : current.selectedNodeId,
        selectedEdgeId: Object.prototype.hasOwnProperty.call(
          payload,
          'selectedEdgeId'
        )
          ? payload.selectedEdgeId
          : current.selectedEdgeId,
        selectedNodeIds: Object.prototype.hasOwnProperty.call(
          payload,
          'selectedNodeIds'
        )
          ? payload.selectedNodeIds
          : current.selectedNodeIds,
        selectionMode: Object.prototype.hasOwnProperty.call(
          payload,
          'selectionMode'
        )
          ? payload.selectionMode
          : current.selectionMode,
        focusedFieldKey: Object.prototype.hasOwnProperty.call(
          payload,
          'focusedFieldKey'
        )
          ? payload.focusedFieldKey
          : current.focusedFieldKey,
        openInspectorSectionKey: Object.prototype.hasOwnProperty.call(
          payload,
          'openInspectorSectionKey'
        )
          ? payload.openInspectorSectionKey
          : current.openInspectorSectionKey
      })),
    setViewportState: (payload) =>
      set((current) => ({
        viewport: payload.viewport ?? current.viewport,
        controlMode: payload.controlMode ?? current.controlMode,
        isFittingView: payload.isFittingView ?? current.isFittingView
      })),
    setPanelState: (payload) =>
      set((current) => ({
        issuesOpen: payload.issuesOpen ?? current.issuesOpen,
        historyOpen: payload.historyOpen ?? current.historyOpen,
        nodeDetailWidth: payload.nodeDetailWidth ?? current.nodeDetailWidth,
        nodePickerState: payload.nodePickerState
          ? {
              ...current.nodePickerState,
              ...payload.nodePickerState
            }
          : current.nodePickerState
      })),
    setInteractionState: (payload) =>
      set((current) => ({
        activeContainerPath:
          payload.activeContainerPath ?? current.activeContainerPath,
        connectingPayload: payload.connectingPayload
          ? {
              ...current.connectingPayload,
              ...payload.connectingPayload
            }
          : current.connectingPayload,
        hoveredNodeId: hasOwnProperty(payload, 'hoveredNodeId')
          ? (payload.hoveredNodeId ?? null)
          : current.hoveredNodeId,
        hoveredEdgeId: hasOwnProperty(payload, 'hoveredEdgeId')
          ? (payload.hoveredEdgeId ?? null)
          : current.hoveredEdgeId,
        highlightedIssueId: hasOwnProperty(payload, 'highlightedIssueId')
          ? (payload.highlightedIssueId ?? null)
          : current.highlightedIssueId,
        pendingLocateNodeId: hasOwnProperty(payload, 'pendingLocateNodeId')
          ? (payload.pendingLocateNodeId ?? null)
          : current.pendingLocateNodeId
      })),
    setAutosaveStatus: (autosaveStatus) => set({ autosaveStatus }),
    setSyncState: (payload) =>
      set((current) => ({
        autosaveStatus: payload.autosaveStatus ?? current.autosaveStatus,
        isRestoringVersion:
          payload.isRestoringVersion ?? current.isRestoringVersion,
        isDirty: payload.isDirty ?? current.isDirty,
        lastChangeKind: payload.lastChangeKind ?? current.lastChangeKind,
        lastChangeSummary:
          payload.lastChangeSummary ?? current.lastChangeSummary
      })),
    focusIssueField: ({ nodeId, sectionKey, fieldKey }) =>
      set({
        selectedNodeId: nodeId,
        selectedNodeIds: [nodeId],
        selectionMode: 'single',
        openInspectorSectionKey: sectionKey,
        focusedFieldKey: fieldKey,
        issuesOpen: false
      }),
    syncSavedServerState: (nextState, workingDocument) => {
      set((current) => {
        const nextWorkingDocument = workingDocument ?? current.workingDocument;

        return {
          workingDocument: nextWorkingDocument,
          lastSavedDocument: nextState.draft.document,
          undoStack: current.undoStack,
          draftMeta: {
            draftId: nextState.draft.id,
            flowId: nextState.flow_id,
            updatedAt: nextState.draft.updated_at
          },
          versions: nextState.versions,
          viewport: workingDocument
            ? nextWorkingDocument.editor.viewport
            : current.viewport,
          isDirty: hasDocumentChanged(
            nextWorkingDocument,
            nextState.draft.document
          ),
          autosaveIntervalMs: nextState.autosave_interval_seconds * 1000,
          userProtectionLimit: nextState.user_protection_limit,
          messages: nextState.messages,
          analysis: nextState.analysis
        };
      });
    },
    replaceFromServerState: (nextState) => {
      const nextSelectedNodeId = getDefaultSelectedNodeId();

      set((current) => ({
        workingDocument: nextState.draft.document,
        lastSavedDocument: nextState.draft.document,
        undoStack: [],
        redoStack: [],
        draftMeta: {
          draftId: nextState.draft.id,
          flowId: nextState.flow_id,
          updatedAt: nextState.draft.updated_at
        },
        versions: nextState.versions,
        selectedNodeId: nextSelectedNodeId,
        selectedEdgeId: null,
        selectedNodeIds: nextSelectedNodeId ? [nextSelectedNodeId] : [],
        selectionMode: 'single',
        focusedFieldKey: null,
        openInspectorSectionKey: null,
        viewport: nextState.draft.document.editor.viewport,
        issuesOpen: false,
        historyOpen: false,
        nodeDetailWidth: current.nodeDetailWidth,
        nodePickerState: {
          open: false,
          anchorNodeId: null,
          anchorEdgeId: null,
          anchorCanvasPosition: null
        },
        activeContainerPath: [],
        connectingPayload: {
          sourceNodeId: null,
          sourceHandleId: null,
          sourceNodeType: null
        },
        hoveredNodeId: null,
        hoveredEdgeId: null,
        highlightedIssueId: null,
        pendingLocateNodeId: null,
        autosaveStatus: 'idle',
        isRestoringVersion: false,
        isDirty: false,
        lastChangeKind: null,
        lastChangeSummary: null,
        autosaveIntervalMs: nextState.autosave_interval_seconds * 1000,
        userProtectionLimit: nextState.user_protection_limit,
        messages: nextState.messages,
        analysis: nextState.analysis
      }));
    },
    clearRunEntryTransientState: () =>
      set((current) => ({
        selectedNodeId: null,
        selectedNodeIds: [],
        selectedEdgeId: null,
        historyOpen: false,
        issuesOpen: false,
        nodePickerState: {
          ...current.nodePickerState,
          open: false,
          anchorNodeId: null,
          anchorEdgeId: null,
          anchorCanvasPosition: null
        },
        pendingLocateNodeId: null,
        connectingPayload: {
          ...current.connectingPayload,
          sourceNodeId: null,
          sourceHandleId: null,
          sourceNodeType: null
        }
      })),
    resetTransientInteractionState: () =>
      set((current) => ({
        selectedEdgeId: null,
        focusedFieldKey: null,
        openInspectorSectionKey: null,
        nodePickerState: {
          open: false,
          anchorNodeId: null,
          anchorEdgeId: null,
          anchorCanvasPosition: null
        },
        activeContainerPath: [],
        connectingPayload: {
          sourceNodeId: null,
          sourceHandleId: null,
          sourceNodeType: null
        },
        hoveredNodeId: null,
        hoveredEdgeId: null,
        highlightedIssueId: null,
        pendingLocateNodeId: null,
        issuesOpen: false,
        historyOpen: false,
        nodeDetailWidth: current.nodeDetailWidth
      }))
  }));
}
