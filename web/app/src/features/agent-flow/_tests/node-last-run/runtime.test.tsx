import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import {
  configure,
  fireEvent,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, test, vi } from 'vitest';

vi.mock('antd', async (importOriginal) => {
  const actual = await importOriginal<typeof import('antd')>();

  return {
    ...actual,
    Modal: ({
      cancelText,
      children,
      okText,
      open,
      onCancel,
      onOk,
      title,
    }: {
      cancelText?: ReactNode;
      children?: ReactNode;
      okText?: ReactNode;
      open?: boolean;
      onCancel?: () => void;
      onOk?: () => void;
      title?: ReactNode;
    }) =>
      open ? (
        <dialog
          aria-label={String(title)}
          className="ant-modal"
          open
        >
          {children}
          <button onClick={onCancel}>{cancelText}</button>
          <button onClick={onOk}>{okText}</button>
        </dialog>
      ) : null
  };
});

import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';
import {
  appI18n,
  loadApplicationI18nResources
} from '../../../../shared/i18n/app-i18n';
import { resetAuthStore, useAuthStore } from '../../../../state/auth-store';
import * as runtimeApi from '../../api/runtime';
import { AgentFlowEditorShell } from '../../components/editor/AgentFlowEditorShell';
import { createNodeDocument } from '../../lib/document/node-factory';
import { renderReactFlowScene } from '../../../../test/renderers/render-react-flow-scene';

// The inspector, preview modal and Last Run panel are demand-loaded islands.
// Use the existing route-wiring budget for cold module loading in this fixture.
configure({ asyncUtilTimeout: 10_000 });

function createInitialState() {
  return {
    flow_id: 'flow-1',
    messages: [],
    draft: {
      id: 'draft-1',
      flow_id: 'flow-1',
      updated_at: '2026-04-17T09:00:00Z',
      document: createDefaultAgentFlowDocument({ flowId: 'flow-1' })
    },
    versions: [],
    analysis: { diagnostics: [], node_outputs: [], variable_catalogs: [] },
    autosave_interval_seconds: 30,
    user_protection_limit: 10,
  };
}

function createInitialStateWithCodeNode() {
  const state = createInitialState();
  const document = state.draft.document;
  const codeNode = createNodeDocument('code', 'node-code', 300, 220);

  codeNode.outputs = [
    {
      key: 'result',
      title: 'result',
      valueType: 'array',
      jsonSchema: {
        type: 'array',
        items: {
          type: 'object',
          required: ['role', 'content'],
          properties: {
            role: { type: 'string' },
            content: { type: 'string' }
          }
        }
      }
    }
  ];
  document.graph.nodes.push(codeNode);
  document.graph.edges.push(
    {
      id: 'edge-start-code',
      source: 'node-start',
      target: 'node-code',
      sourceHandle: null,
      targetHandle: null,
      containerId: null,
      points: []
    },
    {
      id: 'edge-code-llm',
      source: 'node-code',
      target: 'node-llm',
      sourceHandle: null,
      targetHandle: null,
      containerId: null,
      points: []
    }
  );

  return state;
}

function sampleNodeLastRun(): runtimeApi.NodeLastRun {
  return {
    flow_run: {
      id: 'run-1',
      application_id: 'app-1',
      flow_id: 'flow-1',
      draft_id: 'draft-1',
      compiled_plan_id: 'plan-1',
      run_mode: 'debug_node_preview' as const,
      status: 'succeeded',
      target_node_id: 'node-llm',
      input_payload: {
        'node-start.query': '总结退款政策'
      },
      output_payload: {
        resolved_inputs: {
          user_prompt: '总结退款政策'
        }
      },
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
      input_payload: {
        user_prompt: '总结退款政策'
      },
      output_payload: {
        text: '退款政策摘要',
        provider_route: {
          provider_code: 'openai'
        },
        finish_reason: 'stop',
        raw_response_ref: 'artifact-1'
      },
      error_payload: null,
      metrics_payload: {
        output_contract_count: 2,
        usage: {
          total_tokens: 128
        }
      },
      debug_payload: {
        provider_events: [
          {
            type: 'text_delta',
            delta: '退款政策摘要'
          }
        ]
      },
      started_at: '2026-04-17T09:00:00Z',
      finished_at: '2026-04-17T09:00:01Z'
    },
    checkpoints: [],
    events: [
      {
        id: 'event-1',
        flow_run_id: 'run-1',
        node_run_id: 'node-run-1',
        sequence: 1,
        event_type: 'node_preview_started',
        payload: {
          target_node_id: 'node-llm'
        },
        created_at: '2026-04-17T09:00:00Z'
      },
      {
        id: 'event-2',
        flow_run_id: 'run-1',
        node_run_id: 'node-run-1',
        sequence: 2,
        event_type: 'node_preview_completed',
        payload: {
          target_node_id: 'node-llm'
        },
        created_at: '2026-04-17T09:00:01Z'
      }
    ]
  };
}

