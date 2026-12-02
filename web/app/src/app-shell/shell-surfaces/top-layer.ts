export const MANUAL_POPOVER_LAYER_STYLE = {
  position: 'fixed',
  inset: 0,
  width: '100vw',
  height: '100vh',
  maxWidth: 'none',
  maxHeight: 'none',
  margin: 0,
  padding: 0,
  border: 0,
  background: 'transparent',
  overflow: 'visible',
  pointerEvents: 'none'
} as const;

export function promoteManualPopover(el: HTMLElement | null): void {
  if (!el || typeof el.showPopover !== 'function') return;
  try {
    if (el.matches(':popover-open')) {
      el.hidePopover();
    }
    el.showPopover();
  } catch {
    // Ignore when disconnected or unsupported (e.g. jsdom).
  }
}

export function hideManualPopover(el: HTMLElement | null): void {
  if (!el || typeof el.hidePopover !== 'function') return;
  try {
    if (el.matches(':popover-open')) {
      el.hidePopover();
    }
  } catch {
    // Ignore when disconnected or unsupported.
  }
}

export function promoteShellSurfacePopovers(): void {
  for (const el of document.querySelectorAll('[data-shell-surface-root="true"]')) {
    if (el instanceof HTMLElement) {
      promoteManualPopover(el);
    }
  }
}
