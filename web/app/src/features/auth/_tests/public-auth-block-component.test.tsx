import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within
} from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { compileNativeReactComponent } from '@1flowbase/page-runtime';

const { apiFetch, passwordSignIn } = vi.hoisted(() => ({
  apiFetch: vi.fn(),
  passwordSignIn: vi.fn()
}));
vi.mock('@1flowbase/api-client/auth', async () => {
  const actual = await vi.importActual<
    typeof import('@1flowbase/api-client/auth')
  >('@1flowbase/api-client/auth');
  return { ...actual, apiFetch };
});
vi.mock('../api/session', async () => {
  const actual =
    await vi.importActual<typeof import('../api/session')>('../api/session');
  return { ...actual, signInWithPassword: passwordSignIn };
});

import * as styleRuntime from '../../frontstage/lib/native-modules/antd-style-runtime';
import { PublicAuthBlock } from '../components/PublicAuthBlock';
import { createPublicAuthCompilation } from '../lib/public-auth-compilation';
import { writeLocalePreferenceToStorage } from '../../../shared/user-preferences/locale-preference';
import { appI18n } from '../../../shared/i18n/app-i18n';
import { FRONTSTAGE_NATIVE_REACT_MODULE_DEFINITIONS } from '../../frontstage/lib/native-adapter/native-trusted-block-runtime-factory';

