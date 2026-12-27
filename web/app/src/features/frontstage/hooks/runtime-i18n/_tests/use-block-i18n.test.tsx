import { ApiClientError } from '@1flowbase/api-client';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { I18nextProvider } from 'react-i18next';
import type { PropsWithChildren } from 'react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { appI18n } from '../../../../../shared/i18n/app-i18n';
import { resetAuthStore, useAuthStore } from '../../../../../state/auth-store';
import { fetchFrontstageRuntimeI18nCatalog } from '../../../api/runtime-i18n';
import { useBlockI18n } from '../use-block-i18n';

vi.mock('../../../api/runtime-i18n', () => ({
  fetchFrontstageRuntimeI18nCatalog: vi.fn()
}));
const fetchCatalog = vi.mocked(fetchFrontstageRuntimeI18nCatalog);

beforeEach(async () => {
  fetchCatalog.mockReset();
  resetAuthStore();
  useAuthStore.setState({
    sessionStatus: 'authenticated',
    actor: {
      id: 'user-1',
      current_workspace_id: 'workspace-1'
    } as NonNullable<ReturnType<typeof useAuthStore.getState>['actor']>
  });
  await appI18n.changeLanguage('zh_Hans');
});
afterEach(async () => {
  try {
    await waitFor(() => expect(client.isFetching()).toBe(0));
  } finally {
    cleanup();
    client.clear();
    await act(async () => {
      resetAuthStore();
    });
  }
});

function wrapper({ children }: PropsWithChildren) {
  return (
    <I18nextProvider i18n={appI18n}>
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    </I18nextProvider>
  );
}
let client: QueryClient;
beforeEach(() => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
});
const catalog = (locale: string, Account: string) => ({
  locale,
  messages: { Account },
  catalog_revision: 1,
  digest: locale
});

test('loads once for multiple blocks and changes locale without exposing the previous catalog', async () => {
  fetchCatalog.mockResolvedValueOnce(catalog('zh_Hans', '账号'));
  let resolveEnglish!: (value: ReturnType<typeof catalog>) => void;
  const english = new Promise<ReturnType<typeof catalog>>((resolve) => {
    resolveEnglish = resolve;
  });
  fetchCatalog.mockImplementationOnce(() => english);
  const { result } = renderHook(
    () => [
      useBlockI18n('workspace-1', true),
      useBlockI18n('workspace-1', true)
    ],
    { wrapper }
  );
  await waitFor(() => expect(result.current[0].t('Account')).toBe('账号'));
  expect(fetchCatalog).toHaveBeenCalledTimes(1);
  await act(() => appI18n.changeLanguage('en_US'));
  expect(result.current[0].locale).toBe('en_US');
  expect(result.current[0].status).toBe('loading');
  expect(result.current[0].t('Account')).toBe('Account');
  await act(async () => resolveEnglish(catalog('en_US', 'Account')));
  await waitFor(() => expect(result.current[0].status).toBe('ready'));
  expect(fetchCatalog).toHaveBeenCalledTimes(2);
  await act(() => appI18n.changeLanguage('zh_Hans'));
  expect(result.current[0].t('Account')).toBe('账号');
  expect(fetchCatalog).toHaveBeenCalledTimes(2);
});

test('denied fetch becomes error and never uses another identity catalog', async () => {
  fetchCatalog.mockResolvedValueOnce(catalog('zh_Hans', '账号'));
  const { result } = renderHook(() => useBlockI18n('workspace-1', true), {
    wrapper
  });
  await waitFor(() => expect(result.current.status).toBe('ready'));
  fetchCatalog.mockRejectedValueOnce(new Error('Forbidden'));
  await act(async () => {
    useAuthStore.setState({
      actor: { ...useAuthStore.getState().actor!, id: 'user-2' }
    });
  });
  expect(result.current.t('Account')).toBe('Account');
  await waitFor(() => expect(result.current.status).toBe('error'));
  await act(async () => {
    useAuthStore.getState().setAnonymous();
  });
  expect(result.current.t('Account')).toBe('Account');
});

test('inactive or mismatched workspace does not fetch', () => {
  const { result, rerender } = renderHook(
    ({ workspace, active }) => useBlockI18n(workspace, active),
    {
      wrapper,
      initialProps: { workspace: 'workspace-1', active: false }
    }
  );
  rerender({ workspace: 'workspace-2', active: true });
  expect(fetchCatalog).not.toHaveBeenCalled();
  expect(result.current.status).toBe('loading');
});

test.each([
  [new TypeError('Failed to fetch'), '账号'],
  [new ApiClientError({ status: 503, message: 'Unavailable' }), '账号'],
  [new ApiClientError({ status: 403, message: 'Forbidden' }), 'Account'],
  [new Error('Wrong locale'), 'Account']
] as const)(
  'handles a same-scope catalog refresh failure: %s',
  async (error, expected) => {
    fetchCatalog.mockResolvedValueOnce(catalog('zh_Hans', '账号'));
    const { result } = renderHook(() => useBlockI18n('workspace-1', true), {
      wrapper
    });
    await waitFor(() => expect(result.current.t('Account')).toBe('账号'));
    fetchCatalog.mockRejectedValueOnce(error);
    await act(() => client.invalidateQueries());
    await waitFor(() => expect(result.current.status).toBe('error'));
    expect(result.current.t('Account')).toBe(expected);
    // A later outage must not resurrect a snapshot that was already rejected.
    fetchCatalog.mockRejectedValueOnce(new TypeError('Offline'));
    await act(() => client.invalidateQueries());
    await waitFor(() => expect(client.isFetching()).toBe(0));
    expect(result.current.t('Account')).toBe(expected);
    fetchCatalog.mockResolvedValueOnce(catalog('zh_Hans', '用户账号'));
    await act(() => client.invalidateQueries());
    await waitFor(() => expect(result.current.t('Account')).toBe('用户账号'));
  }
);
