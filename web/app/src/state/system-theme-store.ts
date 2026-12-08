import type { ActiveSystemTheme } from '@1flowbase/api-client';
import type { SystemThemeSeed } from '@1flowbase/ui/theme-derivation';
import { create } from 'zustand';

import {
  readCachedTheme,
  writeCachedTheme
} from '../shared/theme/theme-cache';

import { publishThemeSnapshot } from '../shared/theme/publish-theme-snapshot';

interface SystemThemeState {
  activeTheme: ActiveSystemTheme | null;
  previewTheme: SystemThemeSeed | null;
  setActiveTheme: (theme: ActiveSystemTheme | null) => void;
  setPreviewTheme: (theme: SystemThemeSeed | null) => void;
}

export const useSystemThemeStore = create<SystemThemeState>((set) => ({
  activeTheme: readCachedTheme(),
  previewTheme: null,
  setActiveTheme: (activeTheme) => set({ activeTheme }),
  setPreviewTheme: (previewTheme) => set({ previewTheme })
}));

export function syncActiveSystemTheme(theme: ActiveSystemTheme): void {
  const { getState } = useSystemThemeStore;
  getState().setActiveTheme(theme);
  writeCachedTheme(theme);
  publishThemeSnapshot(
    theme,
    () => getState().activeTheme === theme,
    () => !getState().previewTheme
  );
}
