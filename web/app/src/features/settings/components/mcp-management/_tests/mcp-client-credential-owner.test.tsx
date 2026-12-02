import type {
  ConsoleMcpClientCredential,
  ConsoleMcpInstance
} from '@1flowbase/api-client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor
} from '@testing-library/react';
import { App } from 'antd';
import { useLayoutEffect, type ReactNode } from 'react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { resetAuthStore, useAuthStore } from '../../../../../state/auth-store';
import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import { McpClientConfigurationModal } from '../McpClientConfigurationModal';

const api = vi.hoisted(() => ({
  fetchSettingsMcpClientCredential:
    vi.fn<(instanceId: string) => Promise<ConsoleMcpClientCredential>>(),
  saveSettingsMcpClientCredential:
    vi.fn<
      (
        instanceId: string,
        key: string,
        csrfToken: string
      ) => Promise<ConsoleMcpClientCredential>
    >(),
  deleteSettingsMcpClientCredential: vi.fn()
}));
vi.mock('../../../api/mcp-management', () => api);
vi.mock('../../../../../shared/code-block/monaco-runtime', () => ({
  loadMonacoEditorModule: async () => ({ default: () => null })
}));

function instance(id: string): ConsoleMcpInstance {
  return {
    id: `record-${id}`,
    instance_id: id,
    workspace_id: 'workspace-1',
    name: id,
    description_short: null,
    status: 'enabled',
    default_entry_path: '/',
    webmcp_exposure: 'disabled',
    managed_by: null,
    created_by: 'user-1',
    updated_by: 'user-1',
    created_at: '2026-07-06T00:00:00Z',
    updated_at: '2026-07-06T00:00:00Z',
    llm_tool_registration: { prefix: id, tools: [] }
  };
}

const a = instance('instance-a');
const b = instance('instance-b');
const cacheKey = (id: string) => [
  'settings',
  'mcp-management',
  'client-credential',
  id,
  JSON.stringify(['user-1', 'workspace-1', 'root', 'fixture-policy'])
];
const apiKeyInput = () => screen.getByLabelText<HTMLInputElement>('API Key');
const preview = () => screen.getByLabelText('完整 JSON 配置 JSON');

function deferredCredential() {
  let resolve!: (value: ConsoleMcpClientCredential) => void;
  const promise = new Promise<ConsoleMcpClientCredential>((accept) => {
    resolve = accept;
  });
  return { promise, resolve };
}

function CommitProbe({
  children,
  observe
}: {
  children: ReactNode;
  observe?: () => void;
}) {
  useLayoutEffect(() => {
    observe?.();
  }, [observe]);
  return children;
}

let client: QueryClient;
beforeEach(() => {
  api.fetchSettingsMcpClientCredential.mockReset();
  api.saveSettingsMcpClientCredential.mockReset();
  api.deleteSettingsMcpClientCredential.mockReset();
  client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
  });
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-fixture',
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
  seedAccessFixture([
    'mcp.client_credential.save',
    'mcp.client_credential.delete'
  ]);
});
afterEach(() => {
  cleanup();
  client.clear();
  resetAuthStore();
});

function modal(selected: ConsoleMcpInstance, observe?: () => void) {
  return (
    <QueryClientProvider client={client}>
      <App>
        <CommitProbe observe={observe}>
          <McpClientConfigurationModal instance={selected} onClose={() => {}} />
        </CommitProbe>
      </App>
    </QueryClientProvider>
  );
}

async function editKey(value: string) {
  await act(async () => {
    fireEvent.change(apiKeyInput(), { target: { value } });
  });
}

test.each(['manual-draft', ''])(
  'late saved credential preserves the edited draft %j',
  async (draft) => {
    const read = deferredCredential();
    api.fetchSettingsMcpClientCredential.mockReturnValueOnce(read.promise);
    render(modal(a));
    await screen.findByLabelText('API Key');
    await waitFor(() =>
      expect(api.fetchSettingsMcpClientCredential).toHaveBeenCalledWith(
        a.instance_id
      )
    );
    expect(client.getQueryState(cacheKey(a.instance_id))?.fetchStatus).toBe(
      'fetching'
    );
    await editKey('manual-draft');
    if (!draft) await editKey('');

    const restored = { saved: true, api_key: 'persisted-a' };
    await act(async () => {
      read.resolve(restored);
    });
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /清除认证$/u })).toBeEnabled();
    });
    expect(client.getQueryData(cacheKey(a.instance_id))).toEqual(restored);
    expect(apiKeyInput()).toHaveValue(draft);
    expect(preview()).toHaveTextContent(`Bearer ${draft || 'YOUR_API_TOKEN'}`);
  }
);

test('late save publishes the submitted A key without replacing the newer draft', async () => {
  const save = deferredCredential();
  api.fetchSettingsMcpClientCredential.mockResolvedValue({ saved: false });
  api.saveSettingsMcpClientCredential.mockReturnValueOnce(save.promise);
  render(modal(a));
  await screen.findByLabelText('API Key');
  await waitFor(() =>
    expect(client.getQueryData(cacheKey(a.instance_id))).toEqual({
      saved: false
    })
  );
  await editKey('submitted-a');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: /保存$/ }));
  });
  await waitFor(() => {
    expect(api.saveSettingsMcpClientCredential).toHaveBeenCalledExactlyOnceWith(
      a.instance_id,
      'submitted-a',
      'csrf-fixture'
    );
  });
  await editKey('newer-a');
  expect(preview()).toHaveTextContent('Bearer newer-a');
  expect(client.getQueryData(cacheKey(a.instance_id))).toEqual({
    saved: false
  });

  await act(async () => {
    save.resolve({ saved: true, api_key: 'submitted-a' });
  });
  await waitFor(() => expect(client.isMutating()).toBe(0));
  expect(client.getQueryData(cacheKey(a.instance_id))).toEqual({
    saved: true,
    api_key: 'submitted-a'
  });
  expect(apiKeyInput()).toHaveValue('newer-a');
  expect(preview()).toHaveTextContent('Bearer newer-a');
});

