import type { ShellSpotlightRect, ShellSpotlightSpec } from '../bridge';
import { resolveSpotlightTarget } from '../spotlight-query';
import { hideManualPopover, promoteManualPopover, promoteShellSurfacePopovers } from '../top-layer';

export type SpotlightGeometry = {
  cutout: ShellSpotlightRect | null;
  viewport: { width: number; height: number };
};

export type SpotlightObservation = {
  target: Element | null;
  geometry: SpotlightGeometry;
};

function sameRect(a: ShellSpotlightRect | null, b: ShellSpotlightRect | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    Math.abs(a.left - b.left) < 0.5 &&
    Math.abs(a.top - b.top) < 0.5 &&
    Math.abs(a.width - b.width) < 0.5 &&
    Math.abs(a.height - b.height) < 0.5
  );
}

/** Observe one committed query and its portal nodes until cleanup. */
export function observeSpotlight(
  activeSpec: ShellSpotlightSpec,
  layer: HTMLDivElement | null,
  ring: HTMLDivElement | null,
  observation: SpotlightObservation,
  publishGeometry: (geometry: SpotlightGeometry) => void
): () => void {
  const padding = activeSpec.backdrop ? (activeSpec.padding ?? 6) : 0;
  const observedShadows = new Set<ShadowRoot>();
  let observedTarget: Element | null = null;
  let scrolledTarget: Element | null = null;
  let lastScrollAt = 0;

  const sizes = new ResizeObserver(() => update());
  const changes = new MutationObserver((records) => {
    const relevant = records.some((r) => {
      const node = r.target;
      return !(
        node instanceof Element &&
        (node.hasAttribute('data-shell-spotlight-el') ||
          node.closest('[data-shell-spotlight-el="true"]') ||
          node.closest('[data-shell-surface-root="true"]'))
      );
    });
    if (!relevant) return;
    attachShadowObservers();
    update();
  });

  function attachShadowObservers() {
    const all = document.querySelectorAll('*');
    for (const el of all) {
      if (el.getAttribute('data-shell-surface-root') === 'true') continue;
      if (el.shadowRoot && !observedShadows.has(el.shadowRoot)) {
        observedShadows.add(el.shadowRoot);
        changes.observe(el.shadowRoot, {
          childList: true,
          subtree: true,
          attributes: true,
          attributeFilter: ['data-guide-target', 'data-flowbase-native-overlay-state']
        });
      }
    }
  }

  function update() {
    const vw = window.innerWidth || 1280;
    const vh = window.innerHeight || 800;
    const next = resolveSpotlightTarget(activeSpec);
    const targetChanged = next !== observation.target;
    observation.target = next;
    // A new query owns a new observer, even if it resolves to the same element.
    if (next !== observedTarget) {
      if (observedTarget) sizes.unobserve(observedTarget);
      observedTarget = next;
      scrolledTarget = null;
      if (next) {
        sizes.observe(next);
      }
    }
    if (next && activeSpec.backdrop) {
      const raw = next.getBoundingClientRect();
      const outOfView = raw.height > 0 && raw.height < vh * 0.65 && (raw.top < 48 || raw.bottom > vh - 36);
      const now = Date.now();
      if (outOfView && (next !== scrolledTarget || now - lastScrollAt > 180)) {
        scrolledTarget = next;
        lastScrollAt = now;
        try {
          next.scrollIntoView({
            behavior: 'auto',
            block: 'center',
            inline: 'nearest'
          });
        } catch {
          // Ignore unsupported scrollIntoView in jsdom.
        }
      }
    }

    const rawRect = next?.getBoundingClientRect();
    const found = Boolean(rawRect && rawRect.width > 0 && rawRect.height > 0);
    const nextRect: ShellSpotlightRect | null = found && rawRect
      ? (() => {
          const rawRight =
            typeof rawRect.right === 'number'
              ? rawRect.right
              : rawRect.left + rawRect.width;
          const rawBottom =
            typeof rawRect.bottom === 'number'
              ? rawRect.bottom
              : rawRect.top + rawRect.height;
          const left = Math.max(0, rawRect.left - padding);
          const top = Math.max(0, rawRect.top - padding);
          const right = Math.min(vw, rawRight + padding);
          const bottom = Math.min(vh, rawBottom + padding);
          return {
            left,
            top,
            right,
            bottom,
            width: Math.max(0, right - left),
            height: Math.max(0, bottom - top)
          };
        })()
      : null;

    if (ring) {
      ring.hidden = !nextRect;
      if (nextRect) {
        Object.assign(ring.style, {
          left: `${nextRect.left}px`,
          top: `${nextRect.top}px`,
          width: `${nextRect.width}px`,
          height: `${nextRect.height}px`,
          borderRadius: activeSpec.radius !== undefined ? `${activeSpec.radius}px` : ''
        });
      }
    }

    const vpChanged =
      observation.geometry.viewport.width !== vw ||
      observation.geometry.viewport.height !== vh;
    const rectChanged = !sameRect(observation.geometry.cutout, nextRect);
    if (targetChanged || rectChanged) {
      promoteManualPopover(layer);
      promoteShellSurfacePopovers();
    }
    if (vpChanged || rectChanged) {
      observation.geometry = { cutout: nextRect, viewport: { width: vw, height: vh } };
      publishGeometry(observation.geometry);
    }
  }

  changes.observe(document.body, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ['data-guide-target']
  });
  attachShadowObservers();
  promoteManualPopover(layer);
  promoteShellSurfacePopovers();
  window.addEventListener('scroll', update, true);
  window.addEventListener('resize', update);
  update();
  // A shadow root can attach after its host without a light-DOM mutation.
  const poll = window.setInterval(() => {
    attachShadowObservers();
    update();
  }, 160);

  return () => {
    window.clearInterval(poll);
    changes.disconnect();
    sizes.disconnect();
    window.removeEventListener('scroll', update, true);
    window.removeEventListener('resize', update);
    hideManualPopover(layer);
  };
}
