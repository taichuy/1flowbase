import { Form } from 'antd';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { ProviderEndpoint } from '../ProviderEndpoint';
import { previewEndpoint } from '../preview-endpoint';

test('switch changes the preview, not the input, and submits a boolean', async () => {
  const submit = vi.fn();
  render(
    <Form
      initialValues={{
        config: { base_url: 'https://example.org/v1/', full_url: false }
      }}
      onFinish={submit}
    >
      <ProviderEndpoint
        label="API Endpoint"
        protocol="openai_responses"
        required
      />
      <button type="submit">Save</button>
    </Form>
  );
  const preview = await screen.findByText('https://example.org/v1/responses');
  expect(preview.parentElement?.textContent).toBe(
    'https://example.org/v1/responses'
  );
  const input = screen.getByRole('textbox');
  const raw = 'https://proxy.test/custom/?x=1';
  fireEvent.change(input, { target: { value: raw } });
  await screen.findByText('https://proxy.test/custom/responses?x=1');
  fireEvent.click(screen.getByRole('switch'));
  expect((await screen.findByText(raw)).parentElement?.textContent).toBe(raw);
  fireEvent.click(screen.getByText('Save'));
  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      config: { base_url: raw, full_url: true }
    })
  );
});

test('protocol examples preserve prefixes, queries and version parameters', () => {
  const base = 'https://example.org';
  expect(previewEndpoint(base, 'anthropic_messages', false)).toBe(
    base + '/v1/messages'
  );
  expect(previewEndpoint(base, 'gemini', false)).toBe(
    base + '/v1beta/models/{model}:streamGenerateContent?alt=sse'
  );
  expect(
    previewEndpoint(
      base + '/compatible-mode/v1/',
      'aliyun_bailian',
      false,
      'openai_chat'
    )
  ).toBe(base + '/compatible-mode/v1/chat/completions');
  expect(
    previewEndpoint(base, 'aliyun_bailian', false, 'anthropic_messages')
  ).toBe(base + '/apps/anthropic/v1/messages');
  expect(
    previewEndpoint(
      base + '/v1/chat/completions',
      'openai_compatible',
      false,
      undefined,
      '2025',
      true
    )
  ).toBe(base + '/v1/chat/completions?api-version=2025');
  expect(previewEndpoint('bad', 'gemini', true)).toBeNull();
});
