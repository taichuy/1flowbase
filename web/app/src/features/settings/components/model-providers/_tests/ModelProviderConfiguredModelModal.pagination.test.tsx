import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { buildSettingsModelProviderOptions } from '../../../_tests/model-provider-test-fixtures';
import * as billingApi from '../../../api/billing';
import { ModelProviderConfiguredModelModal } from '../ModelProviderConfiguredModelModal';

function scrollToPopupEnd(input: HTMLElement) {
  const listbox = document.getElementById(input.getAttribute('aria-controls')!);
  const holder = listbox
    ?.closest('.ant-select-dropdown')
    ?.querySelector<HTMLElement>('.ant-select-dropdown-list-holder');
  if (!holder) throw new Error('Pricing picker scroll holder is missing');
  // jsdom does not lay out the virtual list.
  Object.defineProperties(holder, {
    offsetHeight: { configurable: true, value: 200 },
    scrollHeight: { configurable: true, value: 201 }
  });
  fireEvent.scroll(holder, { target: { scrollTop: 1 } });
}

test.each([
  [
    '厂家 Code',
    'provider',
    { provider_query: undefined },
    { provider_query: '51' }
  ],
  [
    '上游模型 ID',
    'model',
    { provider_code: 'provider-01' },
    { upstream_model_id: '51' }
  ]
] as const)(
  'pages pricing picker %s and restarts its search at page one',
  async (label, prefix, pageCriteria, searchCriteria) => {
    const [target] = buildSettingsModelProviderOptions().pricing_targets;
    if (!target) throw new Error('Pricing target fixture is missing');
    const ids = Array.from({ length: 51 }, (_, i) =>
      String(i + 1).padStart(2, '0')
    );
    const list = vi.spyOn(billingApi, 'listSettingsPricingTargets');
    list.mockImplementation(
      async ({
        provider_code,
        page = 1,
        page_size = 50,
        provider_query,
        upstream_model_id
      } = {}) => {
        const codes = ids
          .map((id) => `provider-${id}`)
          .filter((code) => code.includes(provider_query ?? ''));
        const models = ids
          .map((id) => `model-${id}`)
          .filter((id) => id.includes(upstream_model_id ?? ''));
        const offset = (page - 1) * page_size;
        return {
          providers: provider_code
            ? []
            : codes.slice(offset, offset + page_size).map((code) => ({
                provider_code: code,
                model_count: 51
              })),
          providers_total_count: provider_code ? 0 : codes.length,
          items: provider_code
            ? models.slice(offset, offset + page_size).map((id) => ({
                ...target,
                provider_code,
                upstream_model_id: id
              }))
            : [],
          total_count: provider_code ? models.length : 0,
          page,
          page_size,
          selected_target: null
        };
      }
    );

    try {
      render(
        <ModelProviderConfiguredModelModal
          open
          editing={false}
          initialValue={{
            model_id: 'configured',
            context_window_input: '',
            supports_multimodal: false,
            enabled: true,
            pricing_provider_code: 'provider-01',
            pricing_model_id: ''
          }}
          modelIds={[]}
          reservedModelIds={[]}
          onCancel={vi.fn()}
          onSave={vi.fn()}
        />
      );

      const input = screen.getByRole('combobox', { name: label });
      fireEvent.mouseDown(input);
      expect(await screen.findByTitle(`${prefix}-02`)).toBeInTheDocument();
      expect(screen.queryByTitle(`${prefix}-51`)).not.toBeInTheDocument();
      await waitFor(() => {
        expect(input).toHaveAttribute('aria-expanded', 'true');
        expect(input.closest('.ant-select')).not.toHaveClass(
          'ant-select-loading'
        );
      });
      scrollToPopupEnd(input);
      await waitFor(() => {
        expect(list).toHaveBeenCalledWith(
          expect.objectContaining({ ...pageCriteria, page: 2, page_size: 50 })
        );
      });
      fireEvent.change(input, { target: { value: '51' } });
      await waitFor(() => {
        expect(list).toHaveBeenCalledWith(
          expect.objectContaining({
            ...pageCriteria,
            ...searchCriteria,
            page: 1,
            page_size: 50
          })
        );
        expect(screen.getByTitle(`${prefix}-51`)).toBeInTheDocument();
        expect(screen.queryByTitle(`${prefix}-02`)).not.toBeInTheDocument();
      });
    } finally {
      list.mockRestore();
    }
  }
);