describe('PublicAuthBlock Native Host composition', () => {
  beforeEach(async () => {
    apiFetch.mockReset();
    passwordSignIn.mockReset();
    await appI18n.changeLanguage('en_US');
    writeLocalePreferenceToStorage('en_US');
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  test('native compilation localizes only the shipped password snapshot', async () => {
    writeLocalePreferenceToStorage('zh_Hans');
    const dir = '../../api/crates/control-plane/src/auth';
    const source = readFileSync(
      `${dir}/public_ui_blocks/password_local.tsx`,
      'utf8'
    );
    const previous = readFileSync(
      `${dir}/public_ui_blocks/password_local_selector_snapshot.tsx`,
      'utf8'
    );
    // Pin the exact pre-localization migration target, not a lookalike fixture.
    expect(createHash('sha256').update(previous).digest('hex')).toBe(
      'bfc1335dbab6c5fd094b4d7fdc74c30ab8db4cee139b9d2361a999fd0a05ee37'
    );
    const onAuthenticated = vi.fn();
    const { rerender } = render(
      <PublicAuthBlock
        instance={instance(previous)}
        nativeCompiler={compiler(previous)}
        onAuthenticated={onAuthenticated}
      />
    );
    expect(
      within(await publicAuthShadow()).getByLabelText('Account or email')
    ).toBeVisible();
    rerender(
      <PublicAuthBlock
        instance={instance(source)}
        nativeCompiler={compiler(source)}
        onAuthenticated={onAuthenticated}
      />
    );
    const form = within(await publicAuthShadow('账号或邮箱'));
    expect(form.getByLabelText('密码')).toBeVisible();
    fireEvent.change(form.getByLabelText('账号或邮箱'), {
      target: { value: 'alice' }
    });
    act(() => writeLocalePreferenceToStorage('en_US'));
    expect(form.getByLabelText('Account or email')).toHaveValue('alice');
  });

  test('keeps the panel animation until the configured form commits, not just until the next frame', async () => {
    const gate = deferred<void>();
    const loadStyles = styleRuntime.loadAntdStyleModule;
    const held = vi
      .spyOn(styleRuntime, 'loadAntdStyleModule')
      .mockImplementationOnce(() => gate.promise.then(loadStyles));
    try {
      const source =
        'import { useTheme } from "antd-style"; export default function Auth() { useTheme(); return <input aria-label="Configured password" type="password" />; }';
      render(
        <PublicAuthBlock
          instance={instance(source)}
          nativeCompiler={compiler(source)}
          onAuthenticated={vi.fn()}
        />
      );
      await waitFor(() => expect(held).toHaveBeenCalled());
      await act(
        () =>
          new Promise<void>((resume) =>
            requestAnimationFrame(() => requestAnimationFrame(() => resume()))
          )
      );
      const root = screen.getByTestId('native-react-public-auth-root');
      expect(root.shadowRoot?.querySelector('input')).toBeNull();
      expect(root).toHaveAttribute('data-public-auth-phase', 'mounting');
      expect(screen.getByRole('status', { name: 'thinking' })).toBeVisible();
      await act(async () => gate.resolve());
      await waitFor(() =>
        expect(root).toHaveAttribute('data-public-auth-phase', 'ready')
      );
      expect(
        root.shadowRoot?.querySelector('input[type=password]')
      ).not.toBeNull();
      expect(
        screen.queryByRole('status', { name: 'thinking' })
      ).not.toBeInTheDocument();
    } finally {
      gate.resolve();
      held.mockRestore();
    }
  });

  test('hands off to the existing fallback if the form style provider fails twice', async () => {
    const failed = vi
      .spyOn(styleRuntime, 'loadAntdStyleModule')
      .mockRejectedValueOnce(new Error('style download unavailable'))
      .mockRejectedValueOnce(new Error('style retry unavailable'));
    try {
      const source =
        'import { useTheme } from "antd-style"; export default function Auth() { useTheme(); return <button>Configured login</button>; }';
      render(
        <PublicAuthBlock
          instance={instance(source)}
          nativeCompiler={compiler(source)}
          onAuthenticated={vi.fn()}
        />
      );
      expect(
        await screen.findByTestId('builtin-password-sign-in')
      ).toBeVisible();
      expect(
        screen.getByTestId('native-react-public-auth-root')
      ).toHaveAttribute('data-public-auth-diagnostic', 'mount_failed');
      expect(
        screen.queryByRole('status', { name: 'thinking' })
      ).not.toBeInTheDocument();
      expect(failed).toHaveBeenCalledTimes(2);
    } finally {
      failed.mockRestore();
    }
  });

  test('I2012-AC-002 shares artifacts across mounts without sharing entry inputs or event callbacks', async () => {
    const source = `export default function Auth({ ctx }) {
      return <button onClick={() => ctx.events.emit('authenticator_selector_requested')}>{ctx.inputs.login_entry_id}</button>;
    }`;
    const nativeCompiler = compiler(source);
    const compilation = createPublicAuthCompilation(nativeCompiler);
    const first = vi.fn();
    const second = vi.fn();
    render(
      <>
        <PublicAuthBlock
          instance={{ ...instance(source), id: 'first-entry' }}
          nativeCompiler={compilation.compile}
          onAuthenticated={vi.fn()}
          loginEntrySelector={{ request: first }}
        />
        <PublicAuthBlock
          instance={{ ...instance(source), id: 'second-entry' }}
          nativeCompiler={compilation.compile}
          onAuthenticated={vi.fn()}
          loginEntrySelector={{ request: second }}
        />
      </>
    );
    await waitFor(() => {
      const roots = document.querySelectorAll(
        '[data-testid="native-react-public-auth-root"]'
      );
      expect(roots[0]?.shadowRoot?.textContent).toContain('first-entry');
      expect(roots[1]?.shadowRoot?.textContent).toContain('second-entry');
    });
    const roots = document.querySelectorAll(
      '[data-testid="native-react-public-auth-root"]'
    );
    fireEvent.click(roots[1].shadowRoot!.querySelector('button')!);
    expect(second).toHaveBeenCalledOnce();
    expect(first).not.toHaveBeenCalled();
    expect(nativeCompiler).toHaveBeenCalledOnce();
  });

  test('AC-002 exposes the selector capability to the Block and handles its event', async () => {
    const requestSelector = vi.fn();
    const source = `
      export default function AuthFixture({ ctx }) {
        return <button
          type="button"
          onClick={() => ctx.events.emit('authenticator_selector_requested')}
        >
          Selector available: {String(ctx.inputs.authenticator_selection_available)}
        </button>;
      }
    `;
    render(
      <PublicAuthBlock
        instance={instance(source)}
        loginEntrySelector={{ request: requestSelector }}
        onAuthenticated={vi.fn()}
        nativeCompiler={compiler(source)}
      />
    );

    const shadow = await publicAuthShadow('Selector available: true');
    fireEvent.click(
      within(shadow).getByRole('button', { name: 'Selector available: true' })
    );
    expect(requestSelector).toHaveBeenCalledOnce();
  });

  test('AC-003 keeps the selector action inside the bundled fallback form', async () => {
    const requestSelector = vi.fn();
    const nativeCompiler = vi.fn().mockResolvedValue({
      ok: false,
      diagnostics: []
    });
    render(
      <PublicAuthBlock
        instance={instance('broken source')}
        loginEntrySelector={{ request: requestSelector }}
        onAuthenticated={vi.fn()}
        nativeCompiler={nativeCompiler}
      />
    );

    const fallback = await screen.findByTestId('builtin-password-sign-in');
    const backButton = within(fallback).getByRole('button', {
      name: 'Back to other sign-in options'
    });
    fireEvent.click(backButton);
    expect(requestSelector).toHaveBeenCalledOnce();
    expect(screen.getByRole('heading', { name: 'Welcome' })).toBeVisible();
  });

  test('AC-002 retries once before switching a builtin password authenticator to the bundled form', async () => {
    const onAuthenticated = vi.fn();
    const nativeCompiler = vi.fn().mockResolvedValue({
      ok: false,
      diagnostics: [
        {
          phase: 'compile',
          code: 'syntax_invalid',
          path: 'source',
          message: 'Authenticator component is invalid'
        }
      ]
    });
    render(
      <PublicAuthBlock
        instance={instance('export default function Broken() {}')}
        onAuthenticated={onAuthenticated}
        nativeCompiler={nativeCompiler}
      />
    );

    expect(
      await screen.findByRole('heading', { name: 'Welcome' })
    ).toBeVisible();
    expect(screen.getByLabelText('Account or email')).toBeVisible();
    expect(screen.getByLabelText('Password')).toBeVisible();
    expect(
      screen.queryByText('Authenticator component is invalid')
    ).not.toBeInTheDocument();
    expect(nativeCompiler).toHaveBeenCalledTimes(2);
    expectNoEditorDebugSurface();
    expect(onAuthenticated).not.toHaveBeenCalled();
  });

  test('AC-002 keeps the configured builtin password UI when its automatic retry succeeds', async () => {
    const source = `
      export default function AuthFixture() {
        return <button type="button">Configured sign in</button>;
      }
    `;
    const nativeCompiler = vi
      .fn()
      .mockResolvedValueOnce({ ok: false, diagnostics: [] })
      .mockResolvedValueOnce(compiledResult(source));
    render(
      <PublicAuthBlock
        instance={instance(source)}
        onAuthenticated={vi.fn()}
        nativeCompiler={nativeCompiler}
      />
    );

    const shadow = await publicAuthShadow('Configured sign in');
    expect(
      within(shadow).getByRole('button', { name: 'Configured sign in' })
    ).toBeVisible();
    expect(
      screen.queryByRole('heading', { name: 'Welcome' })
    ).not.toBeInTheDocument();
    expect(nativeCompiler).toHaveBeenCalledTimes(2);
  });

  test.each([
    ['non-builtin password', { is_builtin: false }],
    ['non-password', { is_builtin: true, auth_type: 'qr-code' }]
  ])(
    'AC-003 automatically retries a %s authenticator before using the configured UI',
    async (_case, overrides) => {
      const source = `
      export default function AuthFixture() {
        return <button type="button">Sign in</button>;
      }
    `;
      const nativeCompiler = vi
        .fn()
        .mockResolvedValueOnce({
          ok: false,
          diagnostics: [
            {
              phase: 'compile',
              code: 'syntax_invalid',
              path: 'source',
              message: 'temporary compile failure'
            }
          ]
        })
        .mockResolvedValueOnce(compiledResult(source));
      render(
        <PublicAuthBlock
          instance={instance(source, overrides)}
          onAuthenticated={vi.fn()}
          nativeCompiler={nativeCompiler}
        />
      );

      const shadow = await publicAuthShadow();
      expect(
        within(shadow).getByRole('button', { name: 'Sign in' })
      ).toBeVisible();
      expect(nativeCompiler).toHaveBeenCalledTimes(2);
      expect(
        screen.queryByTestId('builtin-password-sign-in')
      ).not.toBeInTheDocument();
      expectNoEditorDebugSurface();
    }
  );

  test.each([
    ['non-builtin password', { is_builtin: false }],
    ['non-password', { is_builtin: true, auth_type: 'qr-code' }]
  ])(
    'AC-003 shows the escape form after a %s authenticator source fails twice',
    async (_case, overrides) => {
      const nativeCompiler = vi.fn().mockResolvedValue({
        ok: false,
        diagnostics: []
      });
      render(
        <PublicAuthBlock
          instance={instance('broken source', overrides)}
          onAuthenticated={vi.fn()}
          nativeCompiler={nativeCompiler}
        />
      );

      expect(
        await screen.findByTestId('builtin-password-sign-in')
      ).toBeVisible();
      expect(nativeCompiler).toHaveBeenCalledTimes(2);
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    }
  );

  test('does not retry a pending compilation that fails after unmount', async () => {
    const preparation = deferred<{ ok: false; diagnostics: [] }>();
    const nativeCompiler = vi.fn().mockReturnValue(preparation.promise);
    const view = render(
      <PublicAuthBlock
        instance={instance('export default function Pending() { return null; }')}
        onAuthenticated={vi.fn()}
        nativeCompiler={nativeCompiler}
      />
    );
    await waitFor(() => expect(nativeCompiler).toHaveBeenCalledOnce());
    view.unmount();
    await act(async () => preparation.resolve({ ok: false, diagnostics: [] }));
    expect(nativeCompiler).toHaveBeenCalledOnce();
  });

  test('AC-003 switches to the bundled form after the preparation deadline and ignores a late compiler result', async () => {
    vi.useFakeTimers();
    const source = `
      export default function AuthFixture() {
        return <button type="button">Configured sign in</button>;
      }
    `;
    const preparation = deferred<ReturnType<typeof compiledResult>>();
    const nativeCompiler = vi.fn().mockReturnValue(preparation.promise);
    render(
      <PublicAuthBlock
        instance={instance(source)}
        onAuthenticated={vi.fn()}
        nativeCompiler={nativeCompiler}
      />
    );

    await vi.waitFor(() => expect(nativeCompiler).toHaveBeenCalledOnce());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(
      screen.queryByRole('heading', { name: 'Welcome' })
    ).not.toBeInTheDocument();
    await vi.waitFor(() => expect(nativeCompiler).toHaveBeenCalledTimes(2));

    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(screen.getByRole('heading', { name: 'Welcome' })).toBeVisible();

    preparation.resolve(compiledResult(source));
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.getByRole('heading', { name: 'Welcome' })).toBeVisible();
    expect(document.body).not.toHaveTextContent('Configured sign in');
  });

  test('AC-004 keeps the builtin fallback completely absent while the configured UI is healthy', async () => {
    const source = `
      export default function AuthFixture() {
        return <button type="button">Configured sign in</button>;
      }
    `;
    render(
      <PublicAuthBlock
        instance={instance(source)}
        onAuthenticated={vi.fn()}
        nativeCompiler={compiler(source)}
      />
    );

    const shadow = await publicAuthShadow('Configured sign in');
    expect(
      within(shadow).getByRole('button', { name: 'Configured sign in' })
    ).toBeVisible();
    expect(
      screen.queryByRole('button', { name: 'Use built-in sign-in' })
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('heading', { name: 'Welcome' })
    ).not.toBeInTheDocument();
  });

  test('AC-002 retries once after a builtin password Block throws during render', async () => {
    const source = `
      export default function BrokenAuthFixture() {
        throw new Error('render failed');
      }
    `;
    const nativeCompiler = compiler(source);
    render(
      <PublicAuthBlock
        instance={instance(source)}
        onAuthenticated={vi.fn()}
        nativeCompiler={nativeCompiler}
      />
    );

    expect(
      await screen.findByRole('heading', { name: 'Welcome' })
    ).toBeVisible();
    expect(nativeCompiler).toHaveBeenCalledTimes(2);
  });

  test('AC-006 submits the bundled form through the existing password sign-in flow', async () => {
    const session = {
      csrf_token: 'csrf-fallback',
      effective_display_role: 'root',
      current_workspace_id: 'workspace-fallback'
    };
    passwordSignIn.mockResolvedValue(session);
    const onAuthenticated = vi.fn();
    const nativeCompiler = vi.fn().mockResolvedValue({
      ok: false,
      diagnostics: []
    });
    render(
      <PublicAuthBlock
        instance={instance('broken source')}
        onAuthenticated={onAuthenticated}
        nativeCompiler={nativeCompiler}
      />
    );

    fireEvent.change(await screen.findByLabelText('Account or email'), {
      target: { value: 'root' }
    });
    fireEvent.change(screen.getByLabelText('Password'), {
      target: { value: 'change-me' }
    });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

    await waitFor(() =>
      expect(passwordSignIn).toHaveBeenCalledWith({
        login_entry_id: 'auth-password-local',
        identifier: 'root',
        password: 'change-me'
      })
    );
    await waitFor(() => expect(onAuthenticated).toHaveBeenCalledWith(session));
    expect(nativeCompiler).toHaveBeenCalledTimes(2);
  });

  test('D4-AC-001/003/004 accepts only a canonical session response and keeps local state while the API is pending', async () => {
    const response = deferred<unknown>();
    apiFetch.mockReturnValue(response.promise);
    const onAuthenticated = vi.fn();
    const source = `
      import { useState } from 'react';
      import { Button } from 'antd';
      export default function AuthFixture({ ctx }) {
        const [count, setCount] = useState(0);
        return <div>
          <span data-testid="local-count">{count}</span>
          <Button onClick={() => setCount((value) => value + 1)}>Local</Button>
          <Button onClick={() => void ctx.api.post('/api/public/auth/sign-in')}>Sign in</Button>
        </div>;
      }
    `;
    render(
      <PublicAuthBlock
        instance={instance(source)}
        onAuthenticated={onAuthenticated}
        nativeCompiler={compiler(source)}
      />
    );
    const shadow = await publicAuthShadow();
    expectNoEditorDebugSurface();
    fireEvent.click(within(shadow).getByRole('button', { name: 'Sign in' }));
    fireEvent.click(within(shadow).getByRole('button', { name: 'Local' }));

    expect(within(shadow).getByTestId('local-count')).toHaveTextContent('1');
    expect(onAuthenticated).not.toHaveBeenCalled();
    response.resolve({
      csrf_token: 'csrf-1',
      effective_display_role: 'member',
      current_workspace_id: 'workspace-1'
    });
    await waitFor(() =>
      expect(onAuthenticated).toHaveBeenCalledWith({
        csrf_token: 'csrf-1',
        effective_display_role: 'member',
        current_workspace_id: 'workspace-1'
      })
    );
    expect(within(shadow).getByTestId('local-count')).toHaveTextContent('1');
  });

  test('D4-AC-002 keeps non-canonical and non-public responses from completing authentication', async () => {
    apiFetch.mockResolvedValue({ csrf_token: 'partial' });
    const onAuthenticated = vi.fn();
    const source = `
      import { Button } from 'antd';
      export default function AuthFixture({ ctx }) {
        return <Button onClick={() => void ctx.api.post('/api/public/auth/sign-in')}>Sign in</Button>;
      }
    `;
    render(
      <PublicAuthBlock
        instance={instance(source)}
        onAuthenticated={onAuthenticated}
        nativeCompiler={compiler(source)}
      />
    );
    const shadow = await publicAuthShadow();
    expectNoEditorDebugSurface();
    fireEvent.click(within(shadow).getByRole('button', { name: 'Sign in' }));
    await waitFor(() => expect(apiFetch).toHaveBeenCalledOnce());
    expect(onAuthenticated).not.toHaveBeenCalled();
  });
});

function instance(
  publicUiBlock: string,
  overrides: Partial<{
    is_builtin: boolean;
    auth_type: string;
  }> = {}
) {
  return {
    id: 'auth-password-local',
    auth_type: 'password-local',
    is_builtin: true,
    title: 'Password',
    description: null,
    sort_order: 0,
    public_ui_block: publicUiBlock,
    entry_action: 'render_ui' as const,
    public_variables: { self_registration_enabled: true },
    ...overrides
  };
}

function compiler(source: string) {
  return vi.fn().mockResolvedValue(compiledResult(source));
}

function compiledResult(source: string) {
  const compiled = compileNativeReactComponent(
    source,
    FRONTSTAGE_NATIVE_REACT_MODULE_DEFINITIONS
  );
  if (!compiled.ok) throw new Error(compiled.diagnostics[0]?.message);
  return {
    ok: true,
    artifact: compiled.artifact,
    diagnostics: []
  } as const;
}

async function publicAuthShadow(
  expectedText = 'Sign in'
): Promise<HTMLElement> {
  await waitFor(() => {
    const shadow = document.querySelector(
      '[data-testid="native-react-public-auth-root"]'
    )?.shadowRoot;
    expect(shadow?.textContent).toContain(expectedText);
  });
  return document.querySelector(
    '[data-testid="native-react-public-auth-root"]'
  )!.shadowRoot as unknown as HTMLElement;
}

function expectNoEditorDebugSurface() {
  expect(
    document.querySelector('[data-testid="js-block-preview-console"]')
  ).toBeNull();
  expect(
    document.querySelector('[data-testid="js-block-console-pane"]')
  ).toBeNull();
  expect(
    document.querySelector('[data-testid="js-block-console-prompt"]')
  ).toBeNull();
  expect(document.querySelector('[role="separator"]')).toBeNull();
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((next) => {
    resolve = next;
  });
  return { promise, resolve };
}
