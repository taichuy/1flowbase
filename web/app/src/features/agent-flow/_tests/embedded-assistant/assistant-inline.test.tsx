import { screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { AppProviders } from '../../../../app/AppProviders';
import { i18nText } from '../../../../shared/i18n/text';
import { WindowWorkspaceContext } from '../../../../shared/ui/window-workspace/window-workspace-context';
import {
  createWindowWorkspaceState,
  openWindowWorkspaceEntry
} from '../../../../shared/ui/window-workspace/window-workspace-state';
import { ASSISTANT_WINDOW_ID } from '../../components/embedded-assistant/assistant-window-geometry';
import { EmbeddedAgentAssistantPreview } from '../../components/embedded-assistant/EmbeddedAgentAssistantPreview';
import {
  domEvents,
  innerWidthSpy,
  renderSettled,
  rerenderSettled,
  setupEmbeddedAssistantFixture
} from './assistant-fixture';

vi.mock('../../hooks/useEmbeddedAssistantSession', () => ({
  useEmbeddedAssistantSession: () => session
}));
const session = {
  messages: [],
  runContext: { fields: [], values: {} },
  canChangeConversation: false,
  resumeActiveRun: vi.fn(),
  disconnectSession: vi.fn(),
  startNewConversation: vi.fn()
};
setupEmbeddedAssistantFixture();

function workspaceWithAssistant() {
  return {
    state: openWindowWorkspaceEntry(createWindowWorkspaceState(), {
      id: ASSISTANT_WINDOW_ID,
      owner: 'assistant',
      parent_id: null,
      dirty: false,
      rect: { left: 10, top: 10, width: 480, height: 500 }
    }),
    open: vi.fn(),
    close: vi.fn(),
    activate: vi.fn(),
    setRect: vi.fn(),
    setDirty: vi.fn(),
    toggleMaximized: vi.fn()
  };
}

test.each([false, true])(
  'inline tab owns its session but never the floating window (existing: %s)',
  async (existing) => {
    vi.clearAllMocks();
    session.canChangeConversation = false;
    const workspace = workspaceWithAssistant();
    if (!existing) workspace.state = createWindowWorkspaceState();
    const page = (open: boolean) => (
      <AppProviders>
        <WindowWorkspaceContext.Provider value={workspace}>
          <EmbeddedAgentAssistantPreview
            inline
            open={open}
            pageKey="mobile"
            onClose={vi.fn()}
          />
        </WindowWorkspaceContext.Provider>
      </AppProviders>
    );
    const { rerender } = await renderSettled(page(false));
    expect(session.resumeActiveRun).not.toHaveBeenCalled();
    await rerenderSettled(rerender, page(true));
    const button = await screen.findByRole('button', {
      name: i18nText('appShell', 'auto.assistant_new_conversation')
    });
    expect(button).toBeDisabled();
    await domEvents.click(button);
    expect(session.startNewConversation).not.toHaveBeenCalled();
    innerWidthSpy?.mockReturnValue(390);
    await domEvents.fire(window, new Event('resize'));
    await rerenderSettled(rerender, page(false));
    expect(session.disconnectSession).toHaveBeenCalledTimes(1);
    session.canChangeConversation = true;
    await rerenderSettled(rerender, page(true));
    expect(session.resumeActiveRun).toHaveBeenCalledTimes(2);
    expect(button).toBeEnabled();
    await domEvents.click(button);
    expect(session.startNewConversation).toHaveBeenCalledExactlyOnceWith();
    for (const action of Object.values(workspace).filter(
      (value) => typeof value === 'function'
    )) {
      expect(action).not.toHaveBeenCalled();
    }
  }
);

test('floating preview maximizes when resizing across the narrow boundary', async () => {
  const workspace = workspaceWithAssistant();
  await renderSettled(
    <AppProviders>
      <WindowWorkspaceContext.Provider value={workspace}>
        <EmbeddedAgentAssistantPreview
          open
          pageKey="desktop"
          onClose={vi.fn()}
        />
      </WindowWorkspaceContext.Provider>
    </AppProviders>
  );
  expect(workspace.toggleMaximized).not.toHaveBeenCalled();
  innerWidthSpy?.mockReturnValue(640);
  await domEvents.fire(window, new Event('resize'));
  await domEvents.fire(window, new Event('resize'));
  expect(workspace.toggleMaximized).toHaveBeenCalledExactlyOnceWith(
    ASSISTANT_WINDOW_ID,
    expect.any(Object)
  );
});
