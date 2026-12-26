import { expect, test } from 'vitest';
import {
  environment,
  resolveSurface,
  rendererFor,
  accountPresentation,
  accountPanel
} from '../index';
test('a narrow browser cannot opt into native overrides', () => {
  const web = environment('Android Chrome Mobile', 'handset');
  expect(rendererFor('account.me', web)).toBe('web');
  expect(
    resolveSurface({ web: 'base', mobile: 'handset', adaptive: 'fluid' }, web)
  ).toBe('fluid');
  expect(rendererFor('account.me', environment('FlowbaseAndroid/20'))).toBe(
    'web'
  );
});
test('platform precedes mobile, adaptive, and finally the default', () => {
  const app = environment('Android FlowbaseAndroid/2', 'handset');
  expect(rendererFor('frontstage', app)).toBe('web');
  expect(
    rendererFor(
      'account.me',
      environment('Android FlowbaseAndroid/2', 'tablet')
    )
  ).toBe('mobile');
  expect(rendererFor('account.me', app)).toBe('mobile');
  expect(
    resolveSurface({ web: 'a', mobile: 'b', android: 'c', adaptive: 'd' }, app)
  ).toBe('c');
  expect(resolveSurface({ web: 'a', mobile: 'b', adaptive: 'd' }, app)).toBe(
    'b'
  );
  expect(resolveSurface({ web: 'a', adaptive: 'd' }, app)).toBe('d');
  expect(resolveSurface({ web: 'a' }, app)).toBe('a');
});
test('only registered account panels are addressable', () => {
  expect(accountPanel('workspace')).toBe('workspace');
  for (const value of ['constructor', '__proto__', '/admin', [], undefined])
    expect(accountPanel(value)).toBeUndefined();
});

test('workspace and administration use full pages', () => {
  expect(accountPresentation).toEqual({
    workspace: 'page',
    admin: 'page',
    role: 'sheet',
    language: 'sheet',
    help: 'sheet'
  });
});
