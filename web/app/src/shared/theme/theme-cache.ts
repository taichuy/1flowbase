import type { ActiveSystemTheme } from '@1flowbase/api-client';
const cacheKey = '1flowbase.ui.active_theme';
const cssKey = '1flowbase.ui.active_theme_css';
const isHexColor = (value: unknown) =>
  typeof value === 'string' && /^#[\da-f]{6}$/i.test(value);

export function readCachedTheme(): ActiveSystemTheme | null {
  try {
    const theme = JSON.parse(
      localStorage.getItem(cacheKey) ?? 'null'
    ) as ActiveSystemTheme | null;
    return theme &&
      isHexColor(theme.primary_color) &&
      isHexColor(theme.accent_color)
      ? theme
      : null;
  } catch {
    return null;
  }
}

export function writeCachedTheme(theme: ActiveSystemTheme): void {
  try {
    localStorage.setItem(cacheKey, JSON.stringify(theme));
  } catch {
    // Storage is optional; the server theme still applies in this session.
  }
}

export async function hydrateThemeFromCache(): Promise<void> {
  const cached = readCachedTheme();
  if (!cached) return;
  await applyThemeSnapshot(
    cached,
    () => JSON.stringify(readCachedTheme()) === JSON.stringify(cached)
  );
}

export async function applyThemeSnapshot(
  theme: ActiveSystemTheme,
  isCurrent: () => boolean,
  shouldApply = () => true
): Promise<void> {
  // Keep palette derivation out of the default sign-in visual bundle.
  const { applyThemeCssVars, deriveSystemTheme } =
    await import('@1flowbase/ui/theme-derivation');
  if (!isCurrent()) return;
  const { cssVars } = deriveSystemTheme(theme);
  if (shouldApply()) applyThemeCssVars(cssVars);
  try {
    localStorage.setItem(
      cssKey,
      JSON.stringify([JSON.stringify(theme), cssVars])
    );
  } catch {
    // The first-paint snapshot is optional, like the seed itself.
  }
}