function sampleRunDetail() {
  const lastRun = sampleNodeLastRun();

  return {
    flow_run: lastRun.flow_run,
    node_runs: [lastRun.node_run],
    checkpoints: lastRun.checkpoints,
    callback_tasks: [],
    events: lastRun.events
  };
}

async function selectLlmNode() {
  fireEvent.click(
    await screen.findByText('LLM', { selector: '.agent-flow-node-card__title' })
  );
}

async function selectCodeNode() {
  fireEvent.click(
    await screen.findByText('Code', {
      selector: '.agent-flow-node-card__title'
    })
  );
}

function authenticate() {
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
      preferred_locale: 'zh_Hans',
      effective_display_role: 'root',
      policy_fingerprint: 'fixture-policy',

      meta: {
        ui: {
          locale: {
            preferred_locale: 'zh_Hans'
          }
        }
      }
    }
  });
  seedAccessFixture(['application.view.all', 'application.edit.own']);
}

function expectNodePreviewRequest(
  nodeId: string,
  inputPayload: Record<string, unknown>
) {
  const call = vi.mocked(runtimeApi.startNodeDebugPreview).mock.calls[0];
  const request = call?.[2];

  expect(call?.[0]).toBe('app-1');
  expect(call?.[1]).toBe(nodeId);
  expect(call?.[3]).toBe('csrf-123');
  expect(request).toEqual(
    expect.objectContaining({
      input_payload: inputPayload,
      document: expect.objectContaining({
        schemaVersion: '1flowbase.flow/v2'
      }),
      debug_session_id: expect.any(String)
    })
  );
}

