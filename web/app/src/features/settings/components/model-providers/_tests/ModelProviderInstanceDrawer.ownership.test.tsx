import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, test, vi } from 'vitest';

import { useAuthStore } from '../../../../../state/auth-store';
import {
  modelProviderCatalogEntries,
  primaryContractProviderModels
} from '../../../../../test/model-provider-contract-fixtures';
import { buildSettingsModelProviderInstances } from '../../../_tests/model-provider-test-fixtures';
import { ModelProviderInstanceDrawer } from '../ModelProviderInstanceDrawer';
import type { AuthenticationResult, ModelProviderInstanceDrawerProps } from '../model-provider-instance-config';

const catalog = {
  ...modelProviderCatalogEntries[0],
  form_schema: [],
  operational_capabilities: ['list_models', 'validate_config'],
  auth: { actions: [{ code: 'callback', label: 'Begin authorization', user_action_kinds: ['paste_callback_url'] }] }
};
const otherCatalog = { ...catalog, provider_code: 'other-provider', display_name: 'Other provider' };
const [first, second] = buildSettingsModelProviderInstances();
const preview = (token: string) => ({
  models: [primaryContractProviderModels[0]],
  preview_token: token,
  expires_at: '2027-01-01T00:00:00Z'
});
type Preview = ReturnType<typeof preview>;

function pendingAuthorization(instance: AuthenticationResult['instance'], prompt: string): AuthenticationResult {
  return {
    instance,
    status: 'pending',
    message: null,
    user_action: {
      kind: 'paste_callback_url',
      open_url: null,
      user_code: null,
      expires_at: null,
      poll_interval_seconds: 1,
      prompt
    }
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}

function mountDrawer(overrides: Partial<ModelProviderInstanceDrawerProps> = {}) {
  const onSubmit = vi.fn(async () => {});
  const props: ModelProviderInstanceDrawerProps = {
    open: true,
    mode: 'create',
    catalogEntry: catalog,
    instance: null,
    cachedModelCatalog: null,
    defaultIncludedInMain: true,
    submitting: false,
    onClose: vi.fn(),
    onSubmit,
    onPreviewModels: vi.fn(async () => preview('current-token')),
    onRevealSecret: vi.fn(async () => ''),
    onAuthenticate: vi.fn(async () => pendingAuthorization(first, 'First authorization')),
    ...overrides
  };
  const view = render(<ModelProviderInstanceDrawer {...props} />);
  return {
    update: (changes: Partial<ModelProviderInstanceDrawerProps>) => {
      Object.assign(props, changes);
      view.rerender(<ModelProviderInstanceDrawer {...props} />);
    },
    onSubmit
  };
}

const detect = () => fireEvent.click(screen.getByRole('button', { name: /检\s*测/ }));
const begin = () => fireEvent.click(screen.getByRole('button', { name: 'Begin authorization' }));
const save = () => fireEvent.click(screen.getByRole('button', { name: /保\s*存/ }));

beforeEach(() => {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'provider-drawer-ownership-fixture',
    actor: { id: 'root', account: 'root', effective_display_role: 'root', current_workspace_id: 'workspace' },
    me: null
  });
});

test('a provider switch retires an in-flight preview even when the installation ID is unchanged', async () => {
  const firstPreview = deferred<Preview>();
  const nextPreview = deferred<Preview>();
  const loadFirst = vi.fn(() => firstPreview.promise);
  const loadNext = vi.fn(() => nextPreview.promise);
  const { update, onSubmit } = mountDrawer({ onPreviewModels: loadFirst });
  fireEvent.change(screen.getByLabelText('名称'), { target: { value: 'Old unsaved name' } });
  update({ catalogEntry: { ...catalog } });
  expect(screen.getByLabelText('名称')).toHaveValue('Old unsaved name');
  detect();
  await waitFor(() => expect(loadFirst).toHaveBeenCalledTimes(1));

  update({ catalogEntry: otherCatalog, onPreviewModels: loadNext });
  detect();
  await waitFor(() => expect(loadNext).toHaveBeenCalledTimes(1));
  await act(async () => firstPreview.resolve(preview('foreign-token')));
  expect(screen.getByRole('button', { name: /检\s*测/ })).toHaveClass('ant-btn-loading');
  save();
  await waitFor(() => expect(onSubmit).toHaveBeenLastCalledWith(expect.objectContaining({
    display_name: otherCatalog.display_name,
    preview_token: undefined
  })));

  await act(async () => nextPreview.resolve(preview('current-token')));
  save();
  await waitFor(() => expect(onSubmit).toHaveBeenLastCalledWith(expect.objectContaining({ preview_token: 'current-token' })));
});

