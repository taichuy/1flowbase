import type { ThemeConfig } from 'antd';
import { deriveSystemTheme } from '@1flowbase/ui/theme-derivation';
import { useMemo } from 'react';

import { useSystemThemeStore } from '../../../../../state/system-theme-store';
import { FRONTSTAGE_DESIGN_BLUE } from '../../design-mode-theme';

/** Measured from the local NocoBase configuration and table-action buttons. */
export const BLOCK_BUTTON_METRICS = {
  fontSize: 14,
  fontWeight: 400,
  height: 28,
  paddingInline: 11,
  gap: 4,
  borderRadius: 6
} as const;

export const BLOCK_BUTTON_THEME: ThemeConfig = {
  components: {
    Button: {
      fontWeight: BLOCK_BUTTON_METRICS.fontWeight,
      contentFontSizeSM: BLOCK_BUTTON_METRICS.fontSize,
      controlHeightSM: BLOCK_BUTTON_METRICS.height,
      paddingInlineSM: BLOCK_BUTTON_METRICS.paddingInline,
      iconGap: BLOCK_BUTTON_METRICS.gap,
      borderRadiusSM: BLOCK_BUTTON_METRICS.borderRadius
    }
  }
};

/** Override the brand theme's explicit component accents only while designing. */
function createBlockDesignTheme(
  seed?: Parameters<typeof deriveSystemTheme>[0]
): ThemeConfig {
  // Ant Design derives color ramps from concrete color values, not CSS var() expressions.
  const vars = deriveSystemTheme(seed).cssVars;
  const primary = vars['--color-accent-text'];
  const strong = vars['--color-accent-strong'];
  return {
    token: {
      colorLink: primary,
      colorLinkHover: strong,
      colorPrimary: primary,
      colorPrimaryHover: strong,
      colorPrimaryActive: strong
    },
    components: {
      Button: {
        ...BLOCK_BUTTON_THEME.components?.Button,
        colorPrimary: primary,
        colorPrimaryHover: strong,
        colorPrimaryActive: strong,
        primaryColor: '#fff',
        defaultColor: primary,
        defaultBorderColor: FRONTSTAGE_DESIGN_BLUE.borderHover,
        defaultHoverColor: strong,
        defaultHoverBorderColor: strong,
        defaultHoverBg: FRONTSTAGE_DESIGN_BLUE.bgHover,
        defaultActiveColor: strong,
        defaultActiveBorderColor: strong,
        defaultActiveBg: FRONTSTAGE_DESIGN_BLUE.bgSelected
      },
      Input: {
        hoverBorderColor: primary,
        activeBorderColor: primary,
        activeShadow: FRONTSTAGE_DESIGN_BLUE.halo
      },
      Select: {
        hoverBorderColor: primary,
        activeBorderColor: primary,
        activeOutlineColor: FRONTSTAGE_DESIGN_BLUE.borderSelected
      }
    }
  };
}

export const BLOCK_DESIGN_THEME = createBlockDesignTheme();

export function useBlockDesignTheme(): ThemeConfig {
  const seed = useSystemThemeStore(
    (state) => state.previewTheme ?? state.activeTheme
  );
  return useMemo(
    () => (seed ? createBlockDesignTheme(seed) : BLOCK_DESIGN_THEME),
    [seed]
  );
}
