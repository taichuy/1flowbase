import type { ThemeConfig } from 'antd';

import { emeraldLightTheme } from './theme';

export interface SystemThemeSeed {
  id: string;
  is_builtin: boolean;
  primary_color: string;
  accent_color: string;
  surface_tint_mode: 'auto' | 'custom';
  bg_page: string | null;
  button_style: 'soft' | 'solid';
}

export const DEFAULT_SYSTEM_THEME_SEED: SystemThemeSeed = {
  id: 'default',
  is_builtin: true,
  primary_color: '#00ab73',
  accent_color: '#1677ff',
  surface_tint_mode: 'auto',
  bg_page: null,
  button_style: 'soft'
};

export interface DerivedSystemTheme {
  antdTheme: ThemeConfig;
  cssVars: Record<string, string>;
}

const statusVars = {
  '--status-running': '#00ab73',
  '--status-success': '#19b36b',
  '--status-waiting': '#ffba00',
  '--status-failed': '#fb565b',
  '--status-draft': '#6b7280'
};

const defaultTheme: DerivedSystemTheme = {
  antdTheme: emeraldLightTheme,
  cssVars: {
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
      '0 0 0 3px rgba(0, 171, 115, 0.12), 0 8px 16px rgba(0, 171, 115, 0.08)',
    // Existing decorative and interaction shades retain their exact default colors.
    '--color-primary-highlight': '#2ed39b',
    '--color-primary-emphasis': '#00a86b',
    '--color-primary-nav-hover': '#059669',
    '--color-primary-link-hover': '#007a55',
    '--color-primary-link-active': '#006a4a',
    '--hero-glow': '#a3f5d5',
    '--leaf-mid': '#34d399',
    '--leaf-light': '#d1fae5',
    '--leaf-vein': '#10b981',
    '--focus-ring': '#64d1a2',
    '--hero-accent': '#00a2ff',
    '--page-glow': '#2fd6a1',
    ...statusVars
  }
};

type Hsl = { h: number; s: number; l: number };

const clamp = (value: number, min = 0, max = 1) =>
  Math.min(max, Math.max(min, value));
