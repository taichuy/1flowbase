import { fireEvent, render, screen } from '@testing-library/react';
import { Modal } from 'antd';
import { afterEach, beforeAll, expect, test, vi } from 'vitest';

import { loadApplicationI18nResources } from '../../i18n/app-i18n';
import { i18nText } from '../../i18n/text';
import { BlockSourceStudio } from '../BlockSourceStudio';
import { StudioWindow } from '../window/StudioWindow';

vi.mock('../monaco-runtime', () => ({
  loadMonacoEditorModule: () => new Promise(() => {})
}));

beforeAll(() => loadApplicationI18nResources());
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function studio({
  open = true,
  failed = false,
  initialSection = 'code'
}: {
  open?: boolean;
  failed?: boolean;
  initialSection?: 'code' | 'run';
} = {}) {
  const props = {
    open,
    owner: 'test',
    testId: 'studio',
    windowId: 'studio',
    onClose: vi.fn()
  };
  return (
    <StudioWindow {...props}>
      <BlockSourceStudio
        {...props}
        contextComment=""
        dirty
        loading
        sourceFailed={failed}
        errorMessage={failed ? 'Source unavailable' : null}
        initialSection={initialSection}
        path="file:///test.tsx"
        readOnly={false}
        saving={false}
        sections={['code', 'run']}
        source=""
        onChange={vi.fn()}
        onInjectContext={vi.fn()}
        onReset={vi.fn()}
        onRun={vi.fn()}
        onSave={vi.fn()}
        renderResource={() => <span>Run panel</span>}
      />
    </StudioWindow>
  );
}

function action(key: string) {
  return screen.getByRole('button', { name: i18nText('frontstage', key) });
}

test('source failure releases the opening gate even before Monaco mounts', () => {
  const view = render(studio());
  const loader = screen.getByRole('status', { name: 'thinking' });
  view.rerender(studio({ failed: true }));
  expect(loader).not.toBeInTheDocument();
  expect(screen.getByRole('alert')).toHaveTextContent('Source unavailable');
  view.rerender(studio());
  const dialog = screen.getByRole('dialog');
  expect(dialog.querySelector('[inert]')).toBeNull();
});

test('changing the requested section keeps the same mounted editor', () => {
  const view = render(studio({ failed: true }));
  const editor = screen.getByRole('group', {
    name: i18nText('frontstage', 'auto.code')
  });
  view.rerender(studio({ failed: true, initialSection: 'run' }));
  expect(screen.getByText('Run panel')).toBeVisible();
  view.rerender(studio({ failed: true }));
  expect(screen.queryByText('Run panel')).not.toBeInTheDocument();
  expect(editor).toBeInTheDocument();
});

test('reopening resets the section but still guards the unchanged dirty document', () => {
  const confirm = vi
    .spyOn(Modal, 'confirm')
    .mockReturnValue({ destroy: vi.fn(), update: vi.fn() });
  const view = render(studio({ failed: true }));
  fireEvent.click(action('auto.preview'));
  expect(screen.getByText('Run panel')).toBeVisible();
  view.rerender(studio({ open: false }));
  view.rerender(studio({ failed: true }));
  expect(screen.queryByText('Run panel')).not.toBeInTheDocument();
  fireEvent.click(action('auto.close'));
  expect(confirm).toHaveBeenCalledOnce();
});

test('mobile maximizes on open and resize, preserving restore on desktop', () => {
  vi.stubGlobal('innerWidth', 600);
  const view = render(studio());
  expect(action('auto.restore_window')).toBeDisabled();
  vi.stubGlobal('innerWidth', 601);
  fireEvent.resize(window);
  fireEvent.click(action('auto.restore_window'));
  expect(action('auto.maximize_window')).toBeEnabled();
  vi.stubGlobal('innerWidth', 600);
  fireEvent.resize(window);
  expect(action('auto.restore_window')).toBeDisabled();
  fireEvent.resize(window);
  expect(action('auto.restore_window')).toBeDisabled();
  view.rerender(studio({ open: false }));
  view.rerender(studio());
  expect(action('auto.restore_window')).toBeDisabled();
});
