import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { ApplicationBootBoundary } from '../ApplicationBootBoundary';
import { recoverDevModuleGraph } from '../bootstrap/dev-module-recovery';

vi.mock('../bootstrap/dev-module-recovery', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../bootstrap/dev-module-recovery')>()),
  recoverDevModuleGraph: vi.fn(() => false)
}));

const missingExport = "does not provide an export named 'ForwardRef'";
const missingShell = 'Shell surface provider is not mounted';
const originalLanguage = document.documentElement.lang;

function BrokenRuntime({ message }: { message: string }): ReactNode {
  throw new Error(message);
}

describe('ApplicationBootBoundary', () => {
  beforeEach(() => {
    window.localStorage.removeItem('1flowbase.ui.locale_preference');
    document.documentElement.lang = 'zh-CN';
    vi.mocked(recoverDevModuleGraph).mockClear();
  });

  afterEach(() => {
    document.documentElement.lang = originalLanguage;
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    vi.unstubAllEnvs();
  });

  test('DRS-003 leaves the canonical loading owner outside the error boundary', () => {
    render(
      <ApplicationBootBoundary>
        <div data-testid="canonical-loading-owner" />
      </ApplicationBootBoundary>
    );

    expect(screen.getByTestId('canonical-loading-owner')).toBeVisible();
  });

  test('DRS-003 replaces a failed application graph with a retry surface', () => {
    vi.stubEnv('DEV', true);
    const log = vi.spyOn(console, 'error').mockImplementation(() => undefined);

    render(
      <ApplicationBootBoundary>
        <BrokenRuntime message={missingExport} />
      </ApplicationBootBoundary>
    );

    expect(screen.getByRole('alert')).toHaveTextContent('应用模块加载失败');
    expect(screen.getByRole('alert')).toHaveTextContent('开发依赖图已失效');
    expect(recoverDevModuleGraph).toHaveBeenCalledWith(
      expect.objectContaining({ message: missingExport })
    );
    expect(log).toHaveBeenCalledWith(expect.any(String), expect.objectContaining({
      error: expect.objectContaining({ message: missingExport })
    }));
    expect(screen.getByRole('button', { name: '重新加载' })).toBeVisible();
  });

  test.each([
    'Failed to fetch dynamically imported module: /assets/entry-old.js',
    'Importing a module script failed.',
    'ChunkLoadError: Loading chunk 13 failed'
  ])('prompts a manual reload for a production asset failure: %s', (message) => {
    vi.stubEnv('DEV', false);
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    render(<ApplicationBootBoundary><BrokenRuntime message={message} /></ApplicationBootBoundary>);

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('页面资源加载失败');
    expect(alert).toHaveTextContent('请重新加载页面。');
    expect(alert).not.toHaveTextContent(/开发依赖图|generation/i);
    expect(alert).not.toHaveTextContent(message);
    expect(recoverDevModuleGraph).not.toHaveBeenCalled();
    const reload = vi.fn();
    vi.stubGlobal('window', { location: { reload } });
    fireEvent.click(screen.getByRole('button', { name: '重新加载' }));
    expect(reload).toHaveBeenCalledOnce();
  });

  test('uses the browser language when the document still has its startup default', () => {
    vi.stubEnv('DEV', false);
    document.documentElement.lang = 'en';
    vi.spyOn(navigator, 'language', 'get').mockReturnValue('zh-TW');
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    render(<ApplicationBootBoundary><BrokenRuntime message={missingShell} /></ApplicationBootBoundary>);

    expect(screen.getByRole('alert')).toHaveTextContent('页面加载异常');
    expect(screen.getByRole('button', { name: '重新加载' }).closest('[lang]')).toHaveAttribute('lang', 'zh-Hans');
  });

  test.each([
    [false, missingShell, 'en-US', 'Something went wrong'],
    [false, missingExport, 'zh-CN', '页面加载异常'],
    [true, missingShell, 'zh-CN', '页面加载异常']
  ])('logs the real error and uses generic copy in DEV=%s for %s', (dev, message, lang, title) => {
    vi.stubEnv('DEV', dev);
    document.documentElement.lang = lang;
    const log = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    render(<ApplicationBootBoundary><BrokenRuntime message={message} /></ApplicationBootBoundary>);

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent(title);
    expect(alert).not.toHaveTextContent(/开发依赖图|generation/i);
    expect(alert).not.toHaveTextContent(message);
    expect(screen.getByRole('button', { name: lang === 'en-US' ? 'Reload' : '重新加载' })).toBeVisible();
    expect(recoverDevModuleGraph).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith(expect.any(String), expect.objectContaining({
      error: expect.objectContaining({ message })
    }));
  });

  test('clears a caught boundary error when resetKey changes across session transitions', () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const { rerender } = render(
      <ApplicationBootBoundary resetKey="authenticated">
        <BrokenRuntime message={missingShell} />
      </ApplicationBootBoundary>
    );
    expect(screen.getByRole('alert')).toBeVisible();

    rerender(
      <ApplicationBootBoundary resetKey="anonymous">
        <div data-testid="sign-in-surface" />
      </ApplicationBootBoundary>
    );
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(screen.getByTestId('sign-in-surface')).toBeVisible();
  });
});