const toRgb = (hex: string) =>
  [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const rgba = (hex: string, alpha: number) =>
  `rgba(${toRgb(hex).join(', ')}, ${alpha})`;

function toHsl(hex: string): Hsl {
  const [r, g, b] = toRgb(hex).map((channel) => channel / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const delta = max - min;
  const l = (max + min) / 2;
  if (!delta) return { h: 0, s: 0, l };
  const h =
    max === r
      ? (g - b) / delta
      : max === g
        ? (b - r) / delta + 2
        : (r - g) / delta + 4;
  return { h: (h + 6) % 6, s: delta / (1 - Math.abs(2 * l - 1)), l };
}

function toHex({ h, s, l }: Hsl): string {
  const a = s * Math.min(l, 1 - l);
  return `#${[0, 8, 4]
    .map((n) => {
      const k = (n + h * 2) % 12;
      const channel = l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
      return Math.round(channel * 255)
        .toString(16)
        .padStart(2, '0');
    })
    .join('')}`;
}

function luminance(hex: string): number {
  const [r, g, b] = toRgb(hex).map((value) => {
    const c = value / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const first = luminance(a);
  const second = luminance(b);
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}

function readableOn(color: Hsl, background: string, ratio: number): string {
  let { l } = color;
  let candidate = toHex(color);
  while (l > 0.14 && contrast(candidate, background) < ratio) {
    l = Math.max(0.14, l - 0.02);
    candidate = toHex({ ...color, l });
  }
  return candidate;
}

export function deriveSystemTheme(
  seed?: SystemThemeSeed | null
): DerivedSystemTheme {
  if (
    !seed ||
    (seed.is_builtin &&
      seed.primary_color.toLowerCase() ===
        DEFAULT_SYSTEM_THEME_SEED.primary_color &&
      seed.accent_color.toLowerCase() ===
        DEFAULT_SYSTEM_THEME_SEED.accent_color &&
      seed.button_style === 'soft')
  ) {
    return defaultTheme;
  }

  const primary = seed.primary_color.toLowerCase();
  const accent = seed.accent_color.toLowerCase();
  const p = toHsl(primary);
  const a = toHsl(accent);
  const primarySoft = toHex({ ...p, s: Math.min(p.s, 0.65), l: 0.94 });
  const primaryHover = toHex({ ...p, l: clamp(p.l + 0.06, 0.25, 0.62) });
  const primaryText = readableOn(
    { ...p, s: Math.max(p.s, 0.45), l: Math.min(p.l, 0.42) },
    primarySoft,
    4.5
  );
  const primaryBright = readableOn(p, primarySoft, 3.5);
  const accentText = readableOn(a, '#ffffff', 4.5);
  const accentStrong = toHex({ ...a, l: clamp(a.l - 0.08) });

  const customPage =
    seed.surface_tint_mode === 'custom' &&
    typeof seed.bg_page === 'string' &&
    /^#[\da-f]{6}$/i.test(seed.bg_page)
      ? seed.bg_page.toLowerCase()
      : null;
  const tint = customPage
    ? toHsl(customPage)
    : { ...p, s: Math.min(p.s * 0.22, 0.2), l: 0.97 };
  const bgPage = customPage ?? toHex(tint);
  const bgPageTop = toHex({ ...tint, l: clamp(tint.l + 0.015) });
  const bgPageBottom = toHex({ ...tint, l: clamp(tint.l - 0.015) });
  const elevated = bgPageTop;

  const solid = seed.button_style === 'solid';
  const bg = solid ? primary : rgba(primary, 0.08);
  const bgHover = solid ? primaryHover : rgba(primary, 0.14);
  const bgActive = solid ? primaryText : rgba(primary, 0.2);
  const whiteContrast = contrast('#ffffff', primary);
  const buttonText = !solid
    ? primaryText
    : whiteContrast >= 4.5 || whiteContrast >= contrast('#16211d', primary)
      ? '#ffffff'
      : '#16211d';
  const focus = rgba(primary, 0.12);
  const primaryLinkActive = toHex({
    ...toHsl(primaryText),
    l: clamp(toHsl(primaryText).l - 0.04)
  });
  const components = emeraldLightTheme.components;

  return {
    antdTheme: {
      ...emeraldLightTheme,
      token: {
        ...emeraldLightTheme.token,
        colorPrimary: primary,
        colorLink: primaryText,
        colorLinkHover: primary,
        colorLinkActive: primaryLinkActive,
        colorBgBase: bgPage,
        colorBgElevated: elevated
      },
      components: {
        ...components,
        Button: {
          ...components?.Button,
          defaultHoverBorderColor: primary,
          colorPrimary: bg,
          colorPrimaryHover: bgHover,
          colorPrimaryActive: bgActive,
          primaryColor: buttonText
        },
        Input: {
          ...components?.Input,
          activeBorderColor: primary,
          activeShadow: `0 0 0 3px ${focus}`
        },
        Select: {
          ...components?.Select,
          activeBorderColor: primary,
          activeOutlineColor: focus
        },
        Tabs: { ...components?.Tabs, inkBarColor: primary },
        Table: { ...components?.Table, headerBg: elevated },
        Descriptions: { ...components?.Descriptions, labelBg: elevated }
      }
    },
    cssVars: {
      '--color-primary': primary,
      '--color-primary-strong': primaryHover,
      '--color-primary-hover': primaryHover,
      '--color-primary-bright': primaryBright,
      '--color-primary-text': primaryText,
      '--color-primary-soft': primarySoft,
      '--color-primary-rgb': toRgb(primary).join(', '),
      '--color-primary-btn-bg': bg,
      '--color-primary-btn-bg-hover': bgHover,
      '--color-primary-btn-bg-active': bgActive,
      '--color-primary-btn-text': buttonText,
      '--color-primary-btn-border': solid ? bg : rgba(primary, 0.24),
      '--color-primary-btn-border-hover': solid ? bgHover : rgba(primary, 0.45),
      '--color-primary-btn-border-active': solid
        ? bgActive
        : rgba(primary, 0.58),
      '--color-accent': accent,
      '--color-accent-strong': accentStrong,
      '--color-accent-rgb': toRgb(accent).join(', '),
      '--color-accent-text': accentText,
      '--bg-page': bgPage,
      '--bg-page-top': bgPageTop,
      '--bg-page-bottom': bgPageBottom,
      '--bg-elevated': elevated,
      '--bg-header': rgba(bgPageTop, 0.45),
      '--bg-hover': rgba(primary, 0.08),
      '--border-focus': primary,
      '--glow-soft': `0 0 0 3px ${focus}, 0 8px 16px ${rgba(primary, 0.08)}`,
      '--color-primary-highlight': primaryHover,
      '--color-primary-emphasis': primaryText,
      '--color-primary-nav-hover': primaryText,
      '--color-primary-link-hover': primaryText,
      '--color-primary-link-active': primaryLinkActive,
      '--hero-glow': toHex({ ...p, l: 0.8 }),
      '--leaf-mid': toHex({ ...p, l: 0.6 }),
      '--leaf-light': toHex({ ...p, l: 0.91 }),
      '--leaf-vein': primaryHover,
      '--focus-ring': toHex({ ...p, l: 0.68 }),
      '--hero-accent': accent,
      '--page-glow': toHex({ ...p, l: 0.55 }),
      ...statusVars
    }
  };
}

export function applyThemeCssVars(
  cssVars: Record<string, string>,
  root = document.documentElement
): void {
  for (const [name, value] of Object.entries(cssVars))
    root.style.setProperty(name, value);
}
