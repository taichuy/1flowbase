import { useNodeVariableCatalog } from '../../agent-flow/api/analysis/use-node-variable-catalog';
import { analysisIssues } from '../../agent-flow/api/analysis/presentation';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import type { FlowAuthoringDocument } from '@1flowbase/flow-schema';
import { App, Typography } from 'antd';
import {
  useEffect,
  lazy,
  useMemo,
  useRef,
  Suspense,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent
} from 'react';

import type {
  ConsoleApplicationEnvironmentVariable,
  ConsoleApplicationNodeCatalog,
  SaveConsoleApplicationDraftInput,
  ConsoleApplicationOrchestrationState
} from '@1flowbase/api-client';

import '../register';

import { useConsoleOperationAccess } from '../../../state/console-operation-access';
import { useAuthStore } from '../../../state/auth-store';
import { LoadingState } from '../../../shared/ui/loading-state/LoadingState';
import { i18nText } from '../../../shared/i18n/text';
import {
  applicationDetailQueryKey,
  applicationEnvironmentVariablesQueryKey,
  replaceApplicationEnvironmentVariables
} from '../../applications/api/applications';
import {
  type ApplicationApiPublication,
  applicationApiPublicationQueryKey,
  fetchApplicationApiMapping,
  fetchApplicationApiPublication,
  publishApplicationApiVersion,
  unpublishApplicationApiVersion
} from '../../applications/api/public-api';
import {
  orchestrationQueryKey,
  updateVersion
} from '../../agent-flow/api/orchestration';
import { AgentFlowCanvas } from '../../agent-flow/components/editor/AgentFlowCanvas';
import { AgentFlowSideDock } from '../../agent-flow/components/editor/AgentFlowSideDock';
import { startCanvasFrameResize } from '../../agent-flow/components/editor/canvas-frame/resize';
import { useContainerNavigation } from '../../agent-flow/hooks/interactions/use-container-navigation';
import { useDraftSync } from '../../agent-flow/hooks/interactions/use-draft-sync';
import { useEditorShortcuts } from '../../agent-flow/hooks/interactions/use-editor-shortcuts';
import { useNodeDetailActions } from '../../agent-flow/hooks/interactions/use-node-detail-actions';
import {
  clampNodeDetailWidth,
  getNodeDetailLayout
} from '../../agent-flow/lib/detail-panel-width';
import type { AgentFlowEnvironmentVariable } from '../../agent-flow/lib/variables/application-environment-variables';
import { useAgentFlowEditorStore } from '../../agent-flow/store/editor/provider';
import {
  selectAutosaveStatus,
  selectLastSavedDocument,
  selectUserProtectionLimit,
  selectVersions,
  selectWorkingDocument
} from '../../agent-flow/store/editor/selectors';
import {
  countIssuesByNodeId,
  getDocumentWithLatestViewport
} from '../../agent-flow/components/editor/canvas-frame/document';
import { buildNodePickerOptions } from '../../flow-editor/authoring/plugin-node-picker';
import type { WorkflowTriggerContext } from '../lib/trigger-context';
import { WorkflowOverlay } from './WorkflowOverlay';
import { WorkflowTestRunPanel } from './WorkflowTestRunPanel';
import { useWorkflowTestRun } from '../hooks/use-workflow-test-run';
import { applicationRunNodeLastRunQueryKey } from '../../agent-flow/api/runtime';

const ENVIRONMENT_DOCK_WIDTH = 520;
const HISTORY_DOCK_WIDTH = 460;

const ApplicationEnvironmentVariablesPanel = lazy(() =>
  import('../../agent-flow/components/editor/ApplicationEnvironmentVariablesPanel').then(
    (module) => ({ default: module.ApplicationEnvironmentVariablesPanel })
  )
);
const NodeDetailPanel = lazy(() =>
  import('../../agent-flow/components/detail/NodeDetailPanel').then(
    (module) => ({ default: module.NodeDetailPanel })
  )
);
const VersionHistoryPanel = lazy(() =>
  import('../../agent-flow/components/history/VersionHistoryPanel').then(
    (module) => ({ default: module.VersionHistoryPanel })
  )
);
const IssuesDrawer = lazy(() =>
  import('../../agent-flow/components/issues/IssuesDrawer').then((module) => ({
    default: module.IssuesDrawer
  }))
);

