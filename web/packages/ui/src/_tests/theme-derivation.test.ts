import { describe, expect, it } from 'vitest';

import { emeraldLightTheme } from '../theme';
import {
  DEFAULT_SYSTEM_THEME_SEED,
  deriveSystemTheme
} from '../theme-derivation';

function luminance(hex: string) {
  const channels = [1, 3, 5].map((i) => {
    const channel = parseInt(hex.slice(i, i + 2), 16) / 255;
    return channel <= 0.04045
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}

function contrast(first: string, second: string) {
  const [low, high] = [luminance(first), luminance(second)].sort(
    (a, b) => a - b
  );
  return (high + 0.05) / (low + 0.05);
}

const customSeed = {
  ...DEFAULT_SYSTEM_THEME_SEED,
  id: 'custom',
  is_builtin: false
};

describe('system theme derivation', () => {
  it('uses the soft theme surface for selected rows across theme changes', () => {
    for (const seed of [undefined, { ...customSeed, primary_color: '#4759CD' }]) {
      const table = deriveSystemTheme(seed).antdTheme.components?.Table;
      expect(table?.rowSelectedBg).toBe('var(--color-primary-soft)');
      expect(table?.rowSelectedHoverBg).toContain('var(--color-primary-soft)');
      expect(table?.rowSelectedHoverBg).not.toBe(table?.rowSelectedBg);
    }
  });

  it('preserves workspace spacing when only the theme color changes', () => {
    const base = deriveSystemTheme().antdTheme.components;
    const custom = deriveSystemTheme({ ...customSeed, primary_color: '#4759CD' }).antdTheme.components;
    expect(base?.Drawer?.paddingLG).toBe(16);
    expect(custom?.Drawer).toEqual(base?.Drawer);
    expect(custom?.Tabs?.horizontalItemPadding).toBe('9px 0');
    expect(custom?.Tabs?.horizontalItemGutter).toBe(base?.Tabs?.horizontalItemGutter);
    expect(custom?.Tabs?.inkBarColor).not.toBe(base?.Tabs?.inkBarColor);
  });

  it('preserves the exact built-in Ant Design theme and CSS values', () => {
    const result = deriveSystemTheme();
    expect(result.antdTheme).toBe(emeraldLightTheme);
    expect(
      deriveSystemTheme({
        ...DEFAULT_SYSTEM_THEME_SEED,
        primary_color: '#00AB73'
      })
    ).toEqual(result);
    expect(result.cssVars).toMatchObject({
      '--color-primary': '#00ab73',
      '--color-primary-strong': '#00c283',
      '--color-primary-hover': '#00c283',
      '--color-primary-bright': '#00d084',
      '--color-primary-text': '#008f5f',
      '--color-primary-soft': '#e6f7f2',
      '--color-primary-rgb': '0, 171, 115',
      '--color-primary-btn-bg': 'rgba(0, 171, 115, 0.06)',
      '--color-primary-btn-bg-hover': 'rgba(0, 171, 115, 0.12)',
      '--color-primary-btn-bg-active': 'rgba(0, 171, 115, 0.18)',
      '--color-primary-btn-text': '#008f5f',
      '--color-primary-btn-border': 'rgba(0, 171, 115, 0.24)',
      '--color-primary-btn-border-hover': 'rgba(0, 171, 115, 0.45)',
      '--color-primary-btn-border-active': 'rgba(0, 171, 115, 0.58)',
      '--color-accent': '#1677ff',
      '--color-accent-strong': '#1d4ed8',
      '--color-accent-rgb': '59, 130, 246',
      '--color-accent-text': '#2563eb',
      '--bg-page': '#f4f8f5',
      '--bg-page-top': '#f8fcfa',
      '--bg-page-bottom': '#eef4f0',
      '--bg-elevated': '#f8fcf9',
      '--bg-header': 'rgba(248, 252, 250, 0.45)',
      '--bg-hover': 'rgba(0, 171, 115, 0.08)',
      '--border-focus': '#00ab73',
      '--glow-soft':
        '0 0 0 3px rgba(0, 171, 115, 0.12), 0 8px 16px rgba(0, 171, 115, 0.08)'
    });
  });

  it.each(['#facc15', '#22d3ee', '#0f172a', '#7c3aed'])(
    'derives legible foregrounds and both button styles for %s',
    (color) => {
      const seed = { ...customSeed, primary_color: color, accent_color: color };
      const soft = deriveSystemTheme(seed);
      const solid = deriveSystemTheme({ ...seed, button_style: 'solid' });
      expect(
        contrast(
          soft.cssVars['--color-primary-soft'],
          soft.cssVars['--color-primary-text']
        )
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        contrast(
          soft.cssVars['--color-primary-soft'],
          soft.cssVars['--color-primary-bright']
        )
      ).toBeGreaterThanOrEqual(3.5);
      expect(
        contrast('#ffffff', soft.cssVars['--color-accent-text'])
      ).toBeGreaterThanOrEqual(4.5);
      expect(soft.antdTheme.components?.Button).toMatchObject({
        colorPrimary: soft.cssVars['--color-primary-btn-bg'],
        primaryColor: soft.cssVars['--color-primary-text']
      });
      expect(soft.cssVars['--color-primary-btn-bg']).toMatch(
        /^rgba\(.+, 0\.08\)$/
      );
      expect(solid.antdTheme.components?.Button).toMatchObject({
        colorPrimary: color,
        primaryColor: solid.cssVars['--color-primary-btn-text']
      });
      expect(solid.cssVars['--color-primary-btn-border']).toBe(color);
      expect(
        contrast(color, solid.cssVars['--color-primary-btn-text'])
      ).toBeGreaterThanOrEqual(4.5);
    }
  );

  it('uses a custom surface directly and keeps system status colors fixed', () => {
    const automatic = deriveSystemTheme({
      ...customSeed,
      primary_color: '#7c3aed'
    });
    const custom = deriveSystemTheme({
      ...customSeed,
      surface_tint_mode: 'custom',
      bg_page: '#f5f7ff'
    });
    expect(automatic.cssVars['--bg-page']).not.toBe(
      deriveSystemTheme().cssVars['--bg-page']
    );
    expect(custom.cssVars['--bg-page']).toBe('#f5f7ff');
    expect(luminance(custom.cssVars['--bg-page-top'])).toBeGreaterThan(
      luminance('#f5f7ff')
    );
    expect(luminance(custom.cssVars['--bg-page-bottom'])).toBeLessThan(
      luminance('#f5f7ff')
    );
    expect(custom.antdTheme.token).toMatchObject({
      colorBgBase: '#f5f7ff',
      colorSuccess: '#19b36b',
      colorWarning: '#ffba00',
      colorError: '#fb565b'
    });
    expect(automatic.cssVars).toMatchObject({
      '--status-running': '#00ab73',
      '--status-success': '#19b36b',
      '--status-waiting': '#ffba00',
      '--status-failed': '#fb565b',
      '--status-draft': '#6b7280'
    });
  });
});
