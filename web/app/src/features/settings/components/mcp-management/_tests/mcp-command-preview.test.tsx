import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { App } from 'antd';
import { expect, test, vi } from 'vitest';
import { McpCommandPreview } from '../McpCommandPreview';

const mocks = vi.hoisted(() => ({ copy: vi.fn(), highlight: vi.fn() }));

vi.mock('../../../../../shared/ui/clipboard/copy-text', () => ({
  copyTextToClipboard: mocks.copy
}));
vi.mock('@1flowbase/rich-text/highlight', () => ({
  loadVditorHighlighter: mocks.highlight
}));

test('shows and copies the exact command while highlighting is pending', async () => {
  mocks.highlight.mockReturnValue(new Promise(() => undefined));
  mocks.copy.mockResolvedValue(undefined);
  const command = 'printf "%s\\n" \'<literal>\'\n# keep this line';
  render(
    <App>
      <McpCommandPreview
        ariaLabel="Install command"
        commands={[{ title: 'macOS / Linux Shell', language: 'bash', command }]}
      />
    </App>
  );

  const region = screen.getByRole('region', { name: 'Install command' });
  expect(region.querySelector('code')?.textContent).toBe(`${command}\n`);
  expect(region.querySelector('literal')).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: /复制|copy/i }));
  await waitFor(() => expect(mocks.copy).toHaveBeenCalledWith(command));
});
