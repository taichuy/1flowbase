import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { expect, test, vi } from 'vitest';

import { useAuthStore } from '../../../../../../state/auth-store';
import { modelProviderCatalogEntries } from '../../../../../../test/model-provider-contract-fixtures';
import { buildSettingsModelProviderInstances } from '../../../../_tests/model-provider-test-fixtures';
import {
  authenticateAsModelProviderManager,
  modelProvidersApi,
  renderApp
} from '../../../../_tests/model-providers-page/instances-modal.fixtures';
import type { ModelProviderInstanceDrawerProps } from '../../../../components/model-providers/model-provider-instance-config';

let drawer: ModelProviderInstanceDrawerProps;
let queryClient: QueryClient;

vi.mock('../../../../components/model-providers/ModelProviderInstanceDrawer', () => ({
  ModelProviderInstanceDrawer(props: ModelProviderInstanceDrawerProps) {
    queryClient = useQueryClient();
    drawer = props;
    return props.open ? <dialog open aria-label="Provider draft" /> : null;
  }
}));

const begin = { type: 'begin', action: 'device_login' } as const;
const draft = { ...buildSettingsModelProviderInstances()[0]!, id: 'deferred-draft' };

async function openCreateDrawer() {
  const catalogRow = await screen.findByRole('row', { name: /OpenAI Compatible/ }, { timeout: 10_000 });
  fireEvent.click(within(catalogRow).getByRole('button', { name: '新增' }));
  await screen.findByRole('dialog', { name: 'Provider draft' });
  await waitFor(() => expect(drawer.catalogEntry?.installation_id).toBe(draft.installation_id));
}

async function beginDeferredDraft() {
  let resolveDraft!: (result: typeof draft) => void;
  modelProvidersApi.createSettingsModelProviderInstance.mockReturnValueOnce(
    new Promise<typeof draft>((resolve) => { resolveDraft = resolve; })
  );
  modelProvidersApi.authenticateSettingsModelProviderInstance.mockResolvedValue({
    instance: draft,
    status: 'authorized',
    message: null,
    user_action: null
  });

  authenticateAsModelProviderManager();
  renderApp('/settings/model-providers');
  await openCreateDrawer();

  let receipt!: Promise<void>;
  await act(async () => {
    receipt = drawer.onCreateDraft!({
      display_name: 'Draft under test',
      included_in_main: false,
      config: {},
      operation: begin
    }).then(() => undefined, () => undefined);
  });
  await waitFor(() => expect(modelProvidersApi.createSettingsModelProviderInstance).toHaveBeenCalledWith(
    expect.objectContaining({ installation_id: draft.installation_id }),
    'csrf-123'
  ));

  const finishDraft = async () => {
    await act(async () => {
      resolveDraft(draft);
      await receipt;
    });
  };
  return finishDraft;
}

async function previewCurrentDrawer() {
  await act(async () => {
    await drawer.onPreviewModels({});
  });
}

test('does not authenticate or attach a late draft to a replacement opening of the same provider', async () => {
  const finishDraft = await beginDeferredDraft();
  // The stub exposes the parent selection event without the drawer's modal overlay.
  await openCreateDrawer();

  await finishDraft();
  await previewCurrentDrawer();

  expect.soft(modelProvidersApi.authenticateSettingsModelProviderInstance).not.toHaveBeenCalled();
  expect(modelProvidersApi.previewSettingsModelProviderModels).toHaveBeenLastCalledWith({
    installation_id: draft.installation_id,
    instance_id: undefined,
    config: {}
  }, 'csrf-123');
});

test('does not authenticate or attach a late draft after the session changes in place', async () => {
  const finishDraft = await beginDeferredDraft();
  await act(async () => {
    const { actor, me, setAuthenticated } = useAuthStore.getState();
    setAuthenticated({ actor: actor!, me, csrfToken: 'rotated-csrf' });
  });

  await finishDraft();
  await previewCurrentDrawer();

  expect.soft(modelProvidersApi.authenticateSettingsModelProviderInstance).not.toHaveBeenCalled();
  expect(modelProvidersApi.previewSettingsModelProviderModels).toHaveBeenLastCalledWith({
    installation_id: draft.installation_id,
    instance_id: undefined,
    config: {}
  }, 'rotated-csrf');
});

test('does not authenticate or attach a late draft after its provider installation changes', async () => {
  const finishDraft = await beginDeferredDraft();
  const nextInstallationId = 'replacement-installation';
  const changedCatalog = modelProviderCatalogEntries.map((entry) =>
    entry.installation_id === draft.installation_id
      ? { ...entry, installation_id: nextInstallationId }
      : entry
  );
  modelProvidersApi.fetchSettingsModelProviderCatalog.mockResolvedValue(changedCatalog);
  act(() => {
    queryClient.setQueriesData({ queryKey: modelProvidersApi.settingsModelProviderCatalogQueryKey }, changedCatalog);
  });
  await waitFor(() => expect(drawer.catalogEntry?.installation_id).toBe(nextInstallationId));

  await finishDraft();
  await previewCurrentDrawer();

  expect.soft(modelProvidersApi.authenticateSettingsModelProviderInstance).not.toHaveBeenCalled();
  expect(modelProvidersApi.previewSettingsModelProviderModels).toHaveBeenLastCalledWith({
    installation_id: nextInstallationId,
    instance_id: undefined,
    config: {}
  }, 'csrf-123');
});

test('authenticates and targets the created draft when its original owner is still active', async () => {
  const finishDraft = await beginDeferredDraft();
  await finishDraft();
  await previewCurrentDrawer();

  expect(modelProvidersApi.authenticateSettingsModelProviderInstance).toHaveBeenCalledExactlyOnceWith(draft.id, begin, 'csrf-123');
  expect(modelProvidersApi.previewSettingsModelProviderModels).toHaveBeenLastCalledWith({
    installation_id: undefined,
    instance_id: draft.id,
    config: {}
  }, 'csrf-123');
});

test('an ordinary deferred discard cannot close a replacement opening of the same provider', async () => {
  const finishDraft = await beginDeferredDraft();
  await finishDraft();
  let finishDelete!: () => void;
  modelProvidersApi.deleteSettingsModelProviderInstance.mockReturnValueOnce(
    new Promise<void>((resolve) => { finishDelete = resolve; })
  );
  const discard = drawer.onDiscardDraft!();
  await waitFor(() => expect(modelProvidersApi.deleteSettingsModelProviderInstance)
    .toHaveBeenCalledExactlyOnceWith(draft.id, 'csrf-123'));
  await openCreateDrawer();
  await act(async () => {
    finishDelete();
    await discard;
  });
  expect(screen.getByRole('dialog', { name: 'Provider draft' })).toBeInTheDocument();
  await previewCurrentDrawer();
  expect(modelProvidersApi.previewSettingsModelProviderModels).toHaveBeenLastCalledWith({
    installation_id: draft.installation_id,
    instance_id: undefined,
    config: {}
  }, 'csrf-123');
});
