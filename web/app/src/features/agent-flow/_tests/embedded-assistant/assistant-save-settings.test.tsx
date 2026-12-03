import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import { AppProviders } from '../../../../app/AppProviders';
import { i18nText } from '../../../../shared/i18n/text';
import { useAuthStore } from '../../../../state/auth-store';
import * as operationAccess from '../../../../state/console-operation-access';
import { AssistantSettingsModal } from '../../components/assistant-plugin/AssistantSettingsModal';
import { EmbeddedAgentAssistant } from '../../components/embedded-assistant/EmbeddedAgentAssistant';
import {
  domEvents,
  getConsoleAssistantSettings,
  renderSettled,
  setupEmbeddedAssistantFixture,
  updateConsoleAssistantSettings
} from './assistant-fixture';

// Keep the real dialog and capture the form instance the Save handler uses.
vi.mock(
  '../../components/assistant-plugin/AssistantSettingsModal',
  async (importOriginal) => {
    const actual = await importOriginal<typeof import('../../components/assistant-plugin/AssistantSettingsModal')>();
    return { AssistantSettingsModal: vi.fn(actual.AssistantSettingsModal) };
  }
);

setupEmbeddedAssistantFixture();
afterEach(() => vi.restoreAllMocks());

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

test.each([
  { outcome: 'denied authorization', allowed: false, rotateSession: false },
  { outcome: 'allowed but replaced session', allowed: true, rotateSession: true },
  { outcome: 'allowed with current session', allowed: true, rotateSession: false }
])(
  'settings Save validates before authorizing and writes only for the current session: $outcome',
  async ({ allowed, rotateSession }) => {
    const csrfToken = useAuthStore.getState().csrfToken;
    const settings = await getConsoleAssistantSettings();
    updateConsoleAssistantSettings.mockImplementation(async (preference) => ({
      ...settings,
      preference
    }));
    await renderSettled(<AppProviders><EmbeddedAgentAssistant /></AppProviders>);
    await domEvents.click(
      screen.getByRole('button', { name: i18nText('appShell', 'auto.assistant') })
    );
    const settingsLabel = i18nText('appShell', 'auto.assistant_settings');
    const settingsButton = await screen.findByRole('button', { name: settingsLabel });
    await waitFor(() => expect(settingsButton).toBeEnabled());
    await domEvents.click(settingsButton);
    const dialog = await screen.findByRole('dialog', { name: settingsLabel });
    const save = within(dialog).getByRole('button', { name: /确\s*定|OK/ });
    expect(save).toBeEnabled();
    fireEvent.click(within(dialog).getByRole('checkbox', {
      name: i18nText('appShell', 'auto.assistant_client_refresh_tool')
    }));

    const [props] = vi.mocked(AssistantSettingsModal).mock.lastCall!;
    expect(props.open).toBe(true);
    const { form } = props;
    const validateFields = form.validateFields.bind(form);
    const validation = deferred<void>();
    const validate = vi.spyOn(form, 'validateFields').mockImplementationOnce(async () => {
      await validation.promise;
      return validateFields();
    });
    const authorization = deferred<Record<string, boolean>>();
    const authorize = vi.spyOn(operationAccess, 'ensureConsoleOperationAccess')
      .mockReturnValueOnce(authorization.promise);

    fireEvent.click(save);
    expect(validate).toHaveBeenCalledOnce();
    expect(authorize).not.toHaveBeenCalled();
    expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();

    await act(async () => validation.resolve());
    expect(authorize).toHaveBeenCalledExactlyOnceWith(['assistant_update_settings']);
    expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();

    await act(async () => {
      if (rotateSession) {
        useAuthStore.setState({ csrfToken: 'replacement-csrf-token' });
      }
      authorization.resolve({ assistant_update_settings: allowed });
    });
    if (allowed && !rotateSession) {
      expect(updateConsoleAssistantSettings).toHaveBeenCalledExactlyOnceWith({
        application_id: 'flow-1',
        mcp_instance_ids: [],
        enabled_client_tools: ['get_client_context']
      }, csrfToken);
    } else {
      expect(updateConsoleAssistantSettings).not.toHaveBeenCalled();
    }
  }
);
