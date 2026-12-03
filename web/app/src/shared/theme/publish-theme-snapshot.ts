import type { ActiveSystemTheme } from '@1flowbase/api-client';
import { applyThemeCssVars, deriveSystemTheme } from '@1flowbase/ui/theme-derivation';

const cssKey = '1flowbase.ui.active_theme_css';

export function publishThemeSnapshot(
  theme: ActiveSystemTheme,
  isCurrent: () => boolean,
  shouldApply: () => boolean
): void {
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
