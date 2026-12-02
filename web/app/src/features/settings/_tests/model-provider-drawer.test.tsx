import { useAuthStore } from '../../../state/auth-store';
import * as billingApi from '../api/billing';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { modelProviderCatalogEntries } from '../../../test/model-provider-contract-fixtures';
import { ModelProviderInstanceDrawer } from '../components/model-providers/ModelProviderInstanceDrawer';
import {
  MODEL_CONTEXT_WINDOW_PRESET_OPTIONS,
  MODEL_CONTEXT_WINDOW_VALIDATION_MESSAGE,
  formatModelContextWindowValue,
  parseModelContextWindowInput
} from '../components/model-providers/model-context-window';
import {
  buildSettingsModelProviderInstances,
  buildSettingsModelProviderOptions
} from './model-provider-test-fixtures';

const pricingTargets = buildSettingsModelProviderOptions().pricing_targets;
const unsupportedAuthentication = async () => {
  throw new Error('provider authentication is not configured');
};

const listSettingsPricingTargetsSpy = vi.spyOn(
  billingApi,
  'listSettingsPricingTargets'
);

function buildProgressivePricingTargetsResponse(
  filter: billingApi.SettingsPricingTargetsFilter = {},
  targets = pricingTargets
): billingApi.SettingsPricingTargetsPage {
  const page = filter.page ?? 1;
  const pageSize = filter.page_size ?? 20;
  const offset = (page - 1) * pageSize;
  if (!filter.provider_code) {
    const counts = new Map<string, number>();
    for (const target of targets) {
      if (
        filter.provider_query &&
        !target.provider_code
          .toLowerCase()
          .includes(filter.provider_query.toLowerCase())
      ) {
        continue;
      }
      counts.set(
        target.provider_code,
        (counts.get(target.provider_code) ?? 0) + 1
      );
    }
    const allProviders = Array.from(counts.entries())
      .sort(([a], [b]) => {
        if (a === 'zero' && b !== 'zero') return -1;
        if (b === 'zero' && a !== 'zero') return 1;
        return a.localeCompare(b);
      })
      .map(([provider_code, model_count]) => ({ provider_code, model_count }));
    return {
      providers: allProviders.slice(offset, offset + pageSize),
      providers_total_count: allProviders.length,
      items: [],
      total_count: 0,
      page,
      page_size: pageSize,
      selected_target: null
    };
  }
  const providerTargets = targets.filter(
    (target) => target.provider_code === filter.provider_code
  );
  const filtered = filter.upstream_model_id
    ? providerTargets.filter((target) =>
        target.upstream_model_id
          .toLowerCase()
          .includes(filter.upstream_model_id!.toLowerCase())
      )
    : providerTargets;
  const selected_target = filter.selected_model_id
    ? (providerTargets.find(
        (target) => target.upstream_model_id === filter.selected_model_id
      ) ?? null)
    : null;
  return {
    providers: [],
    providers_total_count: 0,
    items: filtered.slice(offset, offset + pageSize),
    total_count: filtered.length,
    page,
    page_size: pageSize,
    selected_target
  };
}

beforeEach(() => {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'provider-drawer-fixture-csrf',
    actor: {
      id: 'root',
      account: 'root',
      effective_display_role: 'root',
      current_workspace_id: 'workspace'
    },
    me: null
  });
  listSettingsPricingTargetsSpy.mockReset();
  listSettingsPricingTargetsSpy.mockImplementation(async (filter = {}) =>
    buildProgressivePricingTargetsResponse(filter)
  );
});

describe('model-context-window helpers', () => {
  test.each([
    ['200000', 200000],
    ['200K', 200000],
    ['1M', 1000000]
  ])('parses %s into numeric tokens', (input, expectedValue) => {
    expect(parseModelContextWindowInput(input)).toEqual({
      value: expectedValue,
      error: null
    });
  });

  test('exposes the supported preset choices', () => {
    expect(
      MODEL_CONTEXT_WINDOW_PRESET_OPTIONS.map((option) => option.value)
    ).toEqual(['16K', '32K', '64K', '128K', '256K', '1M']);
  });

  test.each([
    [16000, '16K'],
    [32000, '32K'],
    [64000, '64K'],
    [128000, '128K'],
    [256000, '256K'],
    [1000000, '1M']
  ])(
    'formats %s into preferred uppercase display %s',
    (input, expectedValue) => {
      expect(formatModelContextWindowValue(input)).toBe(expectedValue);
    }
  );

  test.each(['abc', '1g', '10kk', '   '])(
    'rejects invalid context window input %s',
    (input) => {
      expect(parseModelContextWindowInput(input)).toEqual({
        value: null,
        error: '请输入有效的上下文大小，支持纯数字、K 或 M 后缀。'
      });
    }
  );
});

