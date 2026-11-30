import type { ActiveSystemTheme } from '@1flowbase/api-client';
import type { SystemThemeSeed } from '@1flowbase/ui/theme-derivation';
import { create } from 'zustand';

import {
  applyThemeSnapshot,
  readCachedTheme,
  writeCachedTheme
} from '../shared/theme/theme-cache';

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
  void applyThemeSnapshot(
    theme,
    () => getState().activeTheme === theme,
    () => !getState().previewTheme
  ).catch(() => undefined);
}