interface WorkflowCanvasFrameProps {
  applicationId: string;
  applicationName: string;
  initialEnvironmentVariables: ConsoleApplicationEnvironmentVariable[];
  nodeCatalog: ConsoleApplicationNodeCatalog;
  triggerContext: WorkflowTriggerContext;
  saveDraftOverride?: (
    input: SaveConsoleApplicationDraftInput
  ) => Promise<ConsoleApplicationOrchestrationState>;
  restoreVersionOverride?: (
    versionId: string
  ) => Promise<ConsoleApplicationOrchestrationState>;
}

function useWorkflowCanvasController({
  applicationId,
  applicationName,
  initialEnvironmentVariables,
  nodeCatalog,
  triggerContext,
  saveDraftOverride,
  restoreVersionOverride
}: WorkflowCanvasFrameProps) {
  const { message, modal } = App.useApp();
  const queryClient = useQueryClient();
  const can = useConsoleOperationAccess();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const workingDocument = useAgentFlowEditorStore(selectWorkingDocument);
  const clearRunEntryTransientState = useAgentFlowEditorStore(
    (state) => state.clearRunEntryTransientState
  );
  const testRun = useWorkflowTestRun(
    applicationId,
    workingDocument,
    clearRunEntryTransientState
  );
  const lastSavedDocument = useAgentFlowEditorStore(selectLastSavedDocument);
  const autosaveStatus = useAgentFlowEditorStore(selectAutosaveStatus);
  const versions = useAgentFlowEditorStore(selectVersions);
  const userProtectionLimit = useAgentFlowEditorStore(
    selectUserProtectionLimit
  );
  const autosaveIntervalMs = useAgentFlowEditorStore(
    (state) => state.autosaveIntervalMs
  );
  const selectedNodeId = useAgentFlowEditorStore(
    (state) => state.selectedNodeId
  );
  const issuesOpen = useAgentFlowEditorStore((state) => state.issuesOpen);
  const historyOpen = useAgentFlowEditorStore((state) => state.historyOpen);
  const isRestoringVersion = useAgentFlowEditorStore(
    (state) => state.isRestoringVersion
  );
  const nodeDetailWidth = useAgentFlowEditorStore(
    (state) => state.nodeDetailWidth
  );
  const setPanelState = useAgentFlowEditorStore((state) => state.setPanelState);
  const syncSavedServerState = useAgentFlowEditorStore(
    (state) => state.syncSavedServerState
  );
  const documentRef = useRef(workingDocument);
  const lastSavedDocumentRef = useRef(lastSavedDocument);
  const viewportSnapshotRef = useRef(workingDocument.editor.viewport);
  const viewportGetterRef = useRef<
    (() => FlowAuthoringDocument['editor']['viewport']) | null
  >(null);
  const stopNodeDetailResizeRef = useRef<(() => void) | null>(null);
  documentRef.current = workingDocument;
  lastSavedDocumentRef.current = lastSavedDocument;

  const [runPanels, setRunPanels] = useState<{
    active: boolean;
    environmentVariablesOpen: boolean;
    dismissedNodeId: string | null;
  }>(() => ({
    active: testRun.active,
    environmentVariablesOpen: false,
    dismissedNodeId: null
  }));
  const enteringRun = testRun.active && !runPanels.active;
  if (runPanels.active !== testRun.active) {
    setRunPanels({
      active: testRun.active,
      environmentVariablesOpen: testRun.active
        ? false
        : runPanels.environmentVariablesOpen,
      dismissedNodeId: testRun.active ? selectedNodeId : null
    });
  } else if (
    runPanels.dismissedNodeId !== null &&
    runPanels.dismissedNodeId !== selectedNodeId
  ) {
    setRunPanels({ ...runPanels, dismissedNodeId: null });
  }
  const environmentVariablesOpen =
    !testRun.active && runPanels.environmentVariablesOpen;
  // Keep the first active commit independent of any previously selected detail.
  const selectedDetailNodeId =
    enteringRun || runPanels.dismissedNodeId === selectedNodeId
      ? null
      : selectedNodeId;
  function setEnvironmentVariablesOpen(open: boolean) {
    setRunPanels((current) => ({
      ...current,
      environmentVariablesOpen: open
    }));
  }
  const [nodeDetailTabState, setNodeDetailTabState] = useState<{
    runId: string | null;
    selectedNodeId: string | null;
    tab: 'config' | 'lastRun';
  }>(() => ({
    runId: testRun.state.runId,
    selectedNodeId,
    tab: testRun.state.runId && selectedNodeId ? 'lastRun' : 'config'
  }));
  if (
    nodeDetailTabState.runId !== testRun.state.runId ||
    nodeDetailTabState.selectedNodeId !== selectedNodeId
  ) {
    setNodeDetailTabState({
      runId: testRun.state.runId,
      selectedNodeId,
      tab:
        testRun.state.runId && selectedNodeId
          ? 'lastRun'
          : nodeDetailTabState.tab
    });
  }
  const nodeDetailTab = nodeDetailTabState.tab;
  function setNodeDetailTab(tab: 'config' | 'lastRun') {
    setNodeDetailTabState((current) => ({ ...current, tab }));
  }
  const [isResizingNodeDetail, setIsResizingNodeDetail] = useState(false);
  const [environmentVariables, setEnvironmentVariables] = useState<
    AgentFlowEnvironmentVariable[]
  >(initialEnvironmentVariables);
  const environmentVariablesSourceRef = useRef(initialEnvironmentVariables);
  if (environmentVariablesSourceRef.current !== initialEnvironmentVariables) {
    environmentVariablesSourceRef.current = initialEnvironmentVariables;
    setEnvironmentVariables(initialEnvironmentVariables);
  }

  const navigation = useContainerNavigation();
  const detailActions = useNodeDetailActions();
  useEditorShortcuts({ disabled: testRun.active });
  useEffect(() => {
    if (!testRun.active && testRun.state.runId && selectedNodeId) {
      void queryClient.invalidateQueries({
        queryKey: applicationRunNodeLastRunQueryKey(
          applicationId,
          testRun.state.runId,
          selectedNodeId
        )
      });
    }
  }, [
    testRun.active,
    testRun.state.runId,
    selectedNodeId,
    applicationId,
    queryClient
  ]);
  const draftSync = useDraftSync({
    applicationId,
    saveDraftOverride,
    restoreVersionOverride,
    getCurrentDocument: () =>
      getDocumentWithLatestViewport(
        documentRef.current,
        viewportGetterRef.current?.() ?? viewportSnapshotRef.current
      ),
    getLastSavedDocument: () => lastSavedDocumentRef.current
  });
  const analysis = useAgentFlowEditorStore((state) => state.analysis);
  const documentAnalysis = useNodeVariableCatalog(
    applicationId,
    workingDocument,
    lastSavedDocument,
    nodeDetailTab === 'config' && !testRun.active ? selectedNodeId : null,
    analysis
  );
  const issues = useMemo(
    () => analysisIssues(analysis, workingDocument),
    [analysis, workingDocument]
  );
  const issueCountByNodeId = useMemo(
    () => countIssuesByNodeId(issues),
    [issues]
  );
  const issueErrorCount = issues.filter(
    (issue) => issue.level === 'error'
  ).length;
  const nodePickerOptions = useMemo(
    () => buildNodePickerOptions(nodeCatalog.nodes),
    [nodeCatalog.nodes]
  );
  const boundedNodeDetailWidth = clampNodeDetailWidth(nodeDetailWidth, 1200);
  const nodeDetailLayout = getNodeDetailLayout(boundedNodeDetailWidth);

  useEffect(() => {
    const stopNodeDetailResize = stopNodeDetailResizeRef;

    return () => stopNodeDetailResize.current?.();
  }, []);

  useEffect(() => {
    if (selectedNodeId) {
      return;
    }

    stopNodeDetailResizeRef.current?.();
  }, [selectedNodeId]);

  const environmentVariablesMutation = useMutation({
    mutationFn: (variables: AgentFlowEnvironmentVariable[]) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      if (!can('replace_application_environment_variables'))
        throw new Error('permission denied');
      return replaceApplicationEnvironmentVariables(
        applicationId,
        variables,
        csrfToken
      );
    },
    onSuccess(nextVariables) {
      setEnvironmentVariables(nextVariables);
      queryClient.setQueryData(
        applicationEnvironmentVariablesQueryKey(applicationId),
        nextVariables
      );
      message.success(
        i18nText('agentFlow', 'auto.environment_variables_saved')
      );
    },
    onError() {
      message.error(
        i18nText('agentFlow', 'auto.failed_save_environment_variables')
      );
    }
  });
  const versionMetadataMutation = useMutation({
    mutationFn: ({
      versionId,
      input
    }: {
      versionId: string;
      input: Parameters<typeof updateVersion>[2];
    }) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }
      if (!can('update_version')) throw new Error('permission denied');
      return updateVersion(applicationId, versionId, input, csrfToken);
    },
    onSuccess(nextState) {
      syncSavedServerState(nextState);
      queryClient.setQueryData(orchestrationQueryKey(applicationId), nextState);
    }
  });

  const publicationKey = applicationApiPublicationQueryKey(applicationId);
  const canReadPublication = can('get_application_api_publication');
  const publicationQuery = useQuery({
    queryKey: publicationKey,
    queryFn: () => fetchApplicationApiPublication(applicationId),
    enabled: canReadPublication,
    retry: false
  });
  const isPublished =
    publicationQuery.isSuccess && publicationQuery.data?.active;
  const publicationTarget = !isPublished
    ? null
    : triggerContext.triggerType === 'extension' &&
        canReadPublication &&
        can('get_application_api_mapping')
      ? ('api' as const)
      : ('logs' as const);

  function syncPublication(publication: ApplicationApiPublication | null) {
    // The detail key prefixes all queries for this app, including publication.
    // Apply the receipt before revalidation, even if the user has switched apps.
    queryClient.setQueryData(publicationKey, publication);
    void queryClient.invalidateQueries({
      queryKey: applicationDetailQueryKey(applicationId)
    });
  }

  const publishMutation = useMutation({
    mutationFn: async () => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }

      if (!can('publish_application_api')) throw new Error('permission denied');
      const mapping = await fetchApplicationApiMapping(applicationId);
      return publishApplicationApiVersion(applicationId, mapping, csrfToken);
    },
    onSuccess: syncPublication
  });

  function publish() {
    // Per-call feedback belongs to the initiating canvas, not the next one.
    publishMutation.mutate(undefined, {
      onSuccess() {
        message.success(
          i18nText('workflow', 'auto.publish_success', {
            name: applicationName,
            menu: i18nText('workflow', 'auto.more_publish_actions')
          })
        );
      },
      onError() {
        message.error(i18nText('agentFlow', 'auto.publishing_failed'));
      }
    });
  }

  const revertToDraftMutation = useMutation({
    mutationFn: () => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }

      if (!can('unpublish_application_api'))
        throw new Error('permission denied');
      return unpublishApplicationApiVersion(applicationId, csrfToken);
    },
    onSuccess() {
      syncPublication(null);
      message.success(i18nText('applications', 'auto.revert_to_draft_success'));
    },
    onError() {
      message.error(i18nText('applications', 'auto.revert_to_draft_failed'));
    }
  });

  function confirmRevertToDraft() {
    modal.confirm({
      title: i18nText('applications', 'auto.revert_to_draft'),
      content: i18nText('applications', 'auto.revert_to_draft_confirm_content'),
      okText: i18nText('applications', 'auto.revert_to_draft'),
      cancelText: i18nText('applications', 'auto.cancel'),
      onOk: () => revertToDraftMutation.mutateAsync()
    });
  }

  function openHistory() {
    setEnvironmentVariablesOpen(false);
    setPanelState({ historyOpen: true });
  }

  function handleNodeDetailResizeStart(event: ReactMouseEvent<HTMLDivElement>) {
    const startX = event.clientX;
    const startWidth = boundedNodeDetailWidth;

    stopNodeDetailResizeRef.current?.();
    stopNodeDetailResizeRef.current = startCanvasFrameResize(event, {
      cursor: 'col-resize',
      onMove(moveEvent) {
        setPanelState({
          nodeDetailWidth: clampNodeDetailWidth(
            startWidth + startX - moveEvent.clientX,
            1200
          )
        });
      },
      onStart: () => setIsResizingNodeDetail(true),
      onStop() {
        setIsResizingNodeDetail(false);
        stopNodeDetailResizeRef.current = null;
      }
    });
  }

  function handleNodeDetailResizeKeyDown(
    event: ReactKeyboardEvent<HTMLDivElement>
  ) {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') {
      return;
    }

    event.preventDefault();
    const direction = event.key === 'ArrowLeft' ? 1 : -1;
    setPanelState({
      nodeDetailWidth: clampNodeDetailWidth(
        boundedNodeDetailWidth + direction * 24,
        1200
      )
    });
  }
  return {
    testRun,
    can,
    applicationName,
    applicationId,
    autosaveIntervalMs,
    autosaveStatus,
    issueErrorCount,
    documentAnalysis,
    publicationTarget,
    publish,
    publishMutation,
    revertToDraftMutation,
    workingDocument,
    triggerContext,
    setPanelState,
    historyOpen,
    setEnvironmentVariablesOpen,
    openHistory,
    issuesOpen,
    draftSync,
    confirmRevertToDraft,
    navigation,
    issueCountByNodeId,
    nodePickerOptions,
    viewportSnapshotRef,
    viewportGetterRef,
    selectedDetailNodeId,
    nodeDetailLayout,
    isResizingNodeDetail,
    boundedNodeDetailWidth,
    handleNodeDetailResizeKeyDown,
    handleNodeDetailResizeStart,
    nodeDetailTab,
    environmentVariables,
    issues,
    detailActions,
    setNodeDetailTab,
    environmentVariablesOpen,
    environmentVariablesMutation,
    versions,
    userProtectionLimit,
    isRestoringVersion,
    versionMetadataMutation
  };
}

