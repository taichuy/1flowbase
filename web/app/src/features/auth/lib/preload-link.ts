export function hasModulePreload(resolvedHref: string): boolean {
  for (const el of document.querySelectorAll<HTMLLinkElement>(
    'link[rel="modulepreload"]'
  )) {
    if (el.href === resolvedHref) return true;
  }
  return false;
}

export function createLowPriorityPreload(href: string): HTMLLinkElement {
  return Object.assign(document.createElement('link'), {
    rel: 'modulepreload',
    href,
    crossOrigin: 'anonymous',
    fetchPriority: 'low'
  });
}
