import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { expect, test } from 'vitest';

import { useAuthStore } from '../../../../../../state/auth-store';
import { seedAccessFixture } from '../../../../../../test/fixtures/console-access';
import { modelProviderCatalogEntries } from '../../../../../../test/model-provider-contract-fixtures';
import { buildSettingsModelProviderInstances } from '../../../../_tests/model-provider-test-fixtures';
import {
  authenticateAsModelProviderManager,
  modelProvidersApi,
  renderApp
} from '../../../../_tests/model-providers-page/instances-modal.fixtures';
import { modelProviderManagerOperations } from '../../../../_tests/model-providers-page/operation-permission-fixture';

const draft = { ...buildSettingsModelProviderInstances()[0]!, id: 'discardable-draft' };
const catalogEntry = {
  ...modelProviderCatalogEntries[0]!,
  form_schema: [],
  auth: { actions: [{ code: 'device_login', label: 'Sign in to the provider', user_action_kinds: ['device_code'] }] }
};
const cancelled = { instance: draft, status: 'cancelled', message: null, user_action: null };
const create = modelProvidersApi.createSettingsModelProviderInstance;
const authenticate = modelProvidersApi.authenticateSettingsModelProviderInstance;
const remove = modelProvidersApi.deleteSettingsModelProviderInstance;

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

async function beginDraft({ canDelete = true } = {}) {
  const post = deferred<typeof draft>();
  create.mockReturnValueOnce(post.promise);
  authenticate.mockResolvedValue(cancelled);
  remove.mockResolvedValue(undefined);
  modelProvidersApi.fetchSettingsModelProviderCatalog.mockResolvedValue([catalogEntry]);
  authenticateAsModelProviderManager();
  if (!canDelete) {
    seedAccessFixture(modelProviderManagerOperations.filter((op) => op !== 'model_providers.instances.delete'));
  }
  const view = renderApp('/settings/model-providers');
  const row = await screen.findByRole('row', { name: /OpenAI Compatible/ }, { timeout: 10_000 });
  fireEvent.click(within(row).getByRole('button', { name: '新增' }));
  const drawer = await screen.findByRole('dialog');
  const begin = await within(drawer).findByRole('button', { name: 'Sign in to the provider' });
  await waitFor(() => expect(begin).toBeEnabled());
  fireEvent.click(begin);
  await waitFor(() => expect(create).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ installation_id: draft.installation_id }), 'csrf-123'
  ));
  const cancel = () => fireEvent.click(within(drawer).getByRole('button', { name: /^取\s*消$/ }));
  return { post, drawer, cancel, unmount: view.unmount };
}

function rotateSession() {
  const { actor, me, setAuthenticated } = useAuthStore.getState();
  setAuthenticated({ actor: actor!, me, csrfToken: 'rotated-csrf' });
}

async function expectDrawerClosed() {
  await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
}

test('Cancel during POST retains the drawer and discards the committed ID once without beginning authorization', async () => {
  const { post, drawer, cancel } = await beginDraft();
  const deletion = deferred<void>();
  remove.mockReturnValueOnce(deletion.promise);
  cancel();
  cancel();
  expect.soft(drawer).toBeInTheDocument();
  expect(authenticate).not.toHaveBeenCalled();
  expect(remove).not.toHaveBeenCalled();

  await act(async () => { post.resolve(draft); });
  await waitFor(() => expect(remove).toHaveBeenCalledExactlyOnceWith(draft.id, 'csrf-123'));
  expect(authenticate).toHaveBeenCalledExactlyOnceWith(draft.id, { type: 'cancel' }, 'csrf-123');
  expect(drawer).toBeInTheDocument();
  cancel();
  fireEvent.click(within(drawer).getByRole('button', { name: /^保\s*存$/ }));
  await act(async () => { deletion.resolve(); });
  await expectDrawerClosed();
  expect(create).toHaveBeenCalledTimes(1);
  expect(remove).toHaveBeenCalledTimes(1);
});

