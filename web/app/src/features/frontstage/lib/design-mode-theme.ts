/** Shared accent palette for design-mode hover, selection, and drop targets. */
export const FRONTSTAGE_DESIGN_BLUE = {
  /** Primary accent for text and icons in design mode. */
  primary: 'var(--color-accent-text)',
  /** Darker accent for hovered text/icons. */
  primaryStrong: 'var(--color-accent-strong)',
  /** Idle outline so a configurable element reads as interactive. */
  borderIdle: 'rgba(var(--color-accent-rgb), 0.18)',
  /** Hover outline. */
  borderHover: 'rgba(var(--color-accent-rgb), 0.3)',
  /** Selected outline. */
  borderSelected: 'rgba(var(--color-accent-rgb), 0.4)',
  /** Hover background wash. */
  bgHover: 'rgba(var(--color-accent-rgb), 0.06)',
  /** Selected background wash. */
  bgSelected: 'rgba(var(--color-accent-rgb), 0.12)',
  /** Dashed outline for drop targets / empty affordances. */
  dashed: 'rgba(var(--color-accent-rgb), 0.36)',
  /** Dashed-target background wash. */
  bgDashed: 'rgba(var(--color-accent-rgb), 0.07)',
  /** 1px focus-halo used on hover framing. */
  halo: '0 0 0 1px rgba(var(--color-accent-rgb), 0.35)',
  /** Floating toolbar chrome. */
  toolbarBorder: 'rgba(var(--color-accent-rgb), 0.2)',
  toolbarShadow: '0 8px 24px rgb(from var(--color-accent-text) r g b / 0.16)',
  /** Small pill label ("代码区块" etc.) chrome. */
  labelBg: 'rgba(var(--color-accent-rgb), 0.1)',
  labelText: 'var(--color-accent-text)'
} as const;

export type FrontstageDesignBluePalette = typeof FRONTSTAGE_DESIGN_BLUE;
