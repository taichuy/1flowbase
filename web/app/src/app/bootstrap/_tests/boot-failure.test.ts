import { afterEach, expect, test, vi } from 'vitest';

vi.mock('../../../main', () => { throw new Error('startup failed'); });
vi.mock('../../../features/auth/api/auth-session-discovery', () => ({
  startAuthSessionDiscovery: async () => ({ status: 'authenticated' })
}));
vi.mock('../../../shared/theme/theme-cache', () => ({ hydrateThemeFromCache() {} }));

afterEach(() => {
  document.body.replaceChildren();
  document.documentElement.removeAttribute('lang');
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.resetModules();
});

test.each([['zh-CN', '重新加载'], ['en-US', 'Reload']])('main import failure leaves an actionable %s alert', async (lang, retry) => {
  window.localStorage.removeItem('1flowbase.ui.locale_preference');
  document.documentElement.lang = lang;
  document.body.innerHTML = '<main id="root"></main>';
  const reload = vi.fn();
  vi.stubGlobal('location', { pathname: '/', reload });
  vi.spyOn(console, 'error').mockImplementation(() => {});
  await import('../../../bootstrap');
  await vi.waitFor(() => expect(document.querySelector('#root [role="alert"] button')?.textContent).toBe(retry));
  expect(document.documentElement.lang).toBe(lang === 'zh-CN' ? 'zh-Hans' : 'en-US');
  document.querySelector<HTMLButtonElement>('#root [role="alert"] button')!.click();
  expect(reload).toHaveBeenCalledOnce();
});

test('storage denial does not strand the loader, and recovery honors the explicit URL locale', async () => {
  document.documentElement.lang = 'en';
  document.body.innerHTML = '<main id="root"><div data-document-loader></div></main>';
  vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => { throw new DOMException('disabled', 'SecurityError'); });
  vi.stubGlobal('location', { pathname: '/', search: '?language=zh', reload: vi.fn() });
  vi.spyOn(console, 'error').mockImplementation(() => {});
  await import('../../../bootstrap');
  await vi.waitFor(() => expect(document.querySelector('#root [role="alert"] button')?.textContent).toBe('重新加载'));
  expect(document.querySelector('button')!.closest('[lang]')).toHaveAttribute('lang', 'zh-Hans');
});
