import type { ActiveSystemTheme } from '@1flowbase/api-client';

export interface PublicSystemMetadataSeed {
  active_theme?: ActiveSystemTheme;
  system_name?: string;
  logo_url?: string | null;
  hide_login_tagline?: boolean;
  system_description?: string | null;
  filing_html?: string | null;
  page_title?: string;
  login_hero_title?: string;
  login_hero_tagline?: string | null;
  hide_powered_by?: boolean;
  hide_help_menu?: boolean;
}

export const SYSTEM_METADATA_INVALIDATE_EVENT =
  '1flowbase:system-metadata-invalidate';

export function notifySystemMetadataChanged(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(SYSTEM_METADATA_INVALIDATE_EVENT));
  }
}

const brandingKey = '1flowbase.ui.branding';

let seededPublicSystemMetadata: PublicSystemMetadataSeed | undefined;
try {
  const stored = localStorage.getItem(brandingKey);
  if (stored) seededPublicSystemMetadata = JSON.parse(stored);
} catch { /* Leave the seed empty. */ }

let seededAtTimestamp = 0;

export function setSeededPublicSystemMetadata(
  metadata: PublicSystemMetadataSeed | undefined
): void {
  if (!metadata) return;
  seededPublicSystemMetadata = {
    ...seededPublicSystemMetadata,
    ...metadata
  };
  seededAtTimestamp = Date.now();
  try {
    localStorage.setItem(brandingKey, JSON.stringify(seededPublicSystemMetadata, (key, value) =>
      key === 'active_theme' ? undefined : value?.trim?.() ?? value
    ));
  } catch { /* Storage is optional. */ }
  const { active_theme } = metadata;
  if (active_theme) {
    const apply = (store: typeof import('../../state/system-theme-store')) => {
      if (seededPublicSystemMetadata?.active_theme === active_theme)
        store.syncActiveSystemTheme(active_theme);
    };
    void import('../../state/system-theme-store').then(apply, () => undefined);
  }
}

export const getSeededPublicSystemMetadata = () => seededPublicSystemMetadata;
export const getSeededPublicSystemMetadataUpdatedAt = () => seededAtTimestamp;
export function resetSeededPublicSystemMetadataForTests(): void {
  seededPublicSystemMetadata = undefined;
  seededAtTimestamp = 0;
}
