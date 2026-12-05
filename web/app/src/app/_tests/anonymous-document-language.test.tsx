import { act, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { AnonymousAppRuntime } from '../AnonymousAppRuntime';
import { useAuthTranslation } from '../../features/auth/lib/auth-i18n';
import { writeLocalePreferenceToStorage } from '../../shared/user-preferences/locale-preference';

vi.mock('../public-router', () => ({
  PublicRouterProvider: () => {
    const { t } = useAuthTranslation();
    return <p>{t('external_auth.other_methods')}</p>;
  }
}));

test('public document language follows rendered copy on entry and live preference changes', () => {
  const key = '1flowbase.ui.locale_preference';
  const saved = localStorage.getItem(key);
  const lang = document.documentElement.lang;
  const url = location.href;
  try {
    localStorage.removeItem(key);
    history.replaceState(null, '', '/sign-in?language=zh');
    document.documentElement.lang = 'en';
    render(<AnonymousAppRuntime />);
    expect(document.documentElement.lang).toBe('zh-Hans');
    expect(screen.getByText('其他登录方式')).toBeVisible();
    act(() => writeLocalePreferenceToStorage('en_US'));
    expect(document.documentElement.lang).toBe('en-US');
    expect(screen.getByText('Other sign-in methods')).toBeVisible();
  } finally {
    if (saved === null) localStorage.removeItem(key);
    else localStorage.setItem(key, saved);
    history.replaceState(null, '', url);
    document.documentElement.lang = lang;
  }
});
