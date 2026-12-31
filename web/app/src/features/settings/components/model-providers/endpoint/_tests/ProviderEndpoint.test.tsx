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
        endpoint_preview={{ template: '{+base_url}/responses' }}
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

test('plugin paths are declarative; absent metadata never guesses a protocol', () => {
  const base = 'https://example.org';
  expect(previewEndpoint(base, undefined, false)).toBeUndefined();
  expect(previewEndpoint('bad', undefined, true)).toBeNull();
  const spec = {
    template: '{+base_url}/models/{model}:stream',
    protocols: {
      custom: { prefix: '/api', template: '{+base_url}{+prefix}/invoke' }
    },
    query_defaults: { alt: 'sse' }
  };
  expect(previewEndpoint(base, spec, false)).toBe(
    base + '/models/{model}:stream?alt=sse'
  );
  expect(previewEndpoint(base + '/api/?alt=x', spec, false, 'custom')).toBe(
    base + '/api/invoke?alt=x'
  );
  expect(previewEndpoint(base + '/fixed', spec, true)).toBe(
    base + '/fixed?alt=sse'
  );
  expect(
    previewEndpoint(
      base + '/api',
      { prefix: '/api', template: '{+base_url}{+prefix}/invoke' },
      false
    )
  ).toBe(base + '/api/invoke');
  const versioned = {
    template: '{+base_url}/invoke',
    normalize_chat_path: true,
    version_query: 'api-version'
  };
  expect(
    previewEndpoint(base + '/v1/INVOKE/', versioned, false, undefined, '2025')
  ).toBe(base + '/v1/invoke?api-version=2025');
  expect(
    previewEndpoint(
      base + '?API-Version=old',
      versioned,
      true,
      undefined,
      'new'
    )
  ).toBe(base + '/?API-Version=old');
});

test('templates cannot select an authority or interpolate configuration secrets', () => {
  for (const template of [
    'https://other.test/',
    '{+base_url}/{api_key}',
    '{+base_url}/../other'
  ]) {
    expect(
      previewEndpoint('https://example.org/v1', { template }, false)
    ).toBeUndefined();
  }
});
