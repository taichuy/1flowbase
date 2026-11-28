import type { ConsoleAssistantPreference } from '@1flowbase/api-client';
import { act, screen, waitFor, within } from '@testing-library/react';
import { Form, type FormInstance } from 'antd';
import { describe, expect, test, vi } from 'vitest';
import './embedded-agent-assistant.fixtures';
import { AppProviders } from '../../../../app/AppProviders';
import { i18nText } from '../../../../shared/i18n/text';
import { useAuthStore } from '../../../../state/auth-store';
import * as consoleAccess from '../../../../state/console-operation-access';
import { seedAccessFixture } from '../../../../test/fixtures/console-access';
import { EmbeddedAgentAssistant } from '../../components/embedded-assistant/EmbeddedAgentAssistant';
import {
  domEvents,
  getConsoleAssistantSettings,
  renderSettled,
  updateConsoleAssistantSettings
} from './assistant-fixture';

const SAVE_OPERATION = 'assistant_update_settings';

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

async function openMemberSettings() {
  const { actor, me } = useAuthStore.getState();
  useAuthStore.setState({
    actor: { ...actor!, effective_display_role: 'member' },
    me: { ...me!, effective_display_role: 'member' }
  });
  seedAccessFixture([SAVE_OPERATION]);
  consoleAccess.seedConsoleOperationAccessForTests({ patch_me_meta: false });
  await renderSettled(
    <AppProviders>
      <EmbeddedAgentAssistant />
    </AppProviders>
  );
  await domEvents.click(
    screen.getByRole('button', { name: i18nText('appShell', 'auto.assistant') })
  );
  const settingsButton = await screen.findByRole('button', {
    name: i18nText('appShell', 'auto.assistant_settings')
  });
  await waitFor(() => expect(settingsButton).toBeEnabled());
  await domEvents.click(settingsButton);
  const dialog = await screen.findByRole('dialog', {
    name: i18nText('appShell', 'auto.assistant_settings')
  });
  const save = within(dialog).getByRole('button', { name: /确\s*定|OK/u });
  await waitFor(() => expect(save).toBeEnabled());
  return { dialog, save, settingsButton };
}

function observeSettingsForm() {
  const useForm = vi.spyOn(Form, 'useForm');
  return () => {
    for (const result of useForm.mock.results) {
      if (
        result.type === 'return' &&
        result.value[0].getFieldInstance('application_id')
      ) {
        return result.value[0] as FormInstance<ConsoleAssistantPreference>;
      }
    }
    throw new Error('Assistant settings form did not mount');
  };
}

function clientContextCheckbox(dialog: HTMLElement) {
  return within(dialog).getByRole('checkbox', {
    name: i18nText('appShell', 'auto.assistant_client_context_tool')
  });
}

type AuthState = ReturnType<typeof useAuthStore.getState>;
const scopeChanges: Array<[string, (state: AuthState) => Partial<AuthState>]> =
  [
    [
      'actor',
      ({ actor, me }) => ({
        actor: { ...actor!, id: 'user-2' },
        me: { ...me!, id: 'user-2' }
      })
    ],
    [
      'workspace',
      ({ actor }) => ({
        actor: { ...actor!, current_workspace_id: 'workspace-2' }
      })
    ],
    [
      'effective role',
      ({ actor, me }) => ({
        actor: { ...actor!, effective_display_role: 'admin' },
        me: { ...me!, effective_display_role: 'admin' }
      })
    ],
    ['CSRF', () => ({ csrfToken: 'rotated-csrf-token' })]
  ];

describe('EmbeddedAgentAssistant settings modal Save', () => {
  test('persists an edited preference for an authorized member without patch_me_meta', async () => {
    const original = await getConsoleAssistantSettings();
    updateConsoleAssistantSettings.mockImplementation(async (preference) => ({
      ...original,
      preference
    }));
    const { dialog, save, settingsButton } = await openMemberSettings();

    expect(clientContextCheckbox(dialog)).toBeChecked();
    await domEvents.click(clientContextCheckbox(dialog));
    await domEvents.click(save);

    expect(updateConsoleAssistantSettings).toHaveBeenCalledExactlyOnceWith(
      {
        application_id: 'flow-1',
        mcp_instance_ids: [],
        enabled_client_tools: ['refresh_client_view']
      },
      'csrf-token'
    );
    await waitFor(() => expect(dialog).not.toBeVisible());
    await domEvents.click(settingsButton);
    const reopened = await screen.findByRole('dialog', {
      name: i18nText('appShell', 'auto.assistant_settings')
    });
    expect(clientContextCheckbox(reopened)).not.toBeChecked();
  });

  test('does not validate or write when the canonical Save decision denies an enabled modal', async () => {
    const getForm = observeSettingsForm();
    const { dialog, save } = await openMemberSettings();
    const validate = vi.spyOn(getForm(), 'validateFields');
    const authorize = vi
      .spyOn(consoleAccess, 'ensureConsoleOperationAccess')
      .mockResolvedValueOnce({ [SAVE_OPERATION]: false });

    await domEvents.click(save);

    expect(authorize).toHaveBeenCalledExactlyOnceWith([SAVE_OPERATION]);
    expect(validate).not.toHaveBeenCalled();
    expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();
    expect(dialog).toBeVisible();
  });

  test('shows native required-field feedback on an authorized invalid Save', async () => {
    const original = await getConsoleAssistantSettings();
    getConsoleAssistantSettings.mockResolvedValue({
      ...original,
      preference: { ...original.preference, application_id: null }
    });
    const { dialog, save } = await openMemberSettings();
    const application = within(dialog).getByRole('combobox', {
      name: i18nText('appShell', 'auto.assistant_flow')
    });

    await domEvents.click(save);

    await waitFor(() => expect(application).toHaveAccessibleDescription(/.+/u));
    expect(application).toBeInvalid();
    expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();
  });

  test('does not validate or write when CSRF rotates away and back during a deferred Save decision', async () => {
    const getForm = observeSettingsForm();
    const { save } = await openMemberSettings();
    const validate = vi.spyOn(getForm(), 'validateFields');
    const decision = deferred<Record<string, boolean>>();
    const authorize = vi
      .spyOn(consoleAccess, 'ensureConsoleOperationAccess')
      .mockReturnValueOnce(decision.promise);

    await domEvents.click(save);
    expect(authorize).toHaveBeenCalledExactlyOnceWith([SAVE_OPERATION]);
    expect(validate).not.toHaveBeenCalled();
    await act(async () => {
      const { csrfToken } = useAuthStore.getState();
      useAuthStore.setState({ csrfToken: 'rotated-csrf-token' });
      useAuthStore.setState({ csrfToken });
      decision.resolve({ [SAVE_OPERATION]: true });
    });

    expect(validate).not.toHaveBeenCalled();
    expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();
  });

  test.each(scopeChanges)(
    'does not write after %s changes during deferred Save validation',
    async (_scope, change) => {
      const getForm = observeSettingsForm();
      const { save } = await openMemberSettings();
      const form = getForm();
      const originalValidate = form.validateFields.bind(form);
      const validation = deferred<void>();
      const validate = vi
        .spyOn(form, 'validateFields')
        .mockImplementationOnce(async (...args) => {
          const preference = await originalValidate(...args);
          await validation.promise;
          return preference;
        });

      await domEvents.click(save);
      expect(validate).toHaveBeenCalledOnce();
      expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();
      await act(async () => {
        useAuthStore.setState(change(useAuthStore.getState()));
        // Even a grant in the new scope must not authorize the previous draft.
        seedAccessFixture([SAVE_OPERATION]);
        validation.resolve();
      });

      expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();
    }
  );
});