export function WorkflowCanvasFrame(
  props: Parameters<typeof useWorkflowCanvasController>[0]
) {
  const {
    testRun,
    can,
    applicationName,
    applicationId,
    autosaveIntervalMs,
    autosaveStatus,
    issueErrorCount,
    documentAnalysis,
    publicationTarget,
    publish,
    publishMutation,
    revertToDraftMutation,
    workingDocument,
    triggerContext,
    setPanelState,
    historyOpen,
    setEnvironmentVariablesOpen,
    openHistory,
    issuesOpen,
    draftSync,
    confirmRevertToDraft,
    navigation,
    issueCountByNodeId,
    nodePickerOptions,
    viewportSnapshotRef,
    viewportGetterRef,
    selectedDetailNodeId,
    nodeDetailLayout,
    isResizingNodeDetail,
    boundedNodeDetailWidth,
    handleNodeDetailResizeKeyDown,
    handleNodeDetailResizeStart,
    nodeDetailTab,
    environmentVariables,
    issues,
    detailActions,
    setNodeDetailTab,
    environmentVariablesOpen,
    environmentVariablesMutation,
    versions,
    userProtectionLimit,
    isRestoringVersion,
    versionMetadataMutation
  } = useWorkflowCanvasController(props);

  return (
    <section
      aria-label={`${applicationName} workflow editor`}
      className="agent-flow-editor"
      data-application-id={applicationId}
    >
      <WorkflowOverlay
        applicationName={applicationName}
        autosaveLabel={i18nText(
          'agentFlow',
          'auto.automatically_save_seconds',
          { value1: Math.round(autosaveIntervalMs / 1000) }
        )}
        autosaveStatus={autosaveStatus}
        issueErrorCount={issueErrorCount}
        saveDisabled={
          testRun.active || !can('save_draft') || autosaveStatus === 'saving'
        }
        interactionLocked={testRun.active}
        saveLoading={autosaveStatus === 'saving'}
        publicationTarget={publicationTarget}
        applicationId={applicationId}
        publishDisabled={
          testRun.active ||
          !can('publish_application_api') ||
          publishMutation.isPending ||
          issueErrorCount > 0
        }
        publishLoading={publishMutation.isPending}
        revertDisabled={testRun.active || !can('unpublish_application_api')}
        revertLoading={revertToDraftMutation.isPending}
        testRunAction={
          <WorkflowTestRunPanel
            document={workingDocument}
            triggerContext={triggerContext}
            running={testRun.active}
            runState={testRun.state}
            canRun={testRun.canRun}
            onRun={testRun.start}
          />
        }
        onOpenEnvironmentVariables={() => {
          setPanelState({ historyOpen: false });
          setEnvironmentVariablesOpen(true);
        }}
        onOpenHistory={openHistory}
        onOpenIssues={() => setPanelState({ issuesOpen: true })}
        onSaveDraft={() => {
          void draftSync.saveNow();
        }}
        onPublish={publish}
        onRevertToDraft={confirmRevertToDraft}
      />
      <div
        className="agent-flow-editor__body agent-flow-editor__shell"
        data-testid="workflow-editor-body"
      >
        <AgentFlowCanvas
          issueCountByNodeId={issueCountByNodeId}
          interactionLocked={testRun.active}
          nodeRunStatuses={testRun.nodeStatuses}
          workflowTriggerContext={triggerContext}
          nodePickerOptions={nodePickerOptions}
          onViewportSnapshotChange={(viewport) => {
            viewportSnapshotRef.current = viewport;
          }}
          onViewportGetterReady={(getter) => {
            viewportGetterRef.current = getter;
          }}
        />
        {selectedDetailNodeId ? (
          <div
            className="agent-flow-editor__detail-dock"
            data-layout={nodeDetailLayout}
            data-resizing={isResizingNodeDetail ? 'true' : 'false'}
            data-testid="agent-flow-editor-detail-dock"
            style={{ width: `${boundedNodeDetailWidth}px` }}
          >
            <div
              aria-label={i18nText(
                'agentFlow',
                'auto.adjust_node_detail_width'
              )}
              aria-orientation="vertical"
              className="agent-flow-editor__detail-resize-handle"
              onKeyDown={handleNodeDetailResizeKeyDown}
              onMouseDown={handleNodeDetailResizeStart}
              role="separator"
              tabIndex={0}
            />
            <Suspense
              fallback={
                <LoadingState compact className="loading-state--panel" />
              }
            >
              <NodeDetailPanel
                documentAnalysis={documentAnalysis}
                activeTab={nodeDetailTab}
                activeRunId={testRun.state.runId}
                interactionLocked={testRun.active}
                applicationId={applicationId}
                environmentVariables={environmentVariables}
                issues={issues}
                onClose={detailActions.closeDetail}
                onTabChange={setNodeDetailTab}
                workflowTriggerContext={triggerContext}
              />
            </Suspense>
          </div>
        ) : null}
        {environmentVariablesOpen ? (
          <AgentFlowSideDock
            className="agent-flow-editor__variables-dock"
            resizable={false}
            width={ENVIRONMENT_DOCK_WIDTH}
          >
            <Suspense
              fallback={
                <LoadingState compact className="loading-state--panel" />
              }
            >
              <ApplicationEnvironmentVariablesPanel
                loading={environmentVariablesMutation.isPending}
                variables={environmentVariables}
                onClose={() => setEnvironmentVariablesOpen(false)}
                onSave={(variables) =>
                  environmentVariablesMutation.mutate(variables)
                }
              />
            </Suspense>
          </AgentFlowSideDock>
        ) : null}
        {historyOpen ? (
          <AgentFlowSideDock
            className="agent-flow-editor__history-dock"
            resizable={false}
            width={HISTORY_DOCK_WIDTH}
          >
            <Suspense
              fallback={
                <LoadingState compact className="loading-state--panel" />
              }
            >
              <VersionHistoryPanel
                versions={versions}
                userProtectionLimit={userProtectionLimit}
                restoring={isRestoringVersion}
                updatingVersionId={
                  versionMetadataMutation.isPending
                    ? (versionMetadataMutation.variables?.versionId ?? null)
                    : null
                }
                onClose={() => setPanelState({ historyOpen: false })}
                onRestore={draftSync.restoreVersion}
                onUpdate={(versionId, input) =>
                  versionMetadataMutation.mutateAsync({ versionId, input })
                }
              />
            </Suspense>
          </AgentFlowSideDock>
        ) : null}
      </div>
      {issues.some((issue) => issue.scope === 'global') ? (
        <Typography.Text type="danger">
          {i18nText(
            'agentFlow',
            'auto.global_issues_draft_check_issues_panel_first_deal'
          )}
        </Typography.Text>
      ) : null}
      {issuesOpen ? (
        <Suspense fallback={null}>
          <IssuesDrawer
            open
            issues={issues}
            onClose={() => setPanelState({ issuesOpen: false })}
            onSelectIssue={navigation.jumpToIssue}
          />
        </Suspense>
      ) : null}
    </section>
  );
}
