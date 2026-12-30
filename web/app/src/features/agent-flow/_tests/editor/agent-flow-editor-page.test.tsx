import * as access from '../../../../state/console-operation-access';
import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { historicalAnalysisFixture } from '../fixtures/analysis-fixture';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import type { ReactElement, ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';

const schemaRuntimeSpies = vi.hoisted(() => ({
  resolveAgentFlowNodeSchema: vi.fn()
}));

vi.mock('../../schema/node-schema-registry', async () => {
  const actual = await vi.importActual<
    typeof import('../../schema/node-schema-registry')
  >('../../schema/node-schema-registry');

  return {
    ...actual,
    resolveAgentFlowNodeSchema: vi.fn((nodeType) => {
      schemaRuntimeSpies.resolveAgentFlowNodeSchema(nodeType);
      return actual.resolveAgentFlowNodeSchema(nodeType);
    })
  };
});

import * as apiClient from '@1flowbase/api-client';
import type { ConsoleApplicationOrchestrationState, SaveConsoleApplicationDraftInput } from '@1flowbase/api-client';
import * as orchestrationApi from '../../api/orchestration';
import * as nodeContributionsApi from '../../api/application-node-catalog';
import * as runtimeApi from '../../api/runtime';
import * as applicationsApi from '../../../applications/api/applications';
import * as publicApi from '../../../applications/api/public-api';
import { VersionHistoryPanel } from '../../components/history/VersionHistoryPanel';
import { AgentFlowEditorShell } from '../../components/editor/AgentFlowEditorShell';
import { createNodeDocument } from '../../lib/document/node-factory';
import { appI18n } from '../../../../shared/i18n/app-i18n';
import { i18nText } from '../../../../shared/i18n/text';
import { NODE_DETAIL_DEFAULT_WIDTH } from '../../lib/detail-panel-width';
import { AgentFlowEditorPage } from '../../pages/AgentFlowEditorPage';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import { renderReactFlowScene } from '../../../../test/renderers/render-react-flow-scene';
import {
  createApplicationNodeCatalog,
  createPluginCatalogNode
} from '../fixtures/application-node-catalog';

function createValidDocument() {
  const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
  const llmNode = document.graph.nodes.find((node) => node.id === 'node-llm');

  if (!llmNode) {
    throw new Error('expected default LLM node');
  }

  llmNode.config = {
    ...llmNode.config,
    model_provider: {
      provider_code: 'fixture_provider',
      model_id: 'gpt-5.4-mini'
    }
  };

  return document;
}

function createDocumentWithDeletedAnswerReference() {
  const document = createValidDocument();
  const answerNode = document.graph.nodes.find(
    (node) => node.id === 'node-answer'
  );

  if (!answerNode) {
    throw new Error('expected default Answer node');
  }

  answerNode.bindings.answer_template = {
    kind: 'templated_text',
    value: '{{node-llm.text}}\n----\n{{node-llm-1.text}}'
  };

  return document;
}

function createInitialState(
  document = createDefaultAgentFlowDocument({ flowId: 'flow-1' })
) {
  return {
    flow_id: 'flow-1',
    messages: [],
    draft: {
      id: 'draft-1',
      flow_id: 'flow-1',
      updated_at: '2026-04-15T09:00:00Z',
      document
    },
    versions: [],
    analysis: historicalAnalysisFixture(document),
    autosave_interval_seconds: 30,
    user_protection_limit: 10
  };
}

function createIncompatibleVariableAggregatorDocument() {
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
        valueType: 'number',
        candidates: [['node-llm', 'text']]
      }
    ]
  };
  aggregator.outputs = [
    { key: 'group1', title: 'group1', valueType: 'number' }
  ];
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

const readyNodeCatalog = createApplicationNodeCatalog([
  createPluginCatalogNode()
]);

const apiMapping = {
  input: {
    query_target: 'node-start.query',
    model_target: 'node-start.model',
    inputs_target: 'node-start',
    history_target: 'node-start.history',
    attachments_target: 'node-start.files'
  },
  output: {
    answer_selector: 'node-answer.answer',
    usage_selector: null,
    files_selector: null,
    error_selector: null
  }
};

function renderShell(ui: ReactNode) {
  return renderReactFlowScene(ui as ReactElement);
}

