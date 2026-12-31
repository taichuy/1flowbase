import { act, render, screen } from '@testing-library/react';
import { beforeEach, expect, test } from 'vitest';
import en from '../../i18n/en_US.json';
import zh from '../../i18n/zh_Hans.json';
import {
  authText,
  externalAuthErrorKey,
  externalAuthErrorText,
  useAuthTranslation
} from '../auth-i18n';
import { writeLocalePreferenceToStorage } from '../../../../shared/user-preferences/locale-preference';

beforeEach(() => {
  localStorage.clear();
  history.replaceState({}, '', '/sign-in');
});
test('cold locale uses URL, storage precedence, aliases and English fallback without appI18n', () => {
  expect(authText('sign_in.fallback_title')).toBe(en.sign_in.fallback_title);
  history.replaceState({}, '', '/sign-in?language=zh-cn');
  expect(authText('sign_in.fallback_title')).toBe(zh.sign_in.fallback_title);
  writeLocalePreferenceToStorage('en_US');
  expect(authText('sign_in.fallback_title')).toBe(en.sign_in.fallback_title);
  localStorage.clear();
  history.replaceState({}, '', '/sign-in?language=unsupported');
  expect(authText('sign_in.fallback_title')).toBe(en.sign_in.fallback_title);
  expect(
    authText('missing', { defaultValue: 'Hello {{name}}', name: '<Ada>' })
  ).toBe('Hello <Ada>');
  expect(authText('missing')).toBe('missing');
  expect(authText('missing', { defaultValue: '{{name}}', name: null })).toBe(
    ''
  );
  expect(
    authText('missing', { defaultValue: '{{name}}', name: undefined })
  ).toBe('');
  expect(authText('missing', { defaultValue: '{{unknown}}' })).toBe(
    '{{unknown}}'
  );
});
test('locale changes update mounted copy from the existing dictionaries', () => {
  function Copy() {
    const { t } = useAuthTranslation();
    return <p>{t('sign_in.fallback_title')}</p>;
  }
  render(<Copy />);
  expect(screen.getByText(en.sign_in.fallback_title)).toBeInTheDocument();
  act(() => writeLocalePreferenceToStorage('zh_Hans'));
  expect(screen.getByText(zh.sign_in.fallback_title)).toBeInTheDocument();
  localStorage.clear();
  act(() => {
    history.replaceState({}, '', '/sign-in?language=en');
    dispatchEvent(new PopStateEvent('popstate'));
  });
  expect(screen.getByText(en.sign_in.fallback_title)).toBeInTheDocument();
});

// These backend callback codes are dynamic, not unused UI copy. Keep the list
// independent of the dictionaries so deletion in both languages fails the test.
test.each([
  'account_too_new',
  'cancelled',
  'email_required',
  'entry_unavailable',
  'identity_exists',
  'identity_unlinked',
  'invalid_state',
  'invitation_required',
  'provider_unavailable',
  'registration_disabled',
  'registration_ineligible',
  'session_expired',
  'user_disabled'
])('resolves external sign-in callback %s in both public bundles', (code) => {
  const key = externalAuthErrorKey(code);
  expect(key).toBe(`external_auth.${code}`);
  for (const [locale, bundle] of [
    ['zh_Hans', zh],
    ['en_US', en]
  ] as const) {
    const message =
      bundle.external_auth[code as keyof typeof bundle.external_auth];
    expect(message).toMatch(/\S/);
    expect(authText(key, {}, locale)).toBe(message);
  }
});

test('only an unambiguous discovered external entry labels a callback error', () => {
  history.replaceState({}, '', '/sign-in?provider=spoof');
  const entry = { entry_action: 'external_login', title: 'Example' } as const;
  const message = externalAuthErrorText('cancelled', [entry], 'en_US');
  expect(message).toContain('Example');
  expect(message).not.toContain('spoof');
  expect(
    externalAuthErrorText(
      'cancelled',
      [entry, { ...entry, title: 'Other' }],
      'en_US'
    )
  ).toBe(en.external_auth.cancelled);
});

test('interpolates own nested values without resolving inherited properties', () => {
  expect(
    authText('missing', {
      defaultValue: '{{user.name}} / {{user.constructor}} / {{user.count}}',
      user: { name: '用户', count: 0 }
    })
  ).toBe('用户 / {{user.constructor}} / 0');
});
