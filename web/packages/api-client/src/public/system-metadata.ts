import { apiFetch } from '../transport/json';

export interface SystemBranding {
  logo_url: string;
  system_name: string;
  hide_login_tagline: boolean;
  system_description: string;
  filing_html: string;
}

export type ThemeSurfaceTintMode = 'auto' | 'custom';
export type ThemeButtonStyle = 'soft' | 'solid';

export interface ActiveSystemTheme {
  id: string;
  name: string;
  is_builtin: boolean;
  primary_color: string;
  accent_color: string;
  surface_tint_mode: ThemeSurfaceTintMode;
  bg_page: string | null;
  button_style: ThemeButtonStyle;
}

export interface SystemThemePreset extends ActiveSystemTheme {
  description: string;
  is_active: boolean;
  created_at: string | null;
  updated_at: string | null;
}

export interface SystemThemePresetInput {
  name: string;
  description?: string;
  primary_color: string;
  accent_color: string;
  surface_tint_mode: ThemeSurfaceTintMode;
  bg_page: string | null;
  button_style: ThemeButtonStyle;
}

export interface SystemMetadata extends SystemBranding {
  active_theme?: ActiveSystemTheme;
  page_title?: string;
  login_hero_title?: string;
  login_hero_tagline?: string | null;
  hide_powered_by?: boolean;
  hide_help_menu?: boolean;
}

export function fetchPublicSystemMetadata(signal?: AbortSignal) {
  return apiFetch<SystemMetadata>({
    path: '/api/public/system-metadata',
    credentials: 'omit',
    signal
  });
}