describe('node last run runtime', () => {
  beforeAll(async () => {
    // This fixture verifies preview contracts; cold lazy readiness has its own route tests.
    await Promise.all([
      loadApplicationI18nResources(),
      import('../../components/detail/NodeDetailPanel'),
      import('../../components/bindings/TemplatedTextField'),
      import('../../components/detail/fields/LlmModelField'),
      import('../../components/detail/fields/LlmMcpInstancesField'),
      import('../../components/detail/fields/LlmToolRegistrationsField'),
      import('../../components/detail/fields/LlmPromptMessagesField'),
      import('../../components/detail/fields/LlmResponseFormatField')
    ]);
  });

  beforeEach(async () => {
    vi.clearAllMocks();
    window.localStorage.clear();
    await appI18n.changeLanguage('zh_Hans');
    resetAuthStore();
    authenticate();

    vi.spyOn(runtimeApi, 'fetchNodeLastRun')
      .mockResolvedValueOnce(null)
      .mockResolvedValue(sampleNodeLastRun());
    vi.spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot').mockResolvedValue(
      sampleRunDetail()
    );
    vi.spyOn(runtimeApi, 'startNodeDebugPreview').mockResolvedValue(
      sampleNodeLastRun()
    );
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot').mockResolvedValue({
      variable_cache: {}
    });
  });

  test('reset keeps an unchanged Start selection editable across cache reopen', async () => {
    vi.spyOn(runtimeApi, 'deleteDebugVariableCacheEntries').mockResolvedValue({ ok: true });
    const save = vi.spyOn(runtimeApi, 'upsertDebugVariableCacheEntry').mockResolvedValue({ ok: true });
    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );
    const open = () => fireEvent.click(screen.getByRole('button', { name: /查看缓存/ }));
    open();
    const editor = await screen.findByLabelText('变量值编辑框');
    expect(editor).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: '重置所有变量缓存' }));
    fireEvent.change(editor, { target: { value: 'after reset' } });
    fireEvent.blur(editor);
    expect(save).toHaveBeenCalledWith('app-1', {
      node_id: 'node-start', variable_key: 'query', value: 'after reset'
    }, 'csrf-123');
    fireEvent.click(screen.getByRole('button', { name: '关闭变量缓存' }));
    open();
    expect(await screen.findByLabelText('变量值编辑框')).toHaveValue('after reset');
  }, 30_000);

  test('runs node preview and refreshes last-run cards', async () => {
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
      .mockResolvedValueOnce({
        draft_id: 'draft-1',
        variable_cache: {
          'node-start': {
            query: '总结退款政策'
          }
        }
      })
      .mockResolvedValue({
        draft_id: 'draft-1',
        variable_cache: {
          'node-start': {
            query: '总结退款政策'
          },
          'node-llm': {
            text: '退款政策摘要'
          }
        }
      });

    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    await selectLlmNode();

    fireEvent.click(
      await screen.findByRole('button', { name: '运行当前节点' })
    );

    await waitFor(() => {
      expect(runtimeApi.startNodeDebugPreview).toHaveBeenCalled();
    });
    expectNodePreviewRequest('node-llm', {
      'node-start': {
        history: [],
        query: '总结退款政策'
      }
    });
    fireEvent.click(screen.getByRole('tab', { name: '本次运行' }));

    await waitFor(
      () => {
        expect(screen.getByText('运行摘要')).toBeInTheDocument();
        expect(screen.getByLabelText('输入 JSON')).toHaveTextContent(
          '总结退款政策'
        );
        expect(screen.getByText('token')).toBeInTheDocument();
        expect(screen.getByText('耗时(ms)')).toBeInTheDocument();
        expect(screen.getByText('128')).toBeInTheDocument();
        expect(screen.getByLabelText('输出 JSON')).toHaveTextContent(
          'raw_response_ref'
        );
      },
      { timeout: 5_000 }
    );
    expect(screen.queryByText('运行模式')).not.toBeInTheDocument();
    expect(screen.queryByText('目标节点')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('指标 JSON')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('错误 JSON')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Debug JSON')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /查看缓存/ }));

    expect(
      await screen.findByRole('region', { name: '变量缓存' })
    ).toBeInTheDocument();
    const resizeHandle = screen.getByRole('separator', {
      name: '调整变量缓存高度'
    });
    expect(resizeHandle).toBeInTheDocument();
    fireEvent.mouseDown(resizeHandle, { clientY: 100 });
    fireEvent.mouseMove(window, { clientY: 150 });
    fireEvent.mouseUp(window);
    expect(screen.getByRole('region', { name: '变量缓存' })).toHaveStyle({
      height: '264px'
    });
    const variableSidebar = screen.getByTestId(
      'agent-flow-editor-variable-cache-sidebar'
    );
    expect(
      within(variableSidebar).getByText('Start/query')
    ).toBeInTheDocument();
    expect(within(variableSidebar).getByText('LLM/text')).toBeInTheDocument();
  }, 30_000);

  test('switches to Last Run and shows persisted node errors', async () => {
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot').mockResolvedValue({
      draft_id: 'draft-1',
      variable_cache: {
        'node-start': {
          query: '总结退款政策'
        }
      }
    });
    const failedLastRun = sampleNodeLastRun();
    failedLastRun.flow_run.status = 'failed';
    failedLastRun.flow_run.error_payload = {
      error_code: 'native_sql_execution_failed',
      message: 'syntax error at or near user'
    };
    failedLastRun.node_run.status = 'failed';
    failedLastRun.node_run.error_payload = {
      error_code: 'native_sql_execution_failed',
      message: 'syntax error at or near user'
    };
    failedLastRun.events[1].event_type = 'node_preview_failed';
    vi.spyOn(runtimeApi, 'startNodeDebugPreview').mockResolvedValueOnce(
      failedLastRun
    );

    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    await selectLlmNode();
    fireEvent.click(
      await screen.findByRole('button', { name: '运行当前节点' })
    );

    const lastRunTab = await screen.findByRole('tab', { name: '本次运行' });
    await waitFor(() => expect(lastRunTab).toHaveAttribute('aria-selected', 'true'));
    expect(await screen.findByLabelText('错误 JSON')).toHaveTextContent(
      'syntax error at or near user'
    );
  }, 30_000);

  test('opens all referenced variables before running node debug preview', async () => {
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
      .mockResolvedValueOnce({
        draft_id: 'draft-1',
        variable_cache: {
          'node-start': {
            query: '总结退款政策'
          }
        }
      })
      .mockResolvedValue({
        draft_id: 'draft-1',
        variable_cache: {
          'node-start': {
            query: '改后的调试输入'
          }
        }
      });

    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    await selectLlmNode();

    const debugButton = await screen.findByRole('button', {
      name: '调试当前节点'
    });

    expect(debugButton).toBeEnabled();
    fireEvent.click(debugButton);

    const variableDialog = await screen.findByRole('dialog', {
      name: '输入节点引用变量'
    });
    const queryInput = within(variableDialog).getByRole('textbox', {
      name: 'Start/query'
    });
    const historyInput = within(variableDialog).getByRole('textbox', {
      name: 'Start/history'
    });

    expect(queryInput).toHaveValue('总结退款政策');
    expect(historyInput).toHaveValue('[]');
    fireEvent.change(queryInput, {
      target: { value: '改后的调试输入' }
    });
    fireEvent.click(
      within(variableDialog).getByRole('button', { name: /运\s*行/ })
    );

    await waitFor(() => {
      expect(runtimeApi.startNodeDebugPreview).toHaveBeenCalled();
    });
    expectNodePreviewRequest('node-llm', {
      'node-start': {
        history: [],
        query: '改后的调试输入'
      }
    });
  }, 30_000);

  test('runs Code node preview with legacy result output document shape', async () => {
    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialStateWithCodeNode()}
      />
    );

    await selectCodeNode();

    fireEvent.click(
      await screen.findByRole('button', { name: '运行当前节点' })
    );

    await waitFor(() => {
      expect(runtimeApi.startNodeDebugPreview).toHaveBeenCalledWith(
        'app-1',
        'node-code',
        {
          input_payload: {},
          document: expect.objectContaining({
            schemaVersion: '1flowbase.flow/v2'
          }),
          debug_session_id: expect.any(String)
        },
        'csrf-123'
      );
    });
  }, 30_000);

  test('shows API errors when Code node preview fails', async () => {
    vi.spyOn(runtimeApi, 'startNodeDebugPreview').mockRejectedValueOnce(
      new Error('Code 输出契约不兼容')
    );

    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialStateWithCodeNode()}
      />
    );

    await selectCodeNode();

    fireEvent.click(
      await screen.findByRole('button', { name: '运行当前节点' })
    );

    expect(await screen.findByText('Code 输出契约不兼容')).toBeInTheDocument();
  }, 30_000);

  test('opens missing referenced variables before running node preview', async () => {
    renderReactFlowScene(
      <AgentFlowEditorShell
        applicationId="app-1"
        applicationName="Support Agent"
        initialState={createInitialState()}
      />
    );

    await selectLlmNode();

    fireEvent.click(
      await screen.findByRole('button', { name: '运行当前节点' })
    );

    const variableDialog = await screen.findByRole('dialog', {
      name: '输入节点引用变量'
    });
    const queryInput = within(variableDialog).getByRole('textbox', {
      name: 'Start/query'
    });

    expect(queryInput).toHaveValue('');
    expect(
      within(variableDialog).queryByRole('textbox', {
        name: 'Start/history'
      })
    ).not.toBeInTheDocument();
    fireEvent.change(queryInput, {
      target: { value: '手动输入' }
    });
    fireEvent.click(
      within(variableDialog).getByRole('button', { name: /运\s*行/ })
    );

    await waitFor(() => {
      expect(runtimeApi.startNodeDebugPreview).toHaveBeenCalled();
    });
    expectNodePreviewRequest('node-llm', {
      'node-start': {
        history: [],
        query: '手动输入'
      }
    });
  }, 30_000);
});
