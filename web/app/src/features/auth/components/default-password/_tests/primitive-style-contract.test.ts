import { readFileSync } from 'node:fs';
import path from 'node:path';
import { render } from '@testing-library/react';
import { createElement } from 'react';
import { Alert, ArrowLeftOutlined as BackIcon, Button } from '../primitives';
import getDesignToken from 'antd/es/theme/getDesignToken';
import ArrowLeftOutlined from '@ant-design/icons-svg/es/asn/ArrowLeftOutlined';
import CloseCircleFilled from '@ant-design/icons-svg/es/asn/CloseCircleFilled';
import LoadingOutlined from '@ant-design/icons-svg/es/asn/LoadingOutlined';
import { expect, test } from 'vitest';
import { emeraldLightTheme } from '../../../../../../../packages/ui/src/theme';
import { deriveSystemTheme } from '../../../../../../../packages/ui/src/theme-derivation';

// These are filesystem fixtures, not Vite's new URL browser asset imports.
const componentDirectory = path.resolve(
  process.cwd(),
  'src/features/auth/components/default-password'
);
const css = readFileSync(
  path.join(componentDirectory, 'default-password.css'),
  'utf8'
);
const primitives = readFileSync(
  path.join(componentDirectory, 'primitives.tsx'),
  'utf8'
);
const token = getDesignToken(emeraldLightTheme);
const themeVars = deriveSystemTheme().cssVars;
function declaration(selector: string, property: string) {
  const start = css.indexOf(`${selector} {`);
  expect(start, selector).toBeGreaterThanOrEqual(0);
  const rule = css.slice(start, css.indexOf('}', start));
  return rule.match(new RegExp(`(?:^|[;{])\\s*${property}:\\s*([^;]+);`))?.[1];
}
function rule(suffix: string, property: string) {
  return declaration(
    `.auth-default-password .auth-password-${suffix}`,
    property
  )?.replace(/var\((--[\w-]+)(?:, (?:[^()]|\([^()]*\))*)?\)(?=\s|[),]|$)/gu, (reference, key: string) => themeVars[key] ?? reference);
}

test('the scoped primitive metrics/colors follow the installed Emerald Antd token values (not a visual assertion)', () => {
  expect(rule('input', 'padding')).toBe('4px 11px'); // Input initComponentToken: (32 - 14 * 22/14)/2 - 1; paddingSM - 1.
  expect(rule('input', 'border-radius')).toBe(`${token.borderRadius}px`);
  expect(rule('input:focus', 'box-shadow')).toBe(
    emeraldLightTheme.components?.Input?.activeShadow
  );
  expect(rule('button', 'height')).toBe(`${token.controlHeight}px`);
  expect(rule('button', 'font-weight')).toBe(
    String(emeraldLightTheme.components?.Button?.fontWeight)
  );
  expect(rule('button-primary', 'color')).toBe(
    emeraldLightTheme.components?.Button?.primaryColor
  );
  expect(rule('button-primary', 'background')).toBe(
    emeraldLightTheme.components?.Button?.colorPrimary
  );
  expect(rule('button-primary:not(:disabled):hover', 'background')).toBe(
    emeraldLightTheme.components?.Button?.colorPrimaryHover
  );
  expect(rule('button-primary:not(:disabled):active', 'background')).toBe(
    emeraldLightTheme.components?.Button?.colorPrimaryActive
  );
  expect(rule('button-link', 'color')).toBe(token.colorLink);
  expect(rule('button-link:not(:disabled):hover', 'color')).toBe(
    token.colorLinkHover
  );
  expect(rule('button-link:not(:disabled):active', 'color')).toBe(
    token.colorLinkActive
  );
  expect(rule('button:focus-visible', 'outline')).toBe(
    `${token.lineWidthFocus}px solid ${token.colorPrimaryBorder}`
  );
  expect(rule('space-middle', 'gap')).toBe(`${token.padding}px`);
  expect(rule('alert', 'padding')).toBe(
    `${token.paddingContentVerticalSM}px 12px`
  );
  expect(rule('alert', 'border')).toBe(
    `${token.lineWidth}px solid ${token.colorErrorBorder}`
  );
  expect(rule('alert', 'border-radius')).toBe(`${token.borderRadiusLG}px`);
  expect(rule('alert', 'background')).toBe(token.colorErrorBg);
  expect(css.replace(/\/\*[\s\S]*?\*\//g, '')).not.toMatch(
    /\.ant-(?:btn|input|alert|space)/
  );
});

test('auth icons keep the actual installed Antd SVG geometry without loading its icon framework', () => {
  const fixtures = [
    [createElement(BackIcon), ArrowLeftOutlined],
    [createElement(Alert, { message: 'Sign-in failed', showIcon: true, type: 'error' }), CloseCircleFilled],
    [createElement(Button, { type: 'primary', loading: true }, 'Sign in'), LoadingOutlined]
  ] as const;
  for (const [element, icon] of fixtures) {
    if (typeof icon.icon === 'function') throw new Error('Expected a static icon');
    const view = render(element);
    const svg = view.container.querySelector('svg');
    expect(svg).toHaveAttribute('viewBox', icon.icon.attrs.viewBox);
    expect(svg).toHaveAttribute('focusable', icon.icon.attrs.focusable);
    expect(svg?.getAttribute('fill-rule')).toBe(icon.icon.attrs['fill-rule'] ?? null);
    expect(svg).toHaveAttribute('aria-hidden', 'true');
    expect(Array.from(svg?.querySelectorAll('path') ?? [], (path) => path.getAttribute('d')))
      .toEqual(icon.icon.children?.map((child) => child.attrs.d));
    view.unmount();
  }
  expect(primitives).not.toMatch(/from ['"](?:antd|@ant-design\/icons)/u);
});