async function openLlmDetailDock() {
  fireEvent.click(
    await screen.findByText('LLM', {
      selector: '.agent-flow-node-card__title'
    })
  );

  const dock = await screen.findByTestId('agent-flow-editor-detail-dock');
  await within(dock).findByTestId('node-detail-header', {}, { timeout: 10_000 });
  return dock;
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

beforeEach(() => {
  vi.clearAllMocks();
  schemaRuntimeSpies.resolveAgentFlowNodeSchema.mockClear();
  resetAuthStore();
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-123',
    actor: {
      id: 'user-1',
      account: 'root',
      effective_display_role: 'root',
      current_workspace_id: 'workspace-1'
    },
    me: {
      id: 'user-1',
      account: 'root',
      email: 'root@example.com',
      phone: null,
      nickname: 'Root',
      name: 'Root',
      avatar_url: null,
      introduction: '',
      effective_display_role: 'root',
      policy_fingerprint: 'fixture-policy'
    }
  });
  seedAccessFixture(['application.view.all', 'application.edit.own']);
  vi.spyOn(runtimeApi, 'fetchNodeLastRun').mockResolvedValue(null);
  vi.spyOn(
    applicationsApi,
    'fetchApplicationEnvironmentVariables'
  ).mockResolvedValue([]);
  vi.spyOn(applicationsApi, 'exportApplicationArchive').mockResolvedValue({
    blob: new Blob(['archive'], { type: 'application/zip' }),
    filename: 'agent-flow.zip',
    contentType: 'application/zip'
  });
  vi.spyOn(publicApi, 'fetchApplicationApiMapping').mockResolvedValue(
    apiMapping
  );
  vi.spyOn(publicApi, 'publishApplicationApiVersion').mockResolvedValue({
    id: 'publication-1',
    application_id: 'app-1',
    flow_id: 'flow-1',
    flow_version_id: 'version-1',
    compiled_plan_id: 'plan-1',
    version_sequence: 1,
    active: true,
    api_enabled: true,
    mapping_snapshot: apiMapping,
    operation: null,
    public_url: '/api/agent/v1/runs',
    created_by: 'user-1',
    created_at: '2026-05-20T09:00:00Z'
  });
  vi.spyOn(
    nodeContributionsApi,
    'fetchApplicationNodeCatalog'
  ).mockResolvedValue(createApplicationNodeCatalog([]));
  vi.spyOn(runtimeApi, 'buildNodeDebugPreviewInput').mockReturnValue({
    input_payload: {}
  });
  vi.spyOn(runtimeApi, 'buildFlowDebugRunInput').mockReturnValue({
    input_payload: {
      'node-start': { query: '请总结退款政策' }
    }
  });
  vi.spyOn(runtimeApi, 'startNodeDebugPreview').mockResolvedValue({
    flow_run: {
      id: 'run-1',
      application_id: 'app-1',
      flow_id: 'flow-1',
      draft_id: 'draft-1',
      compiled_plan_id: 'plan-1',
      run_mode: 'debug_node_preview',
      status: 'succeeded',
      target_node_id: 'node-llm',
      input_payload: {},
      output_payload: {},
      error_payload: null,
      created_by: 'user-1',
      started_at: '2026-04-17T09:00:00Z',
      finished_at: '2026-04-17T09:00:01Z',
      created_at: '2026-04-17T09:00:00Z'
    },
    node_run: {
      id: 'node-run-1',
      flow_run_id: 'run-1',
      node_id: 'node-llm',
      node_type: 'llm',
      node_alias: 'LLM',
      status: 'succeeded',
      input_payload: {},
      output_payload: {},
      error_payload: null,
      metrics_payload: {
        output_contract_count: 1
      },
      started_at: '2026-04-17T09:00:00Z',
      finished_at: '2026-04-17T09:00:01Z'
    },
    checkpoints: [],
    events: []
  });
  vi.spyOn(runtimeApi, 'startFlowDebugRun').mockResolvedValue({
    flow_run: {
      id: 'flow-run-1',
      application_id: 'app-1',
      flow_id: 'flow-1',
      draft_id: 'draft-1',
      compiled_plan_id: 'plan-1',
      run_mode: 'debug_flow_run',
      status: 'waiting_human',
      target_node_id: null,
      input_payload: {
        'node-start': { query: '请总结退款政策' }
      },
      output_payload: {},
      error_payload: null,
      created_by: 'user-1',
      started_at: '2026-04-17T09:00:00Z',
      finished_at: null,
      created_at: '2026-04-17T09:00:00Z'
    },
    node_runs: [],
    checkpoints: [
      {
        id: 'checkpoint-1',
        flow_run_id: 'flow-run-1',
        node_run_id: null,
        status: 'waiting_human',
        reason: '等待人工输入',
        locator_payload: { node_id: 'node-human' },
        variable_snapshot: {},
        external_ref_payload: { prompt: '请人工审核' },
        created_at: '2026-04-17T09:00:00Z'
      }
    ],
    callback_tasks: [],
    events: []
  });
});

