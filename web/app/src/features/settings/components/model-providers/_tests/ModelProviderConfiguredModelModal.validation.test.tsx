import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import * as billingApi from '../../../api/billing';
import { ModelProviderConfiguredModelModal } from '../ModelProviderConfiguredModelModal';

test('reports invalid model ID before the missing pricing selection', async () => {
  vi.spyOn(billingApi, 'listSettingsPricingTargets').mockResolvedValue({
    providers: [],
    providers_total_count: 0,
    items: [],
    total_count: 0,
    page: 1,
    page_size: 50,
    selected_target: null
  });
  const save = vi.fn();
  render(
    <ModelProviderConfiguredModelModal
      open
      editing={false}
      initialValue={{
        model_id: 'duplicate',
        context_window_input: '',
        supports_multimodal: false,
        enabled: true,
        pricing_provider_code: '',
        pricing_model_id: ''
      }}
      modelIds={[]}
      reservedModelIds={['duplicate']}
      onCancel={vi.fn()}
      onSave={save}
    />
  );

  const confirm = screen.getByRole('button', { name: /确\s*认/ });
  fireEvent.click(confirm);
  expect(await screen.findByText('模型 ID 已存在')).toBeInTheDocument();
  expect(screen.queryByText('请选择一项计费规则')).not.toBeInTheDocument();

  fireEvent.change(screen.getByLabelText('模型 ID'), { target: { value: 'new-model' } });
  fireEvent.click(confirm);
  expect(await screen.findByText('请选择一项计费规则')).toBeInTheDocument();
  await waitFor(() => expect(screen.queryByText('模型 ID 已存在')).not.toBeInTheDocument());
  expect(save).not.toHaveBeenCalled();
});
