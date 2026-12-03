import type { ActiveSystemTheme } from '@1flowbase/api-client';
import { afterEach, expect, test, vi } from 'vitest';
import {
  applyThemeSnapshot,
  hydrateThemeFromCache,
  readCachedTheme,
  writeCachedTheme
} from '../theme-cache';

const activeTheme: ActiveSystemTheme = {
  id: 'purple',
  name: 'Purple',
  is_builtin: false,
  primary_color: '#7c3aed',
  accent_color: '#2563eb',
  surface_tint_mode: 'custom',
  bg_page: '#f5f7ff',
  button_style: 'solid'
};

afterEach(() => {
  localStorage.removeItem('1flowbase.ui.active_theme');
  localStorage.removeItem('1flowbase.ui.active_theme_css');
  document.documentElement.removeAttribute('style');
});

test('applies the last active server palette before any React mount', async () => {
  writeCachedTheme(activeTheme);
  await hydrateThemeFromCache();
  expect(
    document.documentElement.style.getPropertyValue('--color-primary')
  ).toBe('#7c3aed');
  expect(document.documentElement.style.getPropertyValue('--bg-page')).toBe(
    '#f5f7ff'
  );
  vi.resetModules();
  const { useSystemThemeStore } =
    await import('../../../state/system-theme-store');
  expect(useSystemThemeStore.getState()).toMatchObject({
    activeTheme,
    previewTheme: null
  });
});

test('ignores unreadable local cache data', () => {
  localStorage.setItem('1flowbase.ui.active_theme', '{broken');
  expect(readCachedTheme()).toBeNull();
  return expect(hydrateThemeFromCache()).resolves.toBeUndefined();
});


test('does not publish the palette or first-paint snapshot after its owner changes', async () => {
  let current = true;
  const pending = applyThemeSnapshot(activeTheme, () => current);
  current = false;
  await pending;

  expect(document.documentElement.style.getPropertyValue('--color-primary')).toBe('');
  expect(localStorage.getItem('1flowbase.ui.active_theme_css')).toBeNull();

  const replacement = { ...activeTheme, primary_color: '#2563eb' };
  await applyThemeSnapshot(replacement, () => true);
  expect(document.documentElement.style.getPropertyValue('--color-primary')).toBe('#2563eb');
  const storage = localStorage.getItem('1flowbase.ui.active_theme_css');
  expect(JSON.parse(storage ?? 'null')?.[0]).toBe(JSON.stringify(replacement));
});
