import type { SystemThemePresetInput } from '@1flowbase/api-client';
import { DEFAULT_SYSTEM_THEME_SEED, deriveSystemTheme } from '@1flowbase/ui/theme-derivation';

export function themePresetInput(
  seed = DEFAULT_SYSTEM_THEME_SEED,
  name = '',
  description = ''
): SystemThemePresetInput {
  const {
    primary_color,
    accent_color,
    surface_tint_mode,
    bg_page,
    button_style
  } = seed;
  return {
    name,
    description,
    primary_color,
    accent_color,
    surface_tint_mode,
    button_style,
    bg_page: bg_page ?? deriveSystemTheme(seed).cssVars['--bg-page']
  };
}