test('a direct A to B rerender never commits A credentials into the pending B modal', async () => {
  const readB = deferredCredential();
  api.fetchSettingsMcpClientCredential
    .mockResolvedValueOnce({ saved: true, api_key: 'persisted-a' })
    .mockReturnValueOnce(readB.promise);
  const view = render(modal(a));
  await waitFor(() => expect(apiKeyInput()).toHaveValue('persisted-a'));
  await editKey('draft-a');
  expect(preview()).toHaveTextContent('Bearer draft-a');
  expect(screen.getByRole('button', { name: /清除认证$/u })).toBeEnabled();

  let firstCommit:
    | { value: string | null; json: string; clearEnabled: boolean }
    | undefined;
  view.rerender(
    modal(b, () => {
      firstCommit ??= {
        value:
          screen.queryByLabelText<HTMLInputElement>('API Key')?.value ?? null,
        json: screen.queryByLabelText('完整 JSON 配置 JSON')?.textContent ?? '',
        clearEnabled:
          screen.queryByRole<HTMLButtonElement>('button', { name: /清除认证$/u })
            ?.disabled === false
      };
    })
  );
  await waitFor(() =>
    expect(api.fetchSettingsMcpClientCredential).toHaveBeenCalledWith(
      b.instance_id
    )
  );
  expect(client.getQueryState(cacheKey(b.instance_id))?.fetchStatus).toBe(
    'fetching'
  );
  expect(firstCommit).toBeDefined();
  expect(firstCommit?.value ?? '').toBe('');
  expect(firstCommit?.json).not.toMatch(/draft-a|persisted-a/);
  expect(firstCommit?.clearEnabled).toBe(false);
  expect(apiKeyInput()).toHaveValue('');
  expect(preview()).toHaveTextContent('/api/mcp/instance-b');
  expect(preview()).toHaveTextContent('Bearer YOUR_API_TOKEN');
  await act(async () => {
    readB.resolve({ saved: false });
  });
  await waitFor(() =>
    expect(client.getQueryData(cacheKey(b.instance_id))).toEqual({
      saved: false
    })
  );
  expect(apiKeyInput()).toHaveValue('');
});

test('accepted deletion preserves a newer draft and a retired read cannot restore the deleted credential', async () => {
  const retiredRead = deferredCredential();
  let finishDelete!: () => void;
  const deleted = new Promise<void>((resolve) => {
    finishDelete = resolve;
  });
  api.fetchSettingsMcpClientCredential
    .mockResolvedValueOnce({ saved: true, api_key: 'persisted-a' })
    .mockReturnValueOnce(retiredRead.promise);
  api.deleteSettingsMcpClientCredential.mockReturnValueOnce(deleted);
  render(modal(a));
  await waitFor(() => expect(apiKeyInput()).toHaveValue('persisted-a'));
  await act(async () => {
    void client.refetchQueries({ queryKey: cacheKey(a.instance_id), exact: true });
  });
  expect(client.getQueryState(cacheKey(a.instance_id))?.fetchStatus).toBe('fetching');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: /清除认证$/u }));
  });
  await waitFor(() => expect(api.deleteSettingsMcpClientCredential)
    .toHaveBeenCalledExactlyOnceWith(a.instance_id, 'csrf-fixture'));
  await editKey('newer-a');
  await act(async () => {
    finishDelete();
    await deleted;
  });
  await waitFor(() => expect(client.getQueryData(cacheKey(a.instance_id)))
    .toEqual({ saved: false }));
  await act(async () => {
    retiredRead.resolve({ saved: true, api_key: 'retired-credential' });
    await retiredRead.promise;
  });
  expect(apiKeyInput()).toHaveValue('newer-a');
  expect(client.getQueryData(cacheKey(a.instance_id))).toEqual({ saved: false });
  expect(screen.getByRole('button', { name: /清除认证$/u })).toBeDisabled();
});

test('a receipt cannot publish after the session changes during read cancellation', async () => {
  const save = deferredCredential();
  let releaseCancellation!: () => void;
  const cancellation = new Promise<void>((resolve) => {
    releaseCancellation = resolve;
  });
  const cancel = vi.spyOn(client, 'cancelQueries').mockImplementationOnce(() => cancellation);
  api.fetchSettingsMcpClientCredential.mockResolvedValue({ saved: false });
  api.saveSettingsMcpClientCredential.mockReturnValueOnce(save.promise);
  try {
    render(modal(a));
    await waitFor(() => expect(client.getQueryData(cacheKey(a.instance_id)))
      .toEqual({ saved: false }));
    await editKey('submitted-before-sign-out');
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /保存$/u }));
    });
    await act(async () => {
      save.resolve({ saved: true });
      await save.promise;
    });
    await waitFor(() => expect(cancel).toHaveBeenCalledWith({
      queryKey: cacheKey(a.instance_id), exact: true
    }));
    await act(async () => {
      useAuthStore.getState().setAnonymous();
      client.removeQueries({ queryKey: cacheKey(a.instance_id), exact: true });
      releaseCancellation();
      await cancellation;
    });
    await waitFor(() => expect(client.isMutating()).toBe(0));
    expect(client.getQueryData(cacheKey(a.instance_id))).toBeUndefined();
    expect(apiKeyInput()).toHaveValue('');
  } finally {
    cancel.mockRestore();
  }
});
