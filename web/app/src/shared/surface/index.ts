/** A host hint selects presentation only. It never grants a device or API permission. */
export type FormFactor = 'handset' | 'tablet' | 'desktop';
function viewport(): FormFactor {
  if (typeof window === 'undefined' || !window.matchMedia) return 'desktop';
  // Follow the Web shell compact breakpoint without treating a small window as an app.
  if (window.matchMedia('(max-width: 575px)').matches) return 'handset';
  return window.matchMedia('(max-width: 991px)').matches ? 'tablet' : 'desktop';
}
export function environment(
  ua = typeof navigator === 'undefined' ? '' : navigator.userAgent,
  formFactor?: FormFactor
) {
  const host = /(?:^|\s)FlowbaseAndroid\/2(?:\s|$)/u.test(ua)
    ? 'android'
    : 'browser';
  return {
    host,
    formFactor: formFactor ?? viewport()
  } as const;
}
export type SurfaceVariants<T> = {
  web: T;
  adaptive?: T;
  mobile?: T;
  android?: T;
};
export function resolveSurface<T>(
  variants: SurfaceVariants<T>,
  env = environment()
): T {
  const fallback =
    env.formFactor === 'desktop'
      ? variants.web
      : (variants.adaptive ?? variants.web);
  if (env.host === 'browser') return fallback;
  return variants[env.host] ?? variants.mobile ?? fallback;
}
// Only the host handshake grants capabilities; this registry never authorizes hardware calls.
const mobileOverride = { web: 'web', mobile: 'mobile' } as const;
export const surfaceRegistry = {
  'shell.frame': mobileOverride,
  'shell.home': mobileOverride,
  'account.me': mobileOverride,
  'account.admin': mobileOverride,
  'account.workspace': mobileOverride,
  'account.role': mobileOverride,
  'account.language': mobileOverride,
  'account.help': mobileOverride,
  'account.profile': { web: 'web' },
  settings: { web: 'web' },
  frontstage: { web: 'web' }
} as const;
export type SurfaceId = keyof typeof surfaceRegistry;
export function rendererFor(id: SurfaceId, env = environment()) {
  return resolveSurface<'web' | 'mobile'>(surfaceRegistry[id], env);
}
const panels = ['workspace', 'admin', 'role', 'language', 'help'] as const;
export type AccountPanel = (typeof panels)[number];
// Presentation is owned by built-in account screens, not customer blocks.
export const accountPresentation = {
  workspace: 'page',
  admin: 'page',
  role: 'sheet',
  language: 'sheet',
  help: 'sheet'
} as const satisfies Record<AccountPanel, 'page' | 'sheet'>;
export function accountPanel(value: unknown) {
  return panels.find((key) => key === value);
}