test('Cancel cleans up an attached draft using its original session', async () => {
  const { post, cancel } = await beginDraft();
  await act(async () => { post.resolve(draft); });
  expect(authenticate).toHaveBeenCalledExactlyOnceWith(
    draft.id, { type: 'begin', action: 'device_login' }, 'csrf-123'
  );
  cancel();
  await expectDrawerClosed();
  expect(authenticate).toHaveBeenLastCalledWith(draft.id, { type: 'cancel' }, 'csrf-123');
  expect(remove).toHaveBeenCalledExactlyOnceWith(draft.id, 'csrf-123');
});

test('an attached draft cannot be discarded with a replacement session', async () => {
  const { post, cancel } = await beginDraft();
  await act(async () => { post.resolve(draft); });
  expect(authenticate).toHaveBeenCalledExactlyOnceWith(
    draft.id, { type: 'begin', action: 'device_login' }, 'csrf-123'
  );
  await act(async () => {
    rotateSession();
    seedAccessFixture(modelProviderManagerOperations);
  });
  const staleDrawer = screen.queryByRole('dialog');
  expect.soft(staleDrawer).not.toBeInTheDocument();
  // Attempt the exact QA path if the old drawer incorrectly remains actionable.
  if (staleDrawer) await act(async () => { cancel(); });

  expect.soft(authenticate).toHaveBeenCalledExactlyOnceWith(
    draft.id, { type: 'begin', action: 'device_login' }, 'csrf-123'
  );
  expect.soft(remove).not.toHaveBeenCalled();
  await expectDrawerClosed();
});

test('Cancel closes after a rejected POST without issuing cleanup for an unknown ID', async () => {
  const { post, cancel } = await beginDraft();
  cancel();
  await act(async () => { post.reject(new Error('create failed')); });
  await expectDrawerClosed();
  expect(authenticate).not.toHaveBeenCalled();
  expect(remove).not.toHaveBeenCalled();
});

test('a failed deferred discard keeps the committed ID available for explicit retry', async () => {
  const { post, drawer, cancel } = await beginDraft();
  authenticate.mockRejectedValueOnce(new Error('no pending authorization to cancel'));
  remove.mockRejectedValueOnce(new Error('delete failed'));
  cancel();
  await act(async () => { post.resolve(draft); });
  await within(drawer).findByText('delete failed');
  expect(remove).toHaveBeenCalledExactlyOnceWith(draft.id, 'csrf-123');
  cancel();
  await expectDrawerClosed();
  expect(remove.mock.calls).toEqual([[draft.id, 'csrf-123'], [draft.id, 'csrf-123']]);
  expect(authenticate.mock.calls).toEqual([
    [draft.id, { type: 'cancel' }, 'csrf-123'],
    [draft.id, { type: 'cancel' }, 'csrf-123']
  ]);
});

test.each(['session rotation', 'navigation'])('a queued Cancel does not dispatch cleanup after %s retires the owner', async (retirement) => {
  const { post, cancel, unmount } = await beginDraft();
  cancel();
  await act(async () => {
    if (retirement === 'navigation') unmount();
    else rotateSession();
  });
  await act(async () => { post.resolve(draft); });
  expect(authenticate).not.toHaveBeenCalled();
  expect(remove).not.toHaveBeenCalled();
});

test('scope retirement during authorization cancel stops the subsequent DELETE', async () => {
  const { post, cancel } = await beginDraft();
  const cancellation = deferred<typeof cancelled>();
  authenticate.mockReturnValueOnce(cancellation.promise);
  cancel();
  await act(async () => { post.resolve(draft); });
  await waitFor(() => expect(authenticate).toHaveBeenCalledExactlyOnceWith(draft.id, { type: 'cancel' }, 'csrf-123'));
  await act(async () => { rotateSession(); });
  await act(async () => { cancellation.resolve(cancelled); });
  expect(remove).not.toHaveBeenCalled();
  expect(screen.getByRole('dialog')).toBeInTheDocument();
});

test('Cancel without delete access does not attempt privileged cleanup', async () => {
  const { post, drawer, cancel } = await beginDraft({ canDelete: false });
  cancel();
  expect.soft(drawer).toBeInTheDocument();
  await act(async () => { post.resolve(draft); });
  await expectDrawerClosed();
  expect(authenticate).not.toHaveBeenCalled();
  expect(remove).not.toHaveBeenCalled();
});
