import type { ShellSpotlightTargetQuery } from './bridge';

type SearchRoot = Document | ShadowRoot | Element;
const excluded = '[data-shell-surface-root="true"], [data-shell-spotlight-el="true"], [hidden], [aria-hidden="true"]';

function* descendants(root: SearchRoot): Generator<Element> {
  if (root instanceof Element && root.shadowRoot) yield* descendants(root.shadowRoot);
  for (const el of root.children) {
    if (el.matches(excluded)) continue;
    yield el;
    yield* descendants(el);
  }
}

function parentAcrossShadow(el: Element): Element | null {
  const root = el.getRootNode();
  return el.parentElement ?? (root instanceof ShadowRoot ? root.host : null);
}

function isHidden(el: Element): boolean {
  if (getComputedStyle(el).visibility === 'hidden') return true;
  for (let node: Element | null = el; node; node = parentAcrossShadow(node)) {
    if (node.matches(excluded) || getComputedStyle(node).display === 'none') return true;
  }
  return false;
}

export function resolveSpotlightTarget(query: ShellSpotlightTargetQuery, root: SearchRoot = document): HTMLElement | null {
  const scope = query.within ? resolveSpotlightTarget(query.within, root) : root;
  if (!scope) return null;
  const { targetId, selector, textExact, textIncludes, textAnyOf, ariaLabel, highlightAncestor } = query;
  if (!targetId && !selector && textExact === undefined && textIncludes === undefined && !textAnyOf && ariaLabel === undefined) return null;
  const idSelector = targetId ? `[data-guide-target="${CSS.escape(targetId)}"]` : null;
  let match: HTMLElement | null = null;
  try {
    for (const el of descendants(scope)) {
      if (!(el instanceof HTMLElement) || (idSelector && !el.matches(idSelector)) || (selector && !el.matches(selector))) continue;
      if (ariaLabel !== undefined && el.getAttribute('aria-label')?.trim() !== ariaLabel.trim()) continue;
      if (textExact !== undefined && el.textContent?.replace(/\s+/g, '') !== textExact.replace(/\s+/g, '')) continue;
      if (textIncludes !== undefined && !el.textContent?.includes(textIncludes)) continue;
      if (textAnyOf && !textAnyOf.some(text => el.textContent?.includes(text))) continue;
      if (isHidden(el)) continue;
      const { width, height } = el.getBoundingClientRect();
      if (width > 0 && height > 0) {
        match = el;
        break;
      }
      match ??= el;
    }
  } catch {
    return null; // Invalid selector.
  }
  if (match && highlightAncestor) {
    try {
      const ancestor = match.closest(highlightAncestor);
      if (ancestor instanceof HTMLElement) return ancestor;
    } catch { /* Invalid ancestor selector: keep the match. */ }
  }
  return match;
}

let programmaticClickDepth = 0;

export function isProgrammaticSpotlightClick(): boolean {
  return programmaticClickDepth > 0;
}

export function clickSpotlightTarget(query: ShellSpotlightTargetQuery): boolean {
  const el = resolveSpotlightTarget(query);
  if (!el || (el as HTMLButtonElement).disabled || el.getAttribute('aria-disabled') === 'true') return false;
  try {
    el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  } catch { /* Scrolling may be unavailable in jsdom. */ }
  programmaticClickDepth += 1;
  try {
    el.click();
  } finally {
    programmaticClickDepth -= 1;
  }
  return true;
}

export function hoverSpotlightTarget(query: ShellSpotlightTargetQuery): boolean {
  const el = resolveSpotlightTarget(query);
  if (!el) return false;
  for (const type of ['pointerenter', 'pointerover', 'mouseenter', 'mouseover']) {
    const EventType = type.startsWith('pointer') ? globalThis.PointerEvent ?? MouseEvent : MouseEvent;
    const bubbles = type.endsWith('over');
    el.dispatchEvent(new EventType(type, { bubbles, composed: bubbles }));
  }
  return true;
}

export function hasSpotlightTarget(query: ShellSpotlightTargetQuery): boolean {
  return resolveSpotlightTarget(query) !== null;
}