describe('AgentFlowEditorShell', () => {
  test('renders node cards through node schema card blocks and keeps debug overlay actions', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    expect(
      await screen.findByText('Start', {
        selector: '.agent-flow-node-card__title'
      })
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '历史版本' })
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '预览' })).toBeInTheDocument();
  }, 20_000);

  test('renders the default three nodes and overlay controls', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    expect(
      await screen.findByText('Start', {
        selector: '.agent-flow-node-card__title'
      })
    ).toBeInTheDocument();
    expect(
      screen.getByText('LLM', { selector: '.agent-flow-node-card__title' })
    ).toBeInTheDocument();
    expect(screen.getByText('模型供应商未选择')).toBeInTheDocument();
    expect(
      screen.getByText('Answer', { selector: '.agent-flow-node-card__title' })
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '保存' })).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '历史版本' })
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '预览' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '发布' })).toBeInTheDocument();
    expect(
      within(screen.getByRole('region', { name: 'Agent Flow 操作栏' }))
        .getAllByRole('button')
        .map(
          (button) => button.getAttribute('aria-label') ?? button.textContent
        )
    ).toEqual([
      '预览',
      '问题',
      '导出应用',
      '系统变量',
      '环境变量',
      '会话变量',
      '保存',
      '发布',
      '历史版本'
    ]);
  }, 20_000);

  test('exports an AgentFlow template from the editor toolbar', async () => {
    const createObjectUrl = vi.fn(() => 'blob:template');
    const revokeObjectUrl = vi.fn();
    const clickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => undefined);

    class ExportURL extends URL {
      static createObjectURL = createObjectUrl;
      static revokeObjectURL = revokeObjectUrl;
    }
    vi.stubGlobal('URL', ExportURL);

    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: '导出应用' }));

    await waitFor(() => {
      expect(applicationsApi.exportApplicationArchive).toHaveBeenCalledWith([
        'app-1'
      ]);
    });
    expect(createObjectUrl).toHaveBeenCalled();
    expect(clickSpy).toHaveBeenCalled();
    expect(revokeObjectUrl).toHaveBeenCalledWith('blob:template');
  }, 20_000);

  test('publishes the current application API from the canvas overlay', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState(createValidDocument())}
      />
    );

    const publishButton = await screen.findByRole('button', { name: '发布' });
    await waitFor(() => expect(publishButton).toBeEnabled());
    fireEvent.click(publishButton);

    await waitFor(() => {
      expect(publicApi.publishApplicationApiVersion).toHaveBeenCalledWith(
        'app-1',
        apiMapping,
        'csrf-123'
      );
    });
    expect(publicApi.fetchApplicationApiMapping).toHaveBeenCalledWith('app-1');
  }, 20_000);

  test('blocks publish and badges issues when a binding references a deleted node', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState(
          createDocumentWithDeletedAnswerReference()
        )}
      />
    );

    const toolbar = await screen.findByRole('region', {
      name: 'Agent Flow 操作栏'
    });
    const publishButton = within(toolbar).getByRole('button', {
      name: '发布'
    });

    await waitFor(() => {
      expect(within(toolbar).getByText('1')).toBeInTheDocument();
      expect(publishButton).toBeDisabled();
    });

    fireEvent.click(within(toolbar).getByRole('button', { name: '问题' }));

    const drawer = await screen.findByRole('dialog', { name: '问题' });
    expect(
      within(drawer).getByRole('separator', { name: '调整问题抽屉宽度' })
    ).toBeInTheDocument();
    expect(
      within(drawer).getByRole('button', { name: '绑定引用节点不存在' })
    ).toBeInTheDocument();
    const originalLanguage = appI18n.language;
    try {
      await act(() => appI18n.changeLanguage('en_US').then(() => {}));
      expect(drawer).toHaveAccessibleName('Issues');
      expect(within(toolbar).getByRole('button', { name: 'Issues' })).toBeVisible();
    } finally {
      await act(() => appI18n.changeLanguage(originalLanguage).then(() => {}));
    }
    expect(publicApi.publishApplicationApiVersion).not.toHaveBeenCalled();
  }, 20_000);

  test('opens readonly system variables from the canvas overlay', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: '系统变量' }));

    const panel = screen.getByRole('region', { name: '系统变量' });

    expect(panel).toBeInTheDocument();
    expect(
      screen.getByTestId('agent-flow-editor-variables-dock')
    ).toBeInTheDocument();
    expect(
      screen.getByRole('separator', { name: '调整系统变量宽度' })
    ).toBeInTheDocument();
    expect(within(panel).getByText('sys.conversation_id')).toBeInTheDocument();
    expect(within(panel).getByText('sys.workflow_run_id')).toBeInTheDocument();
    expect(
      within(panel).getByText(/可被画布内任意节点引用/)
    ).toBeInTheDocument();
  }, 20_000);

  test('opens application environment variables from the canvas overlay', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialEnvironmentVariables={[
          {
            name: 'ApiBaseUrl',
            value_type: 'string',
            value: 'https://api.example.com',
            description: '当前应用 API 地址',
            updated_at: '2026-05-09T09:30:00Z'
          }
        ]}
        initialState={createInitialState()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: '环境变量' }));

    const panel = screen.getByRole('region', { name: '环境变量' });

    expect(panel).toBeInTheDocument();
    expect(
      screen.getByTestId('agent-flow-editor-variables-dock')
    ).toBeInTheDocument();
    expect(
      screen.getByRole('separator', { name: '调整环境变量宽度' })
    ).toBeInTheDocument();
    expect(within(panel).getByText('env.ApiBaseUrl')).toBeInTheDocument();
    expect(
      within(panel).getByText('https://api.example.com')
    ).toBeInTheDocument();
  }, 20_000);

  test('opens history versions in the shared canvas dock shell', async () => {
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={{
          ...createInitialState(),
          versions: [
            {
              id: 'version-1',
              sequence: 1,
              trigger: 'autosave',
              change_kind: 'logical',
              summary: '初始化默认草稿',
              summary_is_custom: false,
              is_user_protected: false,
              is_current_publication: false,
              created_at: '2026-04-15T09:00:00Z'
            }
          ]
        }}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: '历史版本' }));

    const dock = screen.getByTestId('agent-flow-editor-history-dock');
    const panel = await within(dock).findByLabelText('历史版本');

    expect(panel).toBeInTheDocument();
    expect(
      within(dock).getByRole('separator', { name: '调整历史版本宽度' })
    ).toBeInTheDocument();
    expect(within(panel).getByText('版本 1')).toBeInTheDocument();
    expect(within(panel).getByText(/2026-04-15 09:00:00/)).toBeInTheDocument();
  }, 20_000);

  test('resizes the docked environment variables panel by dragging its left handle', async () => {
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(
      () =>
        ({
          x: 0,
          y: 0,
          width: 1280,
          height: 720,
          top: 0,
          right: 1280,
          bottom: 720,
          left: 0,
          toJSON: () => ({})
        }) as DOMRect
    );

    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: '环境变量' }));

    const variablesDock = screen.getByTestId(
      'agent-flow-editor-variables-dock'
    );

    expect(variablesDock).toHaveStyle('width: 520px');

    fireEvent.mouseDown(
      screen.getByRole('separator', { name: '调整环境变量宽度' }),
      { clientX: 760 }
    );
    fireEvent.mouseMove(window, { clientX: 700 });
    fireEvent.mouseUp(window);

    expect(variablesDock).toHaveStyle('width: 580px');
  }, 20_000);

  test('opens preview from overlay action and starts the run from composer', async ({ onTestFinished }) => {
    const grant = vi.spyOn(access, 'useConsoleOperationAccess')
      .mockReturnValue((code) => code !== 'start_flow_debug_run_stream');
    onTestFinished(() => { grant.mockRestore(); });
    const initialState = createInitialState();

    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={initialState}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: '预览' }));

    expect(runtimeApi.startFlowDebugRun).not.toHaveBeenCalled();
    expect(
      await screen.findByRole('complementary', { name: '预览' }, { timeout: 10_000 })
    ).toBeInTheDocument();

    fireEvent.change(await screen.findByPlaceholderText('和 Bot 聊天'), {
      target: { value: '请总结退款政策' }
    });
    fireEvent.click(screen.getByRole('button', { name: '发送调试消息' }));

    await waitFor(() => {
      expect(runtimeApi.startFlowDebugRun).toHaveBeenCalledWith(
        'app-1',
        expect.objectContaining({
          document: initialState.draft.document,
          input_payload: { 'node-start': { query: '请总结退款政策' } },
          debug_session_id: expect.stringMatching(/^app-1:draft-1:/)
        }),
        'csrf-123'
      );
    });
  }, 20_000);

  test('uses saved diagnostics and never requests analysis when selecting or editing nodes', async () => {
    const analyze = vi.spyOn(apiClient, 'analyzeConsoleApplicationDocument');
    const initialState = {
      ...createInitialState(),
      analysis: { diagnostics: [], node_outputs: [], variable_catalogs: [] }
    };
    const saveDraftOverride = vi.fn(async (input: SaveConsoleApplicationDraftInput): Promise<ConsoleApplicationOrchestrationState> => {
      const saved = createInitialState(input.document);
      return {
        ...saved,
        analysis: {
          ...saved.analysis,
          diagnostics: [{
            code: 'saved_diagnostic', level: 'error', node_id: 'node-llm',
            field_path: '', selector: null, message: 'Saved diagnostic'
          }]
        }
      };
    });
    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={initialState}
        saveDraftOverride={saveDraftOverride}
      />
    );
    await openLlmDetailDock();
    fireEvent.change(screen.getByLabelText('节点别名'), {
      target: { value: 'Updated' }
    });
    await act(async () => {
      await new Promise((resolve) => window.setTimeout(resolve, 350));
    });
    expect(analyze).not.toHaveBeenCalled();
    expect(saveDraftOverride).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    await waitFor(() => expect(screen.getByRole('button', { name: '发布' })).toBeDisabled());
    fireEvent.click(screen.getByRole('button', { name: '问题' }));
    expect(await screen.findByText('Saved diagnostic')).toBeInTheDocument();
    expect(saveDraftOverride).toHaveBeenCalledOnce();
    expect(analyze).not.toHaveBeenCalled();
  }, 20_000);

  test('saves alias changes from the header editor', async () => {
    const initialState = createInitialState();
    const saveDraftOverride = vi.fn(async (input) => ({
      ...initialState,
      draft: {
        ...initialState.draft,
        id: 'draft-2',
        updated_at: '2026-04-15T09:10:00Z',
        document: input.document
      }
    }));

    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={initialState}
        saveDraftOverride={saveDraftOverride}
      />
    );

    await openLlmDetailDock();
    const header = await screen.findByTestId('node-detail-header');

    fireEvent.change(within(header).getByLabelText('节点别名'), {
      target: { value: 'Support LLM' }
    });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(saveDraftOverride).toHaveBeenCalledWith(
        expect.objectContaining({
          change_kind: 'logical',
          summary: '更新节点配置',
          document: expect.objectContaining({
            graph: expect.objectContaining({
              nodes: expect.arrayContaining([
                expect.objectContaining({
                  id: 'node-llm',
                  alias: 'Support LLM'
                })
              ])
            })
          })
        })
      );
    });
  }, 20_000);

  test('saves a semantically incomplete Variable Aggregator draft through the editor toolbar', async () => {
    const document = createIncompatibleVariableAggregatorDocument();
    const saveDraftOverride = vi.fn(async (input) =>
      createInitialState(input.document)
    );

    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState(document)}
        saveDraftOverride={saveDraftOverride}
      />
    );

    const saveButton = screen.getByRole('button', { name: i18nText('agentFlow', 'auto.save') });
    expect(saveButton).toBeEnabled();
    fireEvent.click(saveButton);
    await waitFor(() => expect(saveDraftOverride).toHaveBeenCalledWith(expect.objectContaining({ document })));

  });

  test('opens the selected issue target and focuses the node field', async () => {
    // Run the real analysis debounce deterministically before searching for
    // the issue; keep the mock backend analysis and focus assertions intact.
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    try {
        renderShell(
          <AgentFlowEditorShell
            applicationId="app-1"
            applicationName="Support Agent"
            initialState={{
              ...createInitialState(),
              versions: [
                {
                  id: 'version-1',
                  sequence: 1,
                  trigger: 'autosave',
                  change_kind: 'logical',
                  summary: '初始化默认草稿',
                  summary_is_custom: false,
                  is_user_protected: false,
                  is_current_publication: false,
                  created_at: '2026-04-15T09:00:00Z'
                }
              ]
            }}
            saveDraftOverride={vi.fn().mockResolvedValue(createInitialState())}
          />
        );
      await act(async () => {
        await vi.advanceTimersByTimeAsync(300);
      });
    } finally {
      vi.useRealTimers();
    }

    fireEvent.click(screen.getByRole('button', { name: '问题' }));
    fireEvent.click(
      await screen.findByRole('button', { name: 'LLM 缺少模型供应商' })
    );

    await waitFor(() => {
      expect(screen.getByLabelText('模型')).toHaveFocus();
    });
  }, 20_000);

  test('restores a history version into the current draft', async () => {
    const versions = [
      {
        id: 'version-1',
        sequence: 1,
        trigger: 'autosave' as const,
        change_kind: 'logical' as const,
        summary: '初始化默认草稿',
        summary_is_custom: false,
        is_user_protected: false,
        is_current_publication: false,
        created_at: '2026-04-15T09:00:00Z'
      }
    ];
    const restoreVersion = vi.fn().mockResolvedValue({
      flow_id: 'flow-1',
      messages: [],
      draft: {
        id: 'draft-2',
        flow_id: 'flow-1',
        updated_at: '2026-04-15T09:15:00Z',
        document: createDefaultAgentFlowDocument({ flowId: 'flow-1' })
      },
      versions,
      analysis: { diagnostics: [], node_outputs: [], variable_catalogs: [] },
      autosave_interval_seconds: 30,
      user_protection_limit: 10
    });

    render(
      <VersionHistoryPanel
        onClose={vi.fn()}
        versions={versions}
        userProtectionLimit={10}
        restoring={false}
        onRestore={restoreVersion}
        onUpdate={vi.fn()}
      />
    );

    expect(screen.getByText('版本 1')).toBeInTheDocument();
    expect(screen.queryByText(/初始化默认草稿/)).not.toBeInTheDocument();
    expect(screen.getByText(/2026-04-15 09:00:00/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '恢复版本 1' }));

    expect(restoreVersion).toHaveBeenCalledWith('version-1');
  });

  test('edits and protects history versions', async () => {
    const versions = [
      {
        id: 'version-1',
        sequence: 1,
        trigger: 'autosave' as const,
        change_kind: 'logical' as const,
        summary: '初始化默认草稿',
        summary_is_custom: false,
        is_user_protected: false,
        is_current_publication: false,
        created_at: '2026-04-15T09:00:00Z'
      }
    ];
    const updateVersion = vi.fn().mockResolvedValue(undefined);

    render(
      <VersionHistoryPanel
        onClose={vi.fn()}
        versions={versions}
        userProtectionLimit={10}
        restoring={false}
        onRestore={vi.fn()}
        onUpdate={updateVersion}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: '编辑标题 版本 1' }));
    fireEvent.change(screen.getByLabelText('版本标题'), {
      target: { value: '上线前稳定版本' }
    });
    fireEvent.click(screen.getByRole('button', { name: '保存版本标题' }));

    await waitFor(() => {
      expect(updateVersion).toHaveBeenCalledWith('version-1', {
        summary: '上线前稳定版本',
        summary_is_custom: true
      });
    });

    fireEvent.click(screen.getByRole('button', { name: '置顶保护 版本 1' }));

    expect(updateVersion).toHaveBeenLastCalledWith('version-1', {
      is_user_protected: true
    });
  });

  test('distinguishes the current publication from user protection', () => {
    render(
      <VersionHistoryPanel
        onClose={vi.fn()}
        userProtectionLimit={10}
        versions={[
          {
            id: 'version-live',
            sequence: 8,
            trigger: 'autosave',
            change_kind: 'logical',
            summary: 'Published workflow',
            summary_is_custom: false,
            is_user_protected: false,
            is_current_publication: true,
            created_at: '2026-07-10T09:00:00Z'
          }
        ]}
        restoring={false}
        onRestore={vi.fn()}
        onUpdate={vi.fn()}
      />
    );

    expect(screen.getByText('线上版本')).toBeInTheDocument();
    expect(screen.queryByText('已保护')).not.toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '置顶保护 版本 8' })
    ).toBeInTheDocument();
  });

  test('disables new user protection after the backend limit is reached', () => {
    const protectedVersions = Array.from({ length: 10 }, (_, index) => ({
      id: `protected-${index}`,
      sequence: index + 1,
      trigger: 'autosave' as const,
      change_kind: 'logical' as const,
      summary: `Protected ${index + 1}`,
      summary_is_custom: false,
      is_user_protected: true,
      is_current_publication: false,
      created_at: '2026-07-10T09:00:00Z'
    }));

    render(
      <VersionHistoryPanel
        onClose={vi.fn()}
        userProtectionLimit={10}
        versions={[
          ...protectedVersions,
          {
            id: 'unprotected',
            sequence: 11,
            trigger: 'autosave',
            change_kind: 'logical',
            summary: 'Unprotected',
            summary_is_custom: false,
            is_user_protected: false,
            is_current_publication: false,
            created_at: '2026-07-10T09:01:00Z'
          }
        ]}
        restoring={false}
        onRestore={vi.fn()}
        onUpdate={vi.fn()}
      />
    );

    expect(screen.getByText('用户保护 10/10')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '置顶保护 版本 11' })
    ).toBeDisabled();
    expect(
      screen.getByRole('button', { name: '取消置顶保护 版本 1' })
    ).toBeEnabled();
  });

  test('AC-001 keeps the thinking loading state while orchestration data loads', () => {
    vi.spyOn(
      orchestrationApi,
      'fetchOrchestrationState'
    ).mockImplementationOnce(() => new Promise(() => undefined));

    renderShell(
      <AgentFlowEditorPage
        applicationId="app-1"
        applicationName="Support Agent"
      />
    );

    expect(screen.getByRole('status', { name: 'thinking' })).toHaveClass(
      'loading-state--compact'
    );
    expect(screen.queryByText('正在加载编排')).not.toBeInTheDocument();
  });

  test('renders editor chrome on small screens', async () => {
    vi.spyOn(orchestrationApi, 'fetchOrchestrationState').mockResolvedValueOnce(
      createInitialState()
    );
    vi.mocked(
      nodeContributionsApi.fetchApplicationNodeCatalog
    ).mockResolvedValueOnce(readyNodeCatalog);

    renderShell(
      <AgentFlowEditorPage
        applicationId="app-1"
        applicationName="Support Agent"
      />
    );

    expect(
      await screen.findByRole('button', { name: '历史版本' })
    ).toBeInTheDocument();
    expect(screen.queryByText('请使用桌面端编辑')).not.toBeInTheDocument();
    expect(
      nodeContributionsApi.fetchApplicationNodeCatalog
    ).toHaveBeenCalledWith('app-1');
  });

  test('renders provider-backed editor chrome on desktop', async () => {
    vi.spyOn(orchestrationApi, 'fetchOrchestrationState').mockResolvedValueOnce(
      createInitialState()
    );
    vi.mocked(
      nodeContributionsApi.fetchApplicationNodeCatalog
    ).mockResolvedValueOnce(readyNodeCatalog);

    renderShell(
      <AgentFlowEditorPage
        applicationId="app-1"
        applicationName="Support Agent"
      />
    );

    expect(
      await screen.findByRole('button', { name: '历史版本' })
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '问题' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '在 LLM 后新增节点' }));
    fireEvent.click(await screen.findByRole('tab', { name: '扩展' }));
    expect(
      await screen.findByRole('menuitem', { name: /OpenAI Prompt/i })
    ).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole('tab', { name: '扩展' }), { key: 'Escape' });
    await waitFor(() =>
      expect(screen.queryByRole('menuitem', { name: /OpenAI Prompt/i })).not.toBeInTheDocument()
    );
    expect(screen.getByRole('button', { name: '在 LLM 后新增节点' })).toHaveAttribute(
      'aria-expanded',
      'false'
    );
    expect(screen.queryByText('请使用桌面端编辑')).not.toBeInTheDocument();
    expect(
      nodeContributionsApi.fetchApplicationNodeCatalog
    ).toHaveBeenCalledWith('app-1');
  }, 20_000);

  test('renders node detail inside a docked overlay panel on orchestration page', async () => {
    vi.spyOn(orchestrationApi, 'fetchOrchestrationState').mockResolvedValueOnce(
      createInitialState()
    );

    renderShell(
      <AgentFlowEditorPage
        applicationId="app-1"
        applicationName="Support Agent"
      />
    );

    const detailDock = await openLlmDetailDock();

    expect(detailDock).toBeInTheDocument();
    expect(within(detailDock).getByLabelText('节点详情')).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: /设置|配置/ })).toBeInTheDocument();
  }, 20_000);

  test('keeps last-run content inside the same docked detail panel dock', async () => {
    vi.spyOn(orchestrationApi, 'fetchOrchestrationState').mockResolvedValueOnce(
      createInitialState()
    );

    renderShell(
      <AgentFlowEditorPage
        applicationId="app-1"
        applicationName="Support Agent"
      />
    );

    const detailDock = await openLlmDetailDock();

    fireEvent.click(screen.getByRole('tab', { name: '上次运行' }));

    expect(
      await screen.findByText('当前节点还没有运行记录')
    ).toBeInTheDocument();
    expect(detailDock).toBeInTheDocument();
    expect(within(detailDock).getByLabelText('节点详情')).toBeInTheDocument();
    expect(screen.queryByText('请使用桌面端编辑')).not.toBeInTheDocument();
  }, 20_000);

  test('hides config content after switching to the last-run tab', async () => {
    vi.spyOn(orchestrationApi, 'fetchOrchestrationState').mockResolvedValueOnce(
      createInitialState()
    );

    renderShell(
      <AgentFlowEditorPage
        applicationId="app-1"
        applicationName="Support Agent"
      />
    );

    await openLlmDetailDock();
    fireEvent.click(await screen.findByRole('tab', { name: '上次运行' }));

    expect(await screen.findByText('当前节点还没有运行记录')).toBeVisible();
    expect(screen.getByLabelText('模型')).not.toBeVisible();
  }, 20_000);

  test('resizes the docked node detail panel with the keyboard and mouse', async () => {
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(
      () =>
        ({
          x: 0,
          y: 0,
          width: 1280,
          height: 720,
          top: 0,
          right: 1280,
          bottom: 720,
          left: 0,
          toJSON: () => ({})
        }) as DOMRect
    );

    renderShell(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    const detailDock = await openLlmDetailDock();

    expect(detailDock).toHaveStyle(`width: ${NODE_DETAIL_DEFAULT_WIDTH}px`);
    expect(detailDock).toHaveAttribute('data-layout', 'regular');

    const handle = screen.getByRole('separator', { name: '调整节点详情宽度' });
    expect(handle).toHaveAttribute('aria-orientation', 'vertical');
    handle.focus();
    expect(handle).toHaveFocus();

    fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(detailDock).toHaveStyle(`width: ${NODE_DETAIL_DEFAULT_WIDTH + 24}px`);
    fireEvent.keyDown(handle, { key: 'ArrowRight' });
    expect(detailDock).toHaveStyle(`width: ${NODE_DETAIL_DEFAULT_WIDTH}px`);

    fireEvent.mouseDown(handle, { clientX: 860 });
    fireEvent.mouseMove(window, { clientX: 960 });
    fireEvent.mouseUp(window);

    expect(detailDock).toHaveStyle('width: 320px');
    expect(detailDock).toHaveAttribute('data-layout', 'compact');
  }, 20_000);
});