test('editing configuration retires a preview of the previous values', async () => {
  const result = deferred<Preview>();
  const loadPreview = vi.fn(() => result.promise);
  const { onSubmit } = mountDrawer({
    catalogEntry: { ...catalog, form_schema: modelProviderCatalogEntries[0].form_schema },
    onPreviewModels: loadPreview
  });
  fireEvent.change(screen.getByLabelText('API Endpoint'), { target: { value: 'https://original.example/v1' } });
  fireEvent.change(screen.getByLabelText('API Key'), { target: { value: 'fixture-key' } });
  detect();
  await waitFor(() => expect(loadPreview).toHaveBeenCalledTimes(1));
  fireEvent.change(screen.getByLabelText('API Endpoint'), { target: { value: 'https://edited.example/v1' } });
  await act(async () => result.resolve(preview('outdated-config-token')));
  save();
  await waitFor(() => expect(onSubmit).toHaveBeenLastCalledWith(expect.objectContaining({
    config: expect.objectContaining({ base_url: 'https://edited.example/v1' }),
    preview_token: undefined
  })));
});

test.each(['resolve', 'reject'] as const)('changing selected instance ignores a late auth %s', async (outcome) => {
  const result = deferred<AuthenticationResult>();
  const oldAuth = vi.fn(() => result.promise);
  const currentAuth = vi.fn(async () => pendingAuthorization(second, 'Current authorization'));
  const { update } = mountDrawer({ mode: 'edit', instance: first, onAuthenticate: oldAuth });
  begin();
  expect(oldAuth).toHaveBeenCalledTimes(1);

  update({ instance: second, onAuthenticate: currentAuth });
  await act(async () => {
    if (outcome === 'resolve') result.resolve(pendingAuthorization(first, 'Foreign authorization'));
    else result.reject(new Error('Foreign authentication error'));
  });
  expect(screen.queryByText(/Foreign (authorization|authentication error)/)).not.toBeInTheDocument();
  expect(currentAuth).not.toHaveBeenCalled();
  begin();
  expect(await screen.findByText('Current authorization')).toBeInTheDocument();
});

test.each([true, false])('draft begin accepts only the selected resource (matches: %s)', async (matches) => {
  const result = deferred<AuthenticationResult>();
  const createDraft = vi.fn(() => result.promise);
  const { update } = mountDrawer({ onCreateDraft: createDraft });
  begin();
  await waitFor(() => expect(createDraft).toHaveBeenCalledTimes(1));
  update({ instance: matches ? first : second });
  await act(async () => result.resolve(pendingAuthorization(first, 'Draft-owned authorization')));
  if (matches) expect(screen.getByText('Draft-owned authorization')).toBeInTheDocument();
  else expect(screen.queryByText('Draft-owned authorization')).not.toBeInTheDocument();
});

test('a console workspace switch retires the preview in flight for the previous workspace', async () => {
  const result = deferred<Preview>();
  const loadPreview = vi.fn(() => result.promise);
  const { onSubmit } = mountDrawer({ onPreviewModels: loadPreview });
  detect();
  await waitFor(() => expect(loadPreview).toHaveBeenCalledTimes(1));

  act(() => {
    const { actor, setAuthenticated } = useAuthStore.getState();
    setAuthenticated({
      csrfToken: 'provider-drawer-next-session',
      actor: { ...actor!, current_workspace_id: 'next-workspace' },
      me: null
    });
  });
  await act(async () => result.resolve(preview('foreign-workspace-token')));
  save();
  await waitFor(() => expect(onSubmit).toHaveBeenLastCalledWith(expect.objectContaining({
    preview_token: undefined
  })));
});

test('a response for another instance is not shown even in the same provider drawer', async () => {
  const authenticate = vi.fn(async () => pendingAuthorization(second, 'Foreign authorization'));
  mountDrawer({ mode: 'edit', instance: first, onAuthenticate: authenticate });
  await act(async () => begin());
  expect(authenticate).toHaveBeenCalledOnce();
  expect(screen.queryByText('Foreign authorization')).not.toBeInTheDocument();
});

test('a draft response arriving before the selected instance survives only its own handoff', async () => {
  const { update } = mountDrawer({
    onCreateDraft: vi.fn(async () => pendingAuthorization(first, 'Draft-owned authorization'))
  });
  begin();
  expect(await screen.findByText('Draft-owned authorization')).toBeInTheDocument();
  update({ instance: first });
  expect(screen.getByText('Draft-owned authorization')).toBeInTheDocument();
  update({ instance: second });
  expect(screen.queryByText('Draft-owned authorization')).not.toBeInTheDocument();
  update({ instance: first });
  expect(screen.queryByText('Draft-owned authorization')).not.toBeInTheDocument();
});

test('a late reveal cannot populate or reset the newly selected instance', async () => {
  const result = deferred<string>();
  const reveal = vi.fn(() => result.promise);
  const { update } = mountDrawer({
    mode: 'edit',
    catalogEntry: { ...catalog, form_schema: modelProviderCatalogEntries[0].form_schema },
    instance: first,
    onRevealSecret: reveal
  });
  const revealButton = () => screen.getByRole('button', { name: /显示\s*API Key/ });
  fireEvent.click(revealButton());
  expect(reveal).toHaveBeenCalledWith('api_key');
  update({ instance: second });
  await act(async () => result.resolve('other-instance-secret'));
  expect(screen.getByLabelText('API Key')).toHaveAttribute('readonly');
  expect(screen.getByLabelText('API Key')).not.toHaveValue('other-instance-secret');
  expect(revealButton()).not.toHaveClass('ant-btn-loading');
});