describe('ModelProviderInstanceDrawer', () => {
  test('validates an existing provider without querying account usage', async () => {
    const validate = vi.fn().mockResolvedValue(undefined);
    const refreshUsage = vi.fn().mockResolvedValue({
      windows: [],
      queried_at: '2026-08-21T09:00:00Z'
    });
    const catalogEntry = {
      ...modelProviderCatalogEntries[0],
      operational_capabilities: ['validate_config']
    };

    render(
      <ModelProviderInstanceDrawer
        open
        mode="edit"
        catalogEntry={catalogEntry}
        instance={buildSettingsModelProviderInstances()[0]}
        cachedModelCatalog={null}
        defaultIncludedInMain={true}
        submitting={false}
        onClose={() => undefined}
        onSubmit={async () => undefined}
        onPreviewModels={async () => ({
          models: [],
          preview_token: 'preview-1',
          expires_at: '2026-08-22T09:00:00Z'
        })}
        onRevealSecret={async () => 'super-secret'}
        onAuthenticate={unsupportedAuthentication}
        onValidate={validate}
        onRefreshUsage={refreshUsage}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: /检\s*测/ }));

    await waitFor(() => {
      expect(validate).toHaveBeenCalledTimes(1);
    });
    expect(refreshUsage).not.toHaveBeenCalled();
  });

  test('hides detection when the provider does not declare the needed service', async () => {
    render(
      <ModelProviderInstanceDrawer
        open
        mode="edit"
        catalogEntry={{
          ...modelProviderCatalogEntries[0],
          operational_capabilities: []
        }}
        instance={buildSettingsModelProviderInstances()[0]}
        cachedModelCatalog={null}
        defaultIncludedInMain={true}
        submitting={false}
        onClose={() => undefined}
        onSubmit={async () => undefined}
        onPreviewModels={async () => ({
          models: [],
          preview_token: 'preview-1',
          expires_at: '2026-08-22T09:00:00Z'
        })}
        onRevealSecret={async () => 'super-secret'}
        onAuthenticate={unsupportedAuthentication}
        onValidate={async () => undefined}
      />
    );

    await screen.findByRole('dialog');
    expect(
      screen.queryByRole('button', { name: /检\s*测/ })
    ).not.toBeInTheDocument();
  });

  test('uses the shared resizable drawer with the provider width range', async () => {
    render(
      <ModelProviderInstanceDrawer
        open
        mode="create"
        catalogEntry={modelProviderCatalogEntries[0]}
        instance={null}
        cachedModelCatalog={null}
        defaultIncludedInMain={true}
        submitting={false}
        onClose={() => undefined}
        onSubmit={async () => undefined}
        onPreviewModels={async () => ({
          models: [],
          preview_token: 'preview-1',
          expires_at: '2026-04-22T12:00:00Z'
        })}
        onRevealSecret={async () => 'super-secret'}
        onAuthenticate={unsupportedAuthentication}
      />
    );

    expect(
      await screen.findByRole('separator', { name: '调整供应商抽屉宽度' })
    ).toHaveAttribute('aria-valuenow', '560');
    expect(
      screen.getByRole('separator', { name: '调整供应商抽屉宽度' })
    ).toHaveAttribute('aria-valuemin', '480');
    expect(
      screen.getByRole('separator', { name: '调整供应商抽屉宽度' })
    ).toHaveAttribute('aria-valuemax', '1200');
  });

  test(
    'renders enum config fields as selects and submits the schema default',
    { timeout: 15000 },
    async () => {
      const submit = vi.fn().mockResolvedValue(undefined);
      const catalogEntry = {
        ...modelProviderCatalogEntries[0],
        form_schema: [
          ...modelProviderCatalogEntries[0].form_schema.slice(0, 2),
          {
            key: 'api_protocol',
            field_type: 'enum',
            required: false,
            advanced: false,
            control: 'select',
            description: '选择模型供应商 API 协议。',
            default_value: 'openai_chat',
            options: [
              {
                label: 'OpenAI Chat Completions',
                value: 'openai_chat'
              },
              {
                label: 'OpenAI Responses',
                value: 'openai_responses'
              }
            ]
          },
          ...modelProviderCatalogEntries[0].form_schema.slice(2)
        ]
      };

      render(
        <ModelProviderInstanceDrawer
          open
          mode="create"
          catalogEntry={catalogEntry}
          instance={null}
          cachedModelCatalog={null}
          defaultIncludedInMain={true}
          submitting={false}
          onClose={() => undefined}
          onSubmit={submit}
          onPreviewModels={async () => ({
            models: [],
            preview_token: 'preview-1',
            expires_at: '2026-04-22T12:00:00Z'
          })}
          onRevealSecret={async () => 'super-secret'}
          onAuthenticate={unsupportedAuthentication}
        />
      );

      expect(
        await screen.findByRole('combobox', { name: 'API 协议' })
      ).toBeInTheDocument();
      expect(screen.getByText('选择模型供应商 API 协议。')).toBeInTheDocument();
      expect(screen.getByText('OpenAI Chat Completions')).toBeInTheDocument();

      fireEvent.change(screen.getByLabelText('API Endpoint'), {
        target: { value: 'https://dashscope.aliyuncs.com/compatible-mode/v1' }
      });
      fireEvent.change(screen.getByLabelText('API Key'), {
        target: { value: 'super-secret' }
      });
      fireEvent.change(screen.getByLabelText('名称'), {
        target: { value: 'Alibaba Bailian' }
      });
      fireEvent.click(screen.getByRole('button', { name: /保\s*存/ }));

      await waitFor(() => {
        expect(submit).toHaveBeenCalledWith(
          expect.objectContaining({
            display_name: 'Alibaba Bailian',
            config: {
              base_url: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
              api_key: 'super-secret',
              api_protocol: 'openai_chat'
            }
          })
        );
      });
    }
  );

  test(
    'loads candidate models from the draft drawer and submits grouped configured model rows',
    { timeout: 30000 },
    async () => {
      const previewModels = vi.fn().mockResolvedValue({
        models: [
          {
            model_id: 'gpt-4o-mini',
            display_name: 'gpt-4o-mini',
            source: 'dynamic',
            supports_streaming: true,
            supports_tool_call: true,
            supports_multimodal: true,
            context_window: null,
            max_output_tokens: null,
            parameter_form: null,
            provider_metadata: {}
          }
        ],
        preview_token: 'preview-1',
        expires_at: '2026-04-22T12:00:00Z'
      });
      const submit = vi.fn().mockResolvedValue(undefined);

      render(
        <ModelProviderInstanceDrawer
          open
          mode="create"
          catalogEntry={modelProviderCatalogEntries[0]}
          instance={null}
          cachedModelCatalog={null}
          defaultIncludedInMain={true}
          submitting={false}
          onClose={() => undefined}
          onSubmit={submit}
          onPreviewModels={previewModels}
          onRevealSecret={async () => 'super-secret'}
          onAuthenticate={unsupportedAuthentication}
        />
      );

      await screen.findByRole('dialog');
      expect(screen.getByText('API 密钥授权配置')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: '新增' })).toBeInTheDocument();
      expect(screen.queryByText('校验模型')).not.toBeInTheDocument();
      expect(screen.queryByText('validate_model')).not.toBeInTheDocument();
      expect(screen.queryByLabelText('organization')).not.toBeInTheDocument();
      expect(screen.getByText('高级配置（可选）')).toBeInTheDocument();
      expect(
        screen.getByRole('combobox', { name: '缓存模型' })
      ).not.toHaveAttribute('aria-disabled', 'true');
      expect(
        screen.getByRole('button', { name: /检\s*测/ })
      ).toBeInTheDocument();
      expect(
        screen.getByRole('button', { name: /保\s*存/ })
      ).toBeInTheDocument();
      expect(
        screen.getByRole('button', { name: /取\s*消/ })
      ).toBeInTheDocument();

      fireEvent.change(screen.getByLabelText('API Endpoint'), {
        target: { value: 'https://api.openai.com/v1' }
      });
      fireEvent.change(screen.getByLabelText('API Key'), {
        target: { value: 'super-secret' }
      });
      fireEvent.change(screen.getByLabelText('名称'), {
        target: { value: 'OpenAI Production' }
      });

      const expectedConfig = {
        base_url: 'https://api.openai.com/v1',
        api_key: 'super-secret'
      };

      fireEvent.click(screen.getByRole('button', { name: /检\s*测/ }));

      await waitFor(() => {
        expect(previewModels).toHaveBeenCalledWith(expectedConfig);
      });

      const cachedModelSelect = screen.getByRole('combobox', {
        name: '缓存模型'
      });
      fireEvent.mouseDown(cachedModelSelect);
      fireEvent.click(await screen.findByText('gpt-4o-mini'));
      expect(
        screen.queryByRole('button', { name: '编辑模型 1' })
      ).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole('button', { name: '新增' }));
      expect(await screen.findByText('新增 模型配置')).toBeInTheDocument();
      expect(screen.getByLabelText('模型 ID')).toHaveValue('gpt-4o-mini');
      const multimodalSwitch = screen.getByRole('switch', {
        name: '多模态'
      });
      const enabledSwitch = screen.getByRole('switch', { name: '启用' });
      expect(multimodalSwitch).toBeChecked();
      expect(enabledSwitch).toBeChecked();
      fireEvent.click(multimodalSwitch);
      fireEvent.click(enabledSwitch);
      expect(screen.getAllByText('1M / 0$')).toHaveLength(4);
      expect(screen.queryByText('生效时间')).not.toBeInTheDocument();
      const pricingProviderSelect = screen.getByRole('combobox', {
        name: '厂家 Code'
      });
      fireEvent.mouseDown(pricingProviderSelect);
      fireEvent.change(pricingProviderSelect, { target: { value: 'pen' } });
      await waitFor(() => {
        expect(
          screen.queryByRole('option', { name: 'zero' })
        ).not.toBeInTheDocument();
      });
      const openAiOptions = await screen.findAllByText('openai');
      fireEvent.click(openAiOptions[openAiOptions.length - 1]);
      await waitFor(() => {
        expect(screen.queryAllByText('1M / 0$')).toHaveLength(0);
      });
      const pricingModelSelect = screen.getByRole('combobox', {
        name: '上游模型 ID'
      });
      fireEvent.mouseDown(pricingModelSelect);
      fireEvent.change(pricingModelSelect, { target: { value: '4o' } });
      const modelOptions = await screen.findAllByText('gpt-4o');
      fireEvent.click(modelOptions[modelOptions.length - 1]);
      expect(screen.getByText('1M / 2.50$')).toBeInTheDocument();
      expect(screen.getByText('1M / 10.00$')).toBeInTheDocument();
      expect(screen.getByText('1M / 1.25$')).toBeInTheDocument();
      expect(screen.getByText('1M / 12.50$')).toBeInTheDocument();
      fireEvent.click(screen.getByRole('button', { name: /确\s*认/ }));
      await waitFor(() => {
        expect(screen.queryByText('新增 模型配置')).not.toBeInTheDocument();
      });

      fireEvent.click(screen.getByRole('button', { name: '新增' }));
      fireEvent.change(await screen.findByLabelText('模型 ID'), {
        target: { value: 'manual-model-id' }
      });
      const manualMultimodalSwitch = screen.getByRole('switch', {
        name: '多模态'
      });
      expect(manualMultimodalSwitch).toBeChecked();
      fireEvent.click(manualMultimodalSwitch);
      fireEvent.click(screen.getByRole('button', { name: /确\s*认/ }));
      await waitFor(() => {
        expect(screen.queryByText('新增 模型配置')).not.toBeInTheDocument();
      });
      fireEvent.click(screen.getByRole('switch', { name: '启用模型 2' }));

      previewModels.mockResolvedValueOnce({
        models: [
          {
            model_id: 'gpt-4.1-mini',
            display_name: 'gpt-4.1-mini',
            source: 'dynamic',
            supports_streaming: true,
            supports_tool_call: true,
            supports_multimodal: false,
            context_window: null,
            max_output_tokens: null,
            parameter_form: null,
            provider_metadata: {}
          }
        ],
        preview_token: 'preview-2',
        expires_at: '2026-04-22T13:00:00Z'
      });

      fireEvent.click(screen.getByRole('button', { name: /检\s*测/ }));

      await waitFor(() => {
        expect(previewModels).toHaveBeenCalledTimes(2);
      });
      expect(screen.getAllByText('gpt-4o-mini').length).toBeGreaterThanOrEqual(
        1
      );
      expect(screen.getByText('manual-model-id')).toBeInTheDocument();

      fireEvent.mouseDown(screen.getByRole('combobox', { name: '缓存模型' }));
      expect(await screen.findByText('gpt-4.1-mini')).toBeInTheDocument();

      fireEvent.click(screen.getByRole('button', { name: /保\s*存/ }));

      await waitFor(() => {
        expect(submit).toHaveBeenCalledWith({
          display_name: 'OpenAI Production',
          config: expectedConfig,
          configured_models: [
            {
              model_id: 'gpt-4o-mini',
              enabled: false,
              context_window_override_tokens: null,
              supports_multimodal: false,
              pricing_provider_code: 'openai',
              pricing_model_id: 'gpt-4o'
            },
            {
              model_id: 'manual-model-id',
              enabled: false,
              context_window_override_tokens: null,
              supports_multimodal: false,
              pricing_provider_code: 'zero',
              pricing_model_id: 'any'
            }
          ],
          included_in_main: true,
          preview_token: 'preview-2'
        });
      });
      expect(previewModels).toHaveBeenNthCalledWith(2, expectedConfig);
    }
  );

  test(
    'hydrates included_in_main from the instance in edit mode and submits it back unchanged',
    { timeout: 15000 },
    async () => {
      const submit = vi.fn().mockResolvedValue(undefined);
      const instance = {
        ...buildSettingsModelProviderInstances()[1],
        included_in_main: false
      };

      render(
        <ModelProviderInstanceDrawer
          open
          mode="edit"
          catalogEntry={modelProviderCatalogEntries[0]}
          instance={instance}
          cachedModelCatalog={null}
          defaultIncludedInMain={true}
          submitting={false}
          onClose={() => undefined}
          onSubmit={submit}
          onPreviewModels={async () => ({
            models: [],
            preview_token: 'preview-1',
            expires_at: '2026-04-22T12:00:00Z'
          })}
          onRevealSecret={async () => 'backup-secret'}
          onAuthenticate={unsupportedAuthentication}
        />
      );

      expect(await screen.findByText('编辑 API 密钥配置')).toBeInTheDocument();
      expect(
        screen.getByRole('switch', { name: '注入主实例' })
      ).not.toBeChecked();

      fireEvent.click(screen.getByRole('button', { name: /保\s*存/ }));

      await waitFor(() => {
        expect(submit).toHaveBeenCalledWith(
          expect.objectContaining({
            display_name: 'OpenAI Backup',
            included_in_main: false
          })
        );
      });
    }
  );

  test(
    'parses create-mode context overrides into numeric payloads and blocks invalid values',
    { timeout: 15000 },
    async () => {
      const submit = vi.fn().mockResolvedValue(undefined);

      render(
        <ModelProviderInstanceDrawer
          open
          mode="create"
          catalogEntry={modelProviderCatalogEntries[0]}
          instance={null}
          cachedModelCatalog={null}
          defaultIncludedInMain={true}
          submitting={false}
          onClose={() => undefined}
          onSubmit={submit}
          onPreviewModels={async () => ({
            models: [],
            preview_token: 'preview-1',
            expires_at: '2026-04-22T12:00:00Z'
          })}
          onRevealSecret={async () => 'super-secret'}
          onAuthenticate={unsupportedAuthentication}
        />
      );

      fireEvent.change(await screen.findByLabelText('API Endpoint'), {
        target: { value: 'https://api.openai.com/v1' }
      });
      fireEvent.change(screen.getByLabelText('API Key'), {
        target: { value: 'super-secret' }
      });
      fireEvent.change(screen.getByLabelText('名称'), {
        target: { value: 'OpenAI Draft' }
      });
      fireEvent.click(screen.getByRole('button', { name: '新增' }));
      fireEvent.change(await screen.findByLabelText('模型 ID'), {
        target: { value: 'gpt-4o-mini' }
      });
      fireEvent.change(screen.getByLabelText('上下文'), {
        target: { value: 'abc' }
      });

      fireEvent.click(screen.getByRole('button', { name: /确\s*认/ }));

      await waitFor(() => {
        expect(submit).not.toHaveBeenCalled();
        expect(
          screen.getByText(MODEL_CONTEXT_WINDOW_VALIDATION_MESSAGE)
        ).toBeInTheDocument();
      });

      fireEvent.change(screen.getByLabelText('上下文'), {
        target: { value: '200K' }
      });
      fireEvent.click(screen.getByRole('button', { name: /确\s*认/ }));
      await waitFor(() => {
        expect(screen.queryByText('新增 模型配置')).not.toBeInTheDocument();
      });
      fireEvent.click(screen.getByRole('switch', { name: '启用多模态模型 1' }));
      fireEvent.click(screen.getByRole('button', { name: /保\s*存/ }));

      await waitFor(() => {
        expect(submit).toHaveBeenCalledWith({
          display_name: 'OpenAI Draft',
          config: {
            base_url: 'https://api.openai.com/v1',
            api_key: 'super-secret'
          },
          configured_models: [
            {
              model_id: 'gpt-4o-mini',
              enabled: true,
              context_window_override_tokens: 200000,
              supports_multimodal: true,
              pricing_provider_code: 'zero',
              pricing_model_id: 'any'
            }
          ],
          included_in_main: true,
          preview_token: undefined
        });
      });
    }
  );

  test(
    'rehydrates formatted edit-mode context overrides and submits null after clearing',
    { timeout: 15000 },
    async () => {
      const submit = vi.fn().mockResolvedValue(undefined);
      const instance = {
        ...buildSettingsModelProviderInstances()[0],
        configured_models: [
          {
            model_id: 'gpt-4o-mini',
            enabled: true,
            context_window_override_tokens: 16000,
            supports_multimodal: true,
            pricing_provider_code: 'zero',
            pricing_model_id: 'any'
          }
        ]
      };

      render(
        <ModelProviderInstanceDrawer
          open
          mode="edit"
          catalogEntry={modelProviderCatalogEntries[0]}
          instance={instance}
          cachedModelCatalog={null}
          defaultIncludedInMain={true}
          submitting={false}
          onClose={() => undefined}
          onSubmit={submit}
          onPreviewModels={async () => ({
            models: [],
            preview_token: 'preview-1',
            expires_at: '2026-04-22T12:00:00Z'
          })}
          onRevealSecret={async () => 'super-secret'}
          onAuthenticate={unsupportedAuthentication}
        />
      );

      fireEvent.click(
        await screen.findByRole('button', { name: '编辑模型 1' })
      );
      expect(screen.getByLabelText('上下文')).toHaveValue('16K');
      const multimodalSwitch = screen.getByRole('switch', {
        name: '多模态'
      });
      const enabledSwitch = screen.getByRole('switch', { name: '启用' });
      expect(multimodalSwitch).toBeChecked();
      expect(enabledSwitch).toBeChecked();
      fireEvent.click(multimodalSwitch);
      fireEvent.click(enabledSwitch);

      fireEvent.change(screen.getByLabelText('上下文'), {
        target: { value: '' }
      });
      fireEvent.click(screen.getByRole('button', { name: /确\s*认/ }));
      await waitFor(() => {
        expect(screen.queryByText('编辑 模型配置')).not.toBeInTheDocument();
      });
      fireEvent.click(screen.getByRole('button', { name: /保\s*存/ }));

      await waitFor(() => {
        expect(submit).toHaveBeenCalledWith(
          expect.objectContaining({
            configured_models: [
              {
                model_id: 'gpt-4o-mini',
                enabled: false,
                context_window_override_tokens: null,
                supports_multimodal: false,
                pricing_provider_code: 'zero',
                pricing_model_id: 'any'
              }
            ]
          })
        );
      });
    }
  );

  test('AC-002 creates a draft before starting provider-owned callback authorization', async () => {
    const createDraft = vi.fn().mockResolvedValue({
      instance: buildSettingsModelProviderInstances()[0],
      status: 'pending',
      message: null,
      user_action: {
        kind: 'paste_callback_url',
        open_url: 'https://auth.openai.example/authorize',
        user_code: null,
        expires_at: '2026-08-20T10:10:00Z',
        poll_interval_seconds: null,
        prompt: 'Authorize this draft.'
      }
    });
    const catalogEntry = {
      ...modelProviderCatalogEntries[0],
      auth: {
        actions: [
          {
            code: 'pkce_callback',
            label: '生成授权链接',
            user_action_kinds: ['paste_callback_url']
          }
        ]
      }
    };

    render(
      <ModelProviderInstanceDrawer
        open
        mode="create"
        catalogEntry={catalogEntry}
        instance={null}
        cachedModelCatalog={null}
        defaultIncludedInMain={true}
        submitting={false}
        onClose={() => undefined}
        onSubmit={async () => undefined}
        onPreviewModels={async () => ({
          models: [],
          preview_token: 'preview-1',
          expires_at: '2026-04-22T12:00:00Z'
        })}
        onRevealSecret={async () => 'super-secret'}
        onAuthenticate={unsupportedAuthentication}
        onCreateDraft={createDraft}
      />
    );

    fireEvent.change(await screen.findByLabelText('API Endpoint'), {
      target: { value: 'https://api.openai.com/v1' }
    });
    fireEvent.change(screen.getByLabelText('API Key'), {
      target: { value: 'super-secret' }
    });
    fireEvent.change(screen.getByLabelText('名称'), {
      target: { value: 'ChatGPT Codex Draft' }
    });
    fireEvent.click(screen.getByRole('button', { name: '生成授权链接' }));

    await waitFor(() => {
      expect(createDraft).toHaveBeenCalledWith({
        display_name: 'ChatGPT Codex Draft',
        included_in_main: true,
        config: {
          base_url: 'https://api.openai.com/v1',
          api_key: 'super-secret'
        },
        operation: { type: 'begin', action: 'pkce_callback' }
      });
    });
    expect(
      await screen.findByRole('link', {
        name: /打开授权页面|Open authorization page/
      })
    ).toHaveAttribute('href', 'https://auth.openai.example/authorize');
  });

  test('progressively loads pricing organizations and models only after opening the model config modal', async () => {
    const submit = vi.fn().mockResolvedValue(undefined);

    render(
      <ModelProviderInstanceDrawer
        open
        mode="create"
        catalogEntry={modelProviderCatalogEntries[0]}
        instance={null}
        cachedModelCatalog={null}
        defaultIncludedInMain={true}
        submitting={false}
        onClose={() => undefined}
        onSubmit={submit}
        onPreviewModels={async () => ({
          models: [],
          preview_token: 'preview-1',
          expires_at: '2026-04-22T12:00:00Z'
        })}
        onRevealSecret={async () => 'super-secret'}
        onAuthenticate={unsupportedAuthentication}
      />
    );

    expect(await screen.findByLabelText('API Endpoint')).toBeInTheDocument();
    expect(listSettingsPricingTargetsSpy).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: '新增' }));
    expect(await screen.findByLabelText('模型 ID')).toBeInTheDocument();

    await waitFor(() => {
      expect(listSettingsPricingTargetsSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_code: 'zero',
          selected_model_id: 'any',
          page: 1,
          page_size: 50
        })
      );
    });

    // Switch organization to openai -> Stage 2 loads only openai models
    const providerSelect = screen.getByRole('combobox', { name: '厂家 Code' });
    fireEvent.mouseDown(providerSelect);
    fireEvent.click(await screen.findByTitle('openai'));

    await waitFor(() => {
      expect(listSettingsPricingTargetsSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_code: 'openai',
          page: 1,
          page_size: 50
        })
      );
    });

    const modelSelect = screen.getByRole('combobox', { name: '上游模型 ID' });
    fireEvent.mouseDown(modelSelect);
    fireEvent.click(await screen.findByTitle('gpt-4o'));
    await waitFor(() =>
      expect(listSettingsPricingTargetsSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          provider_code: 'openai',
          selected_model_id: 'gpt-4o',
          page: 1
        })
      )
    );

    expect(await screen.findByText('1M / 2.50$')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('模型 ID'), {
      target: { value: 'custom-gpt-4o' }
    });
    fireEvent.click(screen.getByRole('button', { name: /确\s*认/ }));

    await waitFor(() => {
      expect(screen.queryByText('新增 模型配置')).not.toBeInTheDocument();
    });
    expect(screen.getByText('openai / gpt-4o')).toBeInTheDocument();
  });
});
