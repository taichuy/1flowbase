import {
  DocumentAnalysisContext,
  useCurrentDocumentAnalysis,
  type DocumentAnalysisState
} from '../../api/analysis/context';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { Tabs } from 'antd';
import { useMemo } from 'react';

import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { SchemaDockPanel } from '../../../../shared/schema-ui/v1/overlay-shell/SchemaDockPanel';
import { createAgentFlowNodeSchemaAdapter } from '../../schema/node-schema-adapter';
import { resolveAgentFlowNodeSchema } from '../../schema/node-schema-registry';
import { useNodeInteractions } from '../../hooks/interactions/use-node-interactions';
import type { AgentFlowEnvironmentVariable } from '../../lib/variables/application-environment-variables';
import type { AgentFlowIssue } from '../../lib/validate-document';
import { useAgentFlowEditorStore } from '../../store/editor/provider';
import { NodeDetailHeader } from './NodeDetailHeader';
import { NodeConfigTab } from './tabs/NodeConfigTab';
import { NodeLastRunTab } from './tabs/NodeLastRunTab';
import { i18nText } from '../../../../shared/i18n/text';

const nodeDetailShellSchema = {
  schemaVersion: '1.0.0',
  shellType: 'dock_panel',
  title: i18nText('agentFlow', 'auto.node_details')
} as const;

const EMPTY_ENVIRONMENT_VARIABLES: AgentFlowEnvironmentVariable[] = [];
const EMPTY_ISSUES: AgentFlowIssue[] = [];

export function NodeDetailPanel({
  onClose,
  documentAnalysis,
  onDebugNode,
  onRunNode,
  applicationId,
  activeRunId,
  interactionLocked = false,
  debugLoading = false,
  environmentVariables = EMPTY_ENVIRONMENT_VARIABLES,
  issues = EMPTY_ISSUES,
  onResolveRunScope,
  previewActionsDisabled = false,
  runLoading = false,
  workflowTriggerContext = null,
  activeTab,
  onTabChange
}: {
  onClose: () => void;
  documentAnalysis?: DocumentAnalysisState;
  onDebugNode?: (() => void) | undefined;
  onRunNode?: (() => void) | undefined;
  applicationId?: string;
  activeRunId?: string | null;
  interactionLocked?: boolean;
  debugLoading?: boolean;
  environmentVariables?: AgentFlowEnvironmentVariable[];
  issues?: AgentFlowIssue[];
  onResolveRunScope?: ((runId: string | null) => void) | undefined;
  previewActionsDisabled?: boolean;
  runLoading?: boolean;
  workflowTriggerContext?: unknown;
  activeTab: 'config' | 'lastRun';
  onTabChange: (tab: 'config' | 'lastRun') => void;
}) {
  const contextAnalysis = useCurrentDocumentAnalysis();
  const analysisState = documentAnalysis ?? contextAnalysis;
  const { analysis, status: analysisStatus, isRefreshing } = analysisState;
  const isInitialAnalysisPending =
    analysisStatus === 'pending' && !isRefreshing;
  const can = useConsoleOperationAccess();
  const readOnly = interactionLocked || !can('save_draft');
  const document = useAgentFlowEditorStore((state) => state.workingDocument);
  const selectedNodeId = useAgentFlowEditorStore(
    (state) => state.selectedNodeId
  );
  const setWorkingDocument = useAgentFlowEditorStore(
    (state) => state.setWorkingDocument
  );
  const messages = useAgentFlowEditorStore((state) => state.messages);
  const { openNodePicker } = useNodeInteractions();
  const runtime = useMemo(() => {
    if (!selectedNodeId) {
      return { selectedNodeId: null, schema: null, adapter: null };
    }

    const selectedNode = document.graph.nodes.find(
      (node) => node.id === selectedNodeId
    );

    if (!selectedNode) {
      return { selectedNodeId: null, schema: null, adapter: null };
    }

    const schema = resolveAgentFlowNodeSchema(selectedNode.type);
    const adapter = createAgentFlowNodeSchemaAdapter({
      document,
      analysis,
      nodeId: selectedNodeId,
      environmentVariables,
      issues,
      messages,
      workflowTriggerContext,
      setWorkingDocument: readOnly ? () => {} : setWorkingDocument,
      dispatch(actionKey, payload) {
        if (readOnly) return;
        if (actionKey === 'openNodePicker') {
          openNodePicker(
            (payload as { nodeId?: string } | undefined)?.nodeId ??
              selectedNodeId
          );
        }
      }
    });

    return {
      selectedNodeId,
      schema,
      adapter
    };
  }, [
    analysis,
    readOnly,
    document,
    environmentVariables,
    issues,
    messages,
    openNodePicker,
    selectedNodeId,
    setWorkingDocument,
    workflowTriggerContext
  ]);

  if (!runtime.selectedNodeId || !runtime.schema || !runtime.adapter) {
    return null;
  }

  return (
    <SchemaDockPanel
      bodyClassName="agent-flow-node-detail__body"
      className="agent-flow-node-detail"
      headerless
      schema={nodeDetailShellSchema}
    >
      <div
        className="agent-flow-node-detail__body"
        data-testid="node-detail-body"
      >
        <NodeDetailHeader
          readOnly={readOnly}
          adapter={runtime.adapter}
          debugLoading={debugLoading}
          onClose={onClose}
          onDebugNode={onDebugNode}
          onRunNode={onRunNode}
          previewActionsDisabled={previewActionsDisabled}
          runLoading={runLoading}
          schema={runtime.schema}
        />
        {analysisStatus === 'error' ? (
          <output aria-live="polite" style={{ display: 'block' }}>
            {i18nText('agentFlow', 'analysis.unavailable')}
          </output>
        ) : null}
        <Tabs
          animated={false}
          tabBarGutter={20}
          activeKey={interactionLocked ? 'lastRun' : activeTab}
          onChange={(key) => onTabChange(key as 'config' | 'lastRun')}
          items={[
            {
              key: 'config',
              label: i18nText('agentFlow', 'auto.settings'),
              disabled: interactionLocked,
              children: !interactionLocked ? (
                <div
                  aria-busy={isInitialAnalysisPending}
                  className="agent-flow-node-detail__config-region"
                >
                  <DocumentAnalysisContext.Provider value={analysisState}>
                    <NodeConfigTab
                      readOnly={readOnly}
                      adapter={runtime.adapter}
                      schema={runtime.schema}
                    />
                  </DocumentAnalysisContext.Provider>
                  {activeTab === 'config' && isInitialAnalysisPending ? (
                    <LoadingState
                      compact
                      className="loading-state--panel agent-flow-node-detail__analysis-mask"
                    />
                  ) : null}
                </div>
              ) : null
            },
            {
              key: 'lastRun',
              label:
                activeRunId || interactionLocked
                  ? i18nText('agentFlow', 'auto.current_run')
                  : i18nText('agentFlow', 'auto.last_run'),
              forceRender: true,
              children: (
                <NodeLastRunTab
                  activeRunId={activeRunId}
                  runActive={interactionLocked}
                  adapter={runtime.adapter}
                  applicationId={applicationId}
                  nodeId={runtime.selectedNodeId}
                  onResolveRunScope={onResolveRunScope}
                  schema={runtime.schema}
                />
              )
            }
          ]}
        />
      </div>
    </SchemaDockPanel>
  );
}
