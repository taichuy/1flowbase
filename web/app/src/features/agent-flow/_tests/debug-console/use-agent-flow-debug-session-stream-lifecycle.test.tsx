import { loadApplicationI18nResources } from '../../../../shared/i18n/app-i18n';
import { beforeAll, describe, test, expect, vi } from 'vitest';
import {
  answerTextDelta,
  createQueryClient,
  createStreamRunDetail,
  createWrapper,
  runtimeApi
} from './use-agent-flow-debug-session-stream.fixtures';
import { act, renderHook } from '@testing-library/react';
import { createDefaultAgentFlowDocument } from '@1flowbase/flow-schema';
import { useAgentFlowDebugSession } from '../../hooks/runtime/useAgentFlowDebugSession';

describe('useAgentFlowDebugSession streaming', () => {
  beforeAll(() => loadApplicationI18nResources());

  function session() {
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
    return renderHook(
      () =>
        useAgentFlowDebugSession({
          applicationId: 'app-1',
          draftId: 'draft-1',
          document
        }),
      { wrapper: createWrapper(createQueryClient()) }
    );
  }

  test.each(['error', 'EOF'])(
    'AC009 follows the accepted run after %s despite a pending delta',
    async (mode) => {
      vi.useFakeTimers();
      try {
        const active = createStreamRunDetail('run-A', '');
        active.flow_run.status = 'running';
        const read = vi
          .spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot')
          .mockResolvedValueOnce(active)
          .mockRejectedValueOnce(new Error('offline'))
          .mockResolvedValue(createStreamRunDetail('run-A', 'final'));
        vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
          async (_, __, ___, handlers) => {
            handlers.onEvent({
              type: 'flow_started',
              run_id: 'run-A',
              status: 'running'
            });
            handlers.onEvent(answerTextDelta('partial answer'));
            if (mode === 'error') throw new Error('stream down');
          }
        );
        const { result } = session();
        await act(async () => {
          await result.current.submitPrompt('first');
        });
        expect(read).toHaveBeenCalledWith('app-1', 'run-A');
        expect(result.current.messages.at(-1)?.content).toBe('partial answer');
        await act(async () => {
          await vi.advanceTimersByTimeAsync(450);
        });
        expect(result.current.status).toBe('completed');
        expect(result.current.messages.at(-1)?.content).toBe('final');
      } finally {
        vi.useRealTimers();
      }
    }
  );

  test.each(['error', 'EOF'])(
    'AC009 unconfirmed %s does not start twice and permits the next prompt',
    async (mode) => {
      const start = vi
        .spyOn(runtimeApi, 'startFlowDebugRun')
        .mockResolvedValue(createStreamRunDetail('duplicate'));
      vi.spyOn(runtimeApi, 'startFlowDebugRunStream')
        .mockImplementationOnce(async () => {
          if (mode === 'error') throw new Error('lost');
        })
        .mockImplementationOnce(async (_, __, ___, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'run-B',
            status: 'running'
          });
        });
      vi.spyOn(
        runtimeApi,
        'fetchApplicationRunDebugSnapshot'
      ).mockResolvedValue(createStreamRunDetail('run-B'));
      const { result } = session();
      await act(async () => {
        await result.current.submitPrompt('first');
      });
      expect(start).not.toHaveBeenCalled();
      expect(result.current.messages.at(-1)?.content).toMatch(/受理|accepted/i);
      expect(result.current.status).toBe('unconfirmed');
      await act(async () => {
        await result.current.submitPrompt('next');
      });
      expect(result.current.messages.at(-1)?.runId).toBe('run-B');
    }
  );

  test.each(['failed', 'cancelled'])(
    'AC009 keeps the original %s outcome after a stream error',
    async (status) => {
      const detail = createStreamRunDetail('run-A', '');
      detail.flow_run.status = status;
      detail.node_runs[1].status = status;
      vi.spyOn(
        runtimeApi,
        'fetchApplicationRunDebugSnapshot'
      ).mockResolvedValue(detail);
      vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
        async (_, __, ___, handlers) => {
          handlers.onEvent({
            type: 'flow_accepted',
            run_id: 'run-A',
            status: 'queued'
          });
          handlers.onEvent({
            type: 'node_started',
            node_run_id: 'node-run-llm',
            node_id: 'node-llm',
            node_type: 'llm',
            title: 'LLM',
            input_payload: {}
          });
          handlers.onEvent(answerTextDelta('partial answer'));
          throw new Error('transport lost');
        }
      );
      const { result } = session();
      await act(async () => {
        await result.current.submitPrompt('first');
      });
      expect(result.current.status).toBe(status);
      expect(
        result.current.traceItems.find((item) => item.nodeId === 'node-llm')
          ?.status
      ).toBe(status);
      expect(result.current.messages.at(-1)).toMatchObject({
        runId: 'run-A',
        content: 'partial answer',
        status
      });
    }
  );

  test('AC009 allows stop by ID during snapshot outage and does not resume polling after stop', async () => {
    vi.useFakeTimers();
    try {
      const detail = createStreamRunDetail('run-A', '');
      detail.flow_run.status = 'cancelled';
      const cancel = vi
        .spyOn(runtimeApi, 'cancelFlowDebugRun')
        .mockResolvedValue(detail);
      const read = vi
        .spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot')
        .mockRejectedValue(new Error('offline'));
      vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
        async (_, __, ___, handlers) => {
          handlers.onEvent({
            type: 'flow_accepted',
            run_id: 'run-A',
            status: 'queued'
          });
        }
      );
      const { result } = session();
      await act(async () => {
        await result.current.submitPrompt('first');
      });
      expect(result.current.activeRunId).toBe('run-A');
      await act(async () => {
        await result.current.stopRun();
        await vi.advanceTimersByTimeAsync(450);
      });
      expect(cancel).toHaveBeenCalledWith('app-1', 'run-A', 'csrf-123');
      expect(result.current.status).toBe('cancelled');
      expect(read).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  test('AC009 ignores late snapshots across draft changes', async () => {
    let resolve!: (value: ReturnType<typeof createStreamRunDetail>) => void;
    vi.spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot').mockImplementation(
      () =>
        new Promise((done) => {
          resolve = done;
        })
    );
    vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
      async (_, __, ___, handlers) => {
        handlers.onEvent({
          type: 'flow_started',
          run_id: 'run-A',
          status: 'running'
        });
      }
    );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
    const { result, rerender } = renderHook(
      (draftId) =>
        useAgentFlowDebugSession({ applicationId: 'app-1', draftId, document }),
      { initialProps: 'draft-1', wrapper: createWrapper(createQueryClient()) }
    );
    await act(async () => {
      void result.current.submitPrompt('first');
    });
    rerender('draft-2');
    await act(async () => resolve(createStreamRunDetail('run-A')));
    expect(result.current.messages).toEqual([]);
    expect(result.current.status).toBe('idle');
  });

  test('a late cancellation cannot terminate the next draft’s active stream', async () => {
    let finishCancel!: (
      detail: ReturnType<typeof createStreamRunDetail>
    ) => void;
    vi.spyOn(runtimeApi, 'cancelFlowDebugRun').mockImplementation(
      () =>
        new Promise((resolve) => {
          finishCancel = resolve;
        })
    );
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot').mockResolvedValue({
      variable_cache: {}
    });
    vi.spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot').mockResolvedValue(
      createStreamRunDetail('run-B', 'answer B')
    );
    const controllers = [new AbortController(), new AbortController()];
    let finishStreams!: () => void;
    const streams = new Promise<void>((resolve) => {
      finishStreams = resolve;
    });
    let index = 0;
    vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
      async (_, __, ___, handlers) => {
        const runId = index === 0 ? 'run-A' : 'run-B';
        handlers.getAbortController?.(controllers[index++]!);
        handlers.onEvent({
          type: 'flow_started',
          run_id: runId,
          status: 'running'
        });
        await streams;
      }
    );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
    const { result, rerender } = renderHook(
      (draftId) =>
        useAgentFlowDebugSession({ applicationId: 'app-1', draftId, document }),
      { initialProps: 'draft-1', wrapper: createWrapper(createQueryClient()) }
    );
    await act(async () => {
      void result.current.submitPrompt('first');
    });
    await act(async () => {
      void result.current.stopRun();
    });
    expect(result.current.stopping).toBe(true);
    rerender('draft-2');
    expect(controllers[0]!.signal.aborted).toBe(true);
    expect(result.current.stopping).toBe(false);
    await act(async () => {
      void result.current.submitPrompt('second');
    });
    const cancelled = createStreamRunDetail('run-A');
    cancelled.flow_run.status = 'cancelled';
    await act(async () => finishCancel(cancelled));
    expect(controllers[1]!.signal.aborted).toBe(false);
    expect(result.current.activeRunId).toBe('run-B');
    expect(result.current.status).toBe('running');
    await act(async () => finishStreams());
    expect(result.current.messages.at(-1)?.content).toBe('answer B');
  });

  test('keeps newer trace summary when a node event follows a pending text delta', async () => {
    vi.useFakeTimers();

    try {
      const queryClient = createQueryClient();
      vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
        async (_applicationId, _input, _csrfToken, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'flow-run-stream',
            status: 'running'
          });
          handlers.onEvent(answerTextDelta('partial answer'));
          handlers.onEvent({
            type: 'node_started',
            node_run_id: 'node-run-llm',
            node_id: 'node-llm',
            node_type: 'llm',
            title: 'LLM',
            input_payload: {}
          });
        }
      );
      const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
      const { result } = renderHook(
        () =>
          useAgentFlowDebugSession({
            applicationId: 'app-1',
            draftId: 'draft-1',
            document
          }),
        { wrapper: createWrapper(queryClient) }
      );

      await act(async () => {
        await result.current.submitPrompt('请总结退款政策');
        await vi.runOnlyPendingTimersAsync();
      });

      expect(result.current.messages.at(-1)).toEqual(
        expect.objectContaining({
          content: 'partial answer',
          traceSummary: [
            expect.objectContaining({
              nodeId: 'node-llm',
              nodeAlias: 'LLM',
              status: 'running'
            })
          ]
        })
      );
    } finally {
      vi.useRealTimers();
    }
  });

  test('does not restore a pending text delta after clearing the session', async () => {
    vi.useFakeTimers();

    try {
      const queryClient = createQueryClient();
      vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
        async (_applicationId, _input, _csrfToken, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'flow-run-stream',
            status: 'running'
          });
          handlers.onEvent(answerTextDelta('partial answer'));
        }
      );
      const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
      const { result } = renderHook(
        () =>
          useAgentFlowDebugSession({
            applicationId: 'app-1',
            draftId: 'draft-1',
            document
          }),
        { wrapper: createWrapper(queryClient) }
      );

      await act(async () => {
        await result.current.submitPrompt('请总结退款政策');
        result.current.clearSession();
        await vi.runOnlyPendingTimersAsync();
      });

      expect(result.current.status).toBe('idle');
      expect(result.current.messages).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  test('aborts and ignores active stream events after clearing the session', async () => {
    const queryClient = createQueryClient();
    const abortController = new AbortController();
    const abortSpy = vi.spyOn(abortController, 'abort');
    let handlers: runtimeApi.FlowDebugRunStreamHandlers | null = null;
    let resolveStream: (() => void) | null = null;
    const streamSettled = new Promise<void>((resolve) => {
      resolveStream = resolve;
    });

    vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
      async (_applicationId, _input, _csrfToken, nextHandlers) => {
        handlers = nextHandlers;
        nextHandlers.getAbortController?.(abortController);
        await streamSettled;
      }
    );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
    const { result } = renderHook(
      () =>
        useAgentFlowDebugSession({
          applicationId: 'app-1',
          draftId: 'draft-1',
          document
        }),
      { wrapper: createWrapper(queryClient) }
    );

    let submitPromise: Promise<unknown> | null = null;
    await act(async () => {
      submitPromise = result.current.submitPrompt('请总结退款政策');
      await Promise.resolve();
    });

    await act(async () => {
      result.current.clearSession();
    });

    expect(abortSpy).toHaveBeenCalledTimes(1);

    await act(async () => {
      handlers?.onEvent({
        type: 'flow_started',
        run_id: 'flow-run-stale',
        status: 'running'
      });
      resolveStream?.();
      await submitPromise;
    });

    expect(result.current.status).toBe('idle');
    expect(result.current.messages).toEqual([]);
  });

  test('does not return to running when resetting variables with a pending text delta', async () => {
    vi.useFakeTimers();

    try {
      const queryClient = createQueryClient();
      vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
        async (_applicationId, _input, _csrfToken, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'flow-run-stream',
            status: 'running'
          });
          handlers.onEvent(answerTextDelta('partial answer'));
        }
      );
      const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
      const { result } = renderHook(
        () =>
          useAgentFlowDebugSession({
            applicationId: 'app-1',
            draftId: 'draft-1',
            document
          }),
        { wrapper: createWrapper(queryClient) }
      );

      await act(async () => {
        await result.current.submitPrompt('请总结退款政策');
        result.current.resetVariableCache();
        await vi.runOnlyPendingTimersAsync();
      });

      expect(result.current.status).toBe('idle');
    } finally {
      vi.useRealTimers();
    }
  });

  test('aborts and ignores active stream events after resetting variables', async () => {
    const queryClient = createQueryClient();
    const abortController = new AbortController();
    const abortSpy = vi.spyOn(abortController, 'abort');
    let handlers: runtimeApi.FlowDebugRunStreamHandlers | null = null;
    let resolveStream: (() => void) | null = null;
    const streamSettled = new Promise<void>((resolve) => {
      resolveStream = resolve;
    });

    vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
      async (_applicationId, _input, _csrfToken, nextHandlers) => {
        handlers = nextHandlers;
        nextHandlers.getAbortController?.(abortController);
        await streamSettled;
      }
    );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });
    const { result } = renderHook(
      () =>
        useAgentFlowDebugSession({
          applicationId: 'app-1',
          draftId: 'draft-1',
          document
        }),
      { wrapper: createWrapper(queryClient) }
    );

    let submitPromise: Promise<unknown> | null = null;
    await act(async () => {
      submitPromise = result.current.submitPrompt('请总结退款政策');
      await Promise.resolve();
    });

    await act(async () => {
      result.current.resetVariableCache();
    });

    expect(abortSpy).toHaveBeenCalledTimes(1);

    await act(async () => {
      handlers?.onEvent({
        type: 'node_started',
        node_run_id: 'node-run-stale',
        node_id: 'node-llm',
        node_type: 'llm',
        title: 'LLM',
        input_payload: {}
      });
      resolveStream?.();
      await submitPromise;
    });

    expect(result.current.status).toBe('idle');
    expect(result.current.traceItems).toEqual([]);
  });

  test('submits even when crypto.randomUUID is unavailable', async () => {
    const descriptor = Object.getOwnPropertyDescriptor(crypto, 'randomUUID');
    Object.defineProperty(crypto, 'randomUUID', {
      configurable: true,
      value: undefined
    });
    const queryClient = createQueryClient();
    const startFlowDebugRunStreamSpy = vi
      .spyOn(runtimeApi, 'startFlowDebugRunStream')
      .mockImplementation(
        async (_applicationId, _input, _csrfToken, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'flow-run-stream',
            status: 'running'
          });
          handlers.onEvent({
            type: 'flow_finished',
            run_id: 'flow-run-stream',
            status: 'succeeded',
            output: { answer: '你好' }
          });
        }
      );
    vi.spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot').mockResolvedValue(
      createStreamRunDetail('flow-run-stream', '你好')
    );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });

    try {
      const { result } = renderHook(
        () =>
          useAgentFlowDebugSession({
            applicationId: 'app-1',
            draftId: 'draft-1',
            document
          }),
        { wrapper: createWrapper(queryClient) }
      );

      await act(async () => {
        await result.current.submitPrompt('你好？');
      });

      expect(startFlowDebugRunStreamSpy).toHaveBeenCalled();
      expect(result.current.messages[0]).toEqual(
        expect.objectContaining({
          role: 'user',
          content: '你好？'
        })
      );
      expect(
        result.current.runContext.fields.find((field) => field.key === 'query')
          ?.value
      ).toBe('');
      expect(result.current.messages.at(-1)).toEqual(
        expect.objectContaining({
          role: 'assistant',
          content: '你好',
          status: 'completed'
        })
      );
    } finally {
      if (descriptor) {
        Object.defineProperty(crypto, 'randomUUID', descriptor);
      }
    }
  });

  test('streams debug run events into assistant content and trace state', async () => {
    const queryClient = createQueryClient();
    const invalidateQueriesSpy = vi.spyOn(queryClient, 'invalidateQueries');
    const startFlowDebugRunStreamSpy = vi
      .spyOn(runtimeApi, 'startFlowDebugRunStream')
      .mockImplementation(
        async (_applicationId, _input, _csrfToken, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'flow-run-stream',
            status: 'running'
          });
          handlers.onEvent({
            type: 'node_started',
            node_run_id: 'node-run-start',
            node_id: 'node-start',
            node_type: 'start',
            title: 'Start',
            input_payload: {}
          });
          handlers.onEvent({
            type: 'node_finished',
            node_run_id: 'node-run-start',
            node_id: 'node-start',
            status: 'succeeded',
            output_payload: { query: '请总结退款政策' },
            error_payload: null,
            metrics_payload: {},
            started_at: '2026-04-25T10:00:00Z',
            finished_at: '2026-04-25T10:00:00Z'
          });
          handlers.onEvent({
            type: 'node_started',
            node_run_id: 'node-run-llm',
            node_id: 'node-llm',
            node_type: 'llm',
            title: 'LLM',
            input_payload: { user_prompt: '请总结退款政策' }
          });
          handlers.onEvent({
            type: 'text_delta',
            node_run_id: 'node-run-llm',
            node_id: 'node-llm',
            text: '退款'
          });
          handlers.onEvent(answerTextDelta('退款'));
          handlers.onEvent({
            type: 'text_delta',
            node_run_id: 'node-run-llm',
            node_id: 'node-llm',
            text: '政策摘要'
          });
          handlers.onEvent(answerTextDelta('政策摘要'));
          handlers.onEvent({
            type: 'node_finished',
            node_run_id: 'node-run-llm',
            node_id: 'node-llm',
            status: 'succeeded',
            output_payload: { text: '退款政策摘要' },
            error_payload: null,
            metrics_payload: { total_tokens: 128 },
            debug_payload: {
              assistant_message: {
                role: 'assistant',
                content: '退款政策摘要'
              },
              provider_route: {
                provider_code: 'openai_compatible'
              }
            },
            started_at: '2026-04-25T10:00:01Z',
            finished_at: '2026-04-25T10:00:02Z'
          });
          handlers.onEvent({
            type: 'flow_finished',
            run_id: 'flow-run-stream',
            status: 'succeeded',
            output: { answer: '退款政策摘要' }
          });
          handlers.onCompleted?.();
        }
      );
    const startFlowDebugRunSpy = vi.spyOn(runtimeApi, 'startFlowDebugRun');
    const fetchApplicationRunDebugSnapshotSpy = vi
      .spyOn(runtimeApi, 'fetchApplicationRunDebugSnapshot')
      .mockResolvedValue(createStreamRunDetail('flow-run-stream'));
    vi.spyOn(runtimeApi, 'fetchDebugVariableSnapshot')
      .mockResolvedValueOnce({ variable_cache: {} })
      .mockResolvedValue({
        draft_id: 'draft-1',
        variable_cache: {
          'node-start': {
            query: '请总结退款政策'
          },
          'node-llm': {
            text: '退款政策摘要'
          }
        }
      });
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });

    const { result } = renderHook(
      () =>
        useAgentFlowDebugSession({
          applicationId: 'app-1',
          draftId: 'draft-1',
          document
        }),
      { wrapper: createWrapper(queryClient) }
    );

    await act(async () => {
      await result.current.submitPrompt('请总结退款政策');
    });

    expect(startFlowDebugRunStreamSpy).toHaveBeenCalledWith(
      'app-1',
      {
        document,
        debug_session_id: expect.stringMatching(/^app-1:draft-1:/),
        mcp_instance_ids: [],
        input_payload: {
          'node-start': {
            files: [],
            history: [],
            max_output_tokens: null,
            model: '',
            protocol_context: null,
            query: '请总结退款政策',
            reasoning_effort: '',
            system: '',
            tool_choice: {},
            tools: []
          }
        }
      },
      'csrf-123',
      expect.objectContaining({
        onEvent: expect.any(Function)
      })
    );
    expect(startFlowDebugRunSpy).not.toHaveBeenCalled();
    expect(fetchApplicationRunDebugSnapshotSpy).toHaveBeenCalledWith(
      'app-1',
      'flow-run-stream'
    );
    expect(result.current.status).toBe('completed');
    expect(result.current.messages.at(-1)).toEqual(
      expect.objectContaining({
        role: 'assistant',
        runId: 'flow-run-stream',
        status: 'completed',
        content: '退款政策摘要'
      })
    );
    expect(result.current.traceItems).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          nodeId: 'node-llm',
          nodeAlias: 'LLM',
          status: 'succeeded'
        }),
        expect.objectContaining({
          nodeId: 'node-llm',
          inputPayload: {
            user_prompt: '请总结退款政策'
          },
          debugPayload: expect.objectContaining({
            provider_events: [
              {
                type: 'text_delta',
                text: '退款'
              },
              {
                type: 'text_delta',
                text: '政策摘要'
              }
            ],
            assistant_message: {
              role: 'assistant',
              content: '退款政策摘要'
            }
          })
        })
      ])
    );
    expect(result.current.getNodePreviewVariableCache()).toEqual(
      expect.objectContaining({
        'node-start': expect.objectContaining({
          query: '请总结退款政策'
        }),
        'node-llm': expect.objectContaining({
          text: '退款政策摘要'
        })
      })
    );
    expect(window.localStorage.length).toBe(0);
    expect(
      result.current.getNodePreviewVariableCache()['node-llm']
    ).not.toHaveProperty('user_prompt');
    expect(
      runtimeApi.buildNodeDebugPreviewPlan(
        document,
        'node-answer',
        result.current.getNodePreviewVariableCache()
      )
    ).toEqual({
      input_payload: {
        'node-llm': {
          text: '退款政策摘要'
        }
      },
      missing_fields: []
    });

    await act(async () => {
      await result.current.submitPrompt();
    });

    expect(startFlowDebugRunStreamSpy).toHaveBeenLastCalledWith(
      'app-1',
      {
        document,
        debug_session_id: expect.stringMatching(/^app-1:draft-1:/),
        mcp_instance_ids: [],
        input_payload: {
          'node-start': {
            files: [],
            history: [],
            max_output_tokens: null,
            model: '',
            protocol_context: null,
            query: '',
            reasoning_effort: '',
            system: '',
            tool_choice: {},
            tools: []
          }
        }
      },
      'csrf-123',
      expect.objectContaining({
        onEvent: expect.any(Function)
      })
    );
    expect(invalidateQueriesSpy).toHaveBeenCalledWith({
      queryKey: ['applications', 'app-1', 'runtime']
    });
  });

  test('marks streamed debug run cancelled after flow cancelled event', async () => {
    const queryClient = createQueryClient();
    const startFlowDebugRunStreamSpy = vi
      .spyOn(runtimeApi, 'startFlowDebugRunStream')
      .mockImplementation(
        async (_applicationId, _input, _csrfToken, handlers) => {
          handlers.onEvent({
            type: 'flow_started',
            run_id: 'flow-run-stream',
            status: 'running'
          });
          handlers.onEvent(answerTextDelta('partial answer'));
          handlers.onEvent({
            type: 'flow_cancelled',
            run_id: 'flow-run-stream',
            status: 'cancelled'
          });
          handlers.onCompleted?.();
        }
      );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });

    const { result } = renderHook(
      () =>
        useAgentFlowDebugSession({
          applicationId: 'app-1',
          draftId: 'draft-1',
          document
        }),
      { wrapper: createWrapper(queryClient) }
    );

    await act(async () => {
      await result.current.submitPrompt('请总结退款政策');
    });

    expect(startFlowDebugRunStreamSpy).toHaveBeenCalled();
    expect(result.current.status).toBe('cancelled');
    expect(result.current.messages.at(-1)).toEqual(
      expect.objectContaining({
        role: 'assistant',
        runId: 'flow-run-stream',
        status: 'cancelled',
        content: 'partial answer'
      })
    );
  });

  test('marks streamed debug run waiting after explicit waiting event', async () => {
    const queryClient = createQueryClient();
    vi.spyOn(runtimeApi, 'startFlowDebugRunStream').mockImplementation(
      async (_applicationId, _input, _csrfToken, handlers) => {
        handlers.onEvent({
          type: 'flow_started',
          run_id: 'flow-run-waiting',
          status: 'running'
        });
        handlers.onEvent({
          type: 'waiting_human',
          run_id: 'flow-run-waiting',
          node_run_id: 'node-run-human',
          node_id: 'node-human',
          status: 'waiting_human',
          event_id: 'flow-run-waiting:2',
          sequence: 2
        });
        handlers.onCompleted?.();
      }
    );
    const document = createDefaultAgentFlowDocument({ flowId: 'flow-1' });

    const { result } = renderHook(
      () =>
        useAgentFlowDebugSession({
          applicationId: 'app-1',
          draftId: 'draft-1',
          document
        }),
      { wrapper: createWrapper(queryClient) }
    );

    await act(async () => {
      await result.current.submitPrompt('请人工确认');
    });

    expect(result.current.status).toBe('waiting_human');
    expect(result.current.messages.at(-1)).toEqual(
      expect.objectContaining({
        role: 'assistant',
        runId: 'flow-run-waiting',
        status: 'waiting_human'
      })
    );
  });
});
