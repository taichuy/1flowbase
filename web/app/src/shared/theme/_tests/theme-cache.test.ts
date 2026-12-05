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

test('reload seed stays stale and live branding updates the one document icon', async () => {
  const key = '1flowbase.ui.branding';
  localStorage.setItem(key, JSON.stringify({system_name: 'Reload'}));
  vi.resetModules();
  const seed = await import('../../api/system-metadata-seed');
  expect(seed.getSeededPublicSystemMetadata()).toEqual({system_name: 'Reload'});
  expect(seed.getSeededPublicSystemMetadataUpdatedAt()).toBe(0);
  const { applyDocumentBranding } = await import('../../api/system-metadata');
  const icon = document.head.appendChild(document.createElement('link'));
  icon.rel = 'icon';
  icon.type = 'image/svg+xml';
  for (const logo_url of ['data:image/jpeg;base64,abc', '/new.PNG?v=1', '']) {
    seed.setSeededPublicSystemMetadata({logo_url: ` ${logo_url} `, system_name: ' Reload ', page_title: '  '});
    applyDocumentBranding(seed.getSeededPublicSystemMetadata()!);
    expect(icon.getAttribute('href')).toBe(logo_url || '/icon.svg');
    expect(icon.hasAttribute('type')).toBe(false);
    expect(JSON.parse(localStorage.getItem(key)!)).toEqual({system_name: 'Reload', logo_url, page_title: ''});
    expect(document.title).toBe('Reload');
    expect(seed.getSeededPublicSystemMetadataUpdatedAt()).toBeGreaterThan(0);
  }
  icon.remove();
});
