import { runInNewContext } from 'node:vm';
import highlightBundle from 'vditor/dist/js/highlight.js/highlight.min.js?raw';
import thirdLanguages from 'vditor/dist/js/highlight.js/third-languages.js?raw';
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

test('bundled highlighter formats shell commands without interpreting command text as HTML', async () => {
  const highlighter = runInNewContext(
    `${highlightBundle}\n${thirdLanguages}\nhljs`
  );
  mocks.highlight.mockResolvedValue(highlighter);
  const command = `echo "</code><img src=x onerror=alert(1)>&amp; '"`;
  const languages = ['bash', 'powershell', 'bat', 'unregistered'];
  render(
    <App>
      <McpCommandPreview
        ariaLabel="Shell commands"
        commands={languages.map((language) => ({
          title: language,
          language,
          command
        }))}
      />
    </App>
  );
  const region = screen.getByRole('region', { name: 'Shell commands' });
  await waitFor(() =>
    expect(region.querySelector('code.language-bash span')).not.toBeNull()
  );
  for (const language of languages) {
    const code = region.querySelector(`code.language-${language}`)!;
    // DOM text matchers normalize non-breaking spaces; compare the actual code points.
    expect(Array.from(code.textContent ?? '')).toEqual(Array.from(`${command}\n`));
    expect(code.querySelector(':not(span)')).toBeNull();
  }
  fireEvent.click(region.querySelector('button')!);
  await waitFor(() => expect(mocks.copy).toHaveBeenCalledWith(command));
});
