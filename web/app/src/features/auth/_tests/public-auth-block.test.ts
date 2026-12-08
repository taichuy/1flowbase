import { beforeEach, describe, expect, test, vi } from 'vitest';

const { apiFetch } = vi.hoisted(() => ({ apiFetch: vi.fn() }));

vi.mock('@1flowbase/api-client/auth', async () => {
  const actual = await vi.importActual<
    typeof import('@1flowbase/api-client/auth')
  >('@1flowbase/api-client/auth');
  return { ...actual, apiFetch };
});

import {
  createPublicAuthPreviewCapabilityHandlers,
  createPublicAuthNativeBlockContextCapabilities,
  createPublicAuthInputs,
  dispatchPublicAuthApi
} from '../components/public-auth-block-host';

const instance = {
  entry_action: 'render_ui' as const,
  id: 'auth-password-local',
  auth_type: 'password-local',
  is_builtin: true,
  title: 'Password',
  description: null,
  sort_order: 0,
  public_ui_block: 'export default function AuthBlock() { return null; }',
  public_variables: { self_registration_enabled: true }
};

describe('public Auth Block host adapter', () => {
  beforeEach(() => apiFetch.mockReset());

  test('external login navigation is bound to the active entry and the per-entry start route', () => {
    const redirect = vi.fn();
    let current = true;
    const context = createPublicAuthNativeBlockContextCapabilities({
      requestId: 'external-login',
      instanceEpoch: 'epoch-1',
      isCurrentInstance: () => current,
      outputs: { publish: () => ({ ok: true, stale: false }) },
      loginEntryId: 'entry&return_to=https://untrusted.example',
      invitationToken: ' inv-token-1 ',
      redirect
    });
    context.auth.redirectToExternalLogin();
    const target = new URL(redirect.mock.calls[0][0]);
    expect(target.origin).toBe(window.location.origin);
    expect(target.pathname).toBe(
      `/api/public/auth/entries/${encodeURIComponent('entry&return_to=https://untrusted.example')}/start`
    );
    expect([...target.searchParams.keys()]).toEqual(['invitation_token']);
    expect(target.searchParams.get('invitation_token')).toBe('inv-token-1');
    current = false;
    expect(() => context.auth.redirectToExternalLogin()).toThrow(
      'no longer active'
    );
    expect(redirect).toHaveBeenCalledTimes(1);
  });

  test('exposes stable Native Auth inputs without legacy action rerun state', () => {
    expect(
      createPublicAuthInputs(instance.id, instance.public_variables, true)
    ).toEqual({
      login_entry_id: instance.id,
      authenticator_selection_available: true,
      public_variables: instance.public_variables
    });
  });

  test('dispatches canonical ctx.api requests only inside the public API boundary', async () => {
    apiFetch.mockResolvedValue({ ok: true });
    await expect(
      dispatchPublicAuthApi('POST', '/api/public/auth/qr/start', {
        query: { locale: 'zh' },
        body: { nonce: 'n-1' }
      })
    ).resolves.toEqual({ ok: true });
    expect(apiFetch).toHaveBeenCalledWith(
      expect.objectContaining({
        path: '/api/public/auth/qr/start?locale=zh',
        method: 'POST',
        body: { nonce: 'n-1' }
      })
    );

    await expect(
      dispatchPublicAuthApi('GET', '/api/public/mapped/status', {})
    ).resolves.toEqual({ ok: true });
    expect(apiFetch).toHaveBeenLastCalledWith(
      expect.objectContaining({
        path: '/api/public/mapped/status',
        method: 'GET'
      })
    );

    await expect(
      dispatchPublicAuthApi('GET', '/api/console/users', {})
    ).rejects.toThrow('forbidden API path');
    await expect(
      dispatchPublicAuthApi('GET', '/api/public/%2e%2e/console/users', {})
    ).rejects.toThrow('forbidden API path');
    expect(apiFetch).toHaveBeenCalledTimes(2);
  });

  test('D4-AC-001/002 binds the shared Native ctx.api contract to the public fail-closed dispatcher', async () => {
    apiFetch.mockResolvedValue({ state: 'ready' });
    const context = createPublicAuthNativeBlockContextCapabilities({
      requestId: 'public-auth:auth-password-local:1',
      instanceEpoch: 'auth-epoch-1',
      isCurrentInstance: () => true,
      outputs: { publish: () => ({ ok: true, stale: false }) }
    });

    await expect(context.api.get('/api/public/auth/status')).resolves.toEqual({
      state: 'ready'
    });
    await expect(context.api.get('/api/console/users')).rejects.toThrow(
      'forbidden API path'
    );
    expect(apiFetch).toHaveBeenCalledTimes(1);
  });

  test('D4-AC-002/003 dispatches a registered Native preview write and still rejects a revoked run', async () => {
    apiFetch.mockResolvedValue({ registered: true });
    const preview = createPublicAuthPreviewCapabilityHandlers();
    const runId = 'draft:auth-password-local:native';
    await preview.prepareDraftRun({ runId });
    const context = createPublicAuthNativeBlockContextCapabilities({
      requestId: runId,
      instanceEpoch: 'auth-preview-epoch-1',
      isCurrentInstance: () => true,
      interfaceHandler: preview.interface,
      outputs: { publish: () => ({ ok: true, stale: false }) }
    });

    await expect(
      context.api.post('/api/public/auth/sign-up', {
        body: { account: 'alice' }
      })
    ).resolves.toEqual({ registered: true });
    preview.revokeDraftRun(runId);
    await expect(context.api.post('/api/public/auth/sign-up')).rejects.toThrow(
      'not registered'
    );
    expect(apiFetch).toHaveBeenCalledOnce();
  });

  test('AC-033 dispatches preview writes without a confirmation callback', async () => {
    apiFetch.mockResolvedValue({ registered: true });
    const capabilities = createPublicAuthPreviewCapabilityHandlers();
    await capabilities.prepareDraftRun({
      runId: 'draft:auth-password-local:1'
    });

    await expect(
      capabilities.interface({
        type: 'interface',
        requestId: 'draft:auth-password-local:1',
        method: 'POST',
        path: '/api/public/auth/sign-up',
        request: { body: { account: 'alice' } }
      })
    ).resolves.toEqual({ registered: true });

    expect(apiFetch).toHaveBeenCalledOnce();
  });

  test('AC-033 keeps preview reads unchanged', async () => {
    apiFetch.mockResolvedValue({ state: 'ready' });
    const capabilities = createPublicAuthPreviewCapabilityHandlers();
    await capabilities.prepareDraftRun({
      runId: 'draft:auth-password-local:read'
    });

    await expect(
      capabilities.interface({
        type: 'interface',
        requestId: 'draft:auth-password-local:read',
        method: 'GET',
        path: '/api/public/auth/status'
      })
    ).resolves.toEqual({ state: 'ready' });

    expect(apiFetch).toHaveBeenCalledTimes(1);
  });

  test('AC-034 dispatches every registered preview write and revokes the run capability', async () => {
    apiFetch.mockResolvedValue({ ok: true });
    const capabilities = createPublicAuthPreviewCapabilityHandlers();
    await capabilities.prepareDraftRun({
      runId: 'draft:auth-password-local:write'
    });
    const effect = {
      type: 'interface' as const,
      requestId: 'draft:auth-password-local:write',
      method: 'POST',
      path: '/api/public/auth/sign-up'
    };

    await capabilities.interface(effect);
    await capabilities.interface(effect);
    expect(apiFetch).toHaveBeenCalledTimes(2);

    capabilities.revokeDraftRun('draft:auth-password-local:write');
    await expect(capabilities.interface(effect)).rejects.toThrow(
      'not registered'
    );
    expect(apiFetch).toHaveBeenCalledTimes(2);
  });
});
