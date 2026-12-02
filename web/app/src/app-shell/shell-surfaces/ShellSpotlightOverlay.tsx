import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { ShellSpotlightRect, ShellSpotlightSpec } from './bridge';
import { isProgrammaticSpotlightClick, resolveSpotlightTarget } from './spotlight-query';
import {
  hideManualPopover,
  MANUAL_POPOVER_LAYER_STYLE,
  promoteManualPopover,
  promoteShellSurfacePopovers
} from './top-layer';
import './shell-spotlight.css';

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

export function ShellSpotlightOverlay({
  targetId,
  spec: rawSpec,
  onGeometryChange,
  onTargetClick,
  onBackdropClick
}: {
  targetId?: string | null;
  spec?: ShellSpotlightSpec | null;
  onGeometryChange?: (
    found: boolean,
    rect: ShellSpotlightRect | null,
    viewport: { width: number; height: number }
  ) => void;
  onTargetClick?: () => void;
  onBackdropClick?: () => void;
}) {
  const spec: ShellSpotlightSpec | null =
    rawSpec ?? (targetId ? { targetId } : null);
  const specKey = spec ? JSON.stringify(spec) : null;
  // The key controls observation lifetime, but the resolver uses the original spec.
  const readCommittedSpec = useEffectEvent(() => spec);
  const layerRef = useRef<HTMLDivElement>(null);
  const overlay = useRef<HTMLDivElement>(null);
  const targetRef = useRef<Element | null>(null);
  const lastRectRef = useRef<ShellSpotlightRect | null>(null);
  const lastViewportRef = useRef<{ width: number; height: number }>({
    width: typeof window !== 'undefined' ? window.innerWidth : 1280,
    height: typeof window !== 'undefined' ? window.innerHeight : 800
  });
  const onGeometryRef = useRef(onGeometryChange);
  const onTargetClickRef = useRef(onTargetClick);
  const onBackdropClickRef = useRef(onBackdropClick);
  onGeometryRef.current = onGeometryChange;
  onTargetClickRef.current = onTargetClick;
  onBackdropClickRef.current = onBackdropClick;

  const [cutout, setCutout] = useState<ShellSpotlightRect | null>(null);
  const [viewport, setViewport] = useState(lastViewportRef.current);

  useLayoutEffect(() => {
    const committedSpec = readCommittedSpec();
    if (!committedSpec) {
      targetRef.current = null;
      lastRectRef.current = null;
      setCutout(null);
      return;
    }

    const activeSpec = committedSpec;
    const layer = layerRef.current;
    const padding = activeSpec.backdrop ? (activeSpec.padding ?? 6) : 0;
    const observedShadows = new Set<ShadowRoot>();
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
      const targetChanged = next !== targetRef.current;
      if (next !== targetRef.current) {
        if (targetRef.current) sizes.unobserve(targetRef.current);
        targetRef.current = next;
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

      const ring = overlay.current;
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
        lastViewportRef.current.width !== vw ||
        lastViewportRef.current.height !== vh;
      const rectChanged = !sameRect(lastRectRef.current, nextRect);
      if (targetChanged || rectChanged) {
        promoteManualPopover(layerRef.current);
        promoteShellSurfacePopovers();
      }
      if (vpChanged || rectChanged) {
        lastRectRef.current = nextRect;
        lastViewportRef.current = { width: vw, height: vh };
        setCutout(nextRect);
        setViewport({ width: vw, height: vh });
        onGeometryRef.current?.(Boolean(nextRect), nextRect, { width: vw, height: vh });
      }
    }

    changes.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['data-guide-target']
    });
    attachShadowObservers();
    promoteManualPopover(layerRef.current);
    promoteShellSurfacePopovers();
    window.addEventListener('scroll', update, true);
    window.addEventListener('resize', update);
    update();
    // Poll briefly while async page chunks or Shadow DOM blocks finish mounting.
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
  }, [specKey]);

  // Capture clicks on the real highlighted target element so plugins can advance steps interactively.
  useEffect(() => {
    if (specKey === null) return;
    const handleClick = (event: MouseEvent) => {
      if (isProgrammaticSpotlightClick()) return;
      const target = targetRef.current;
      if (!target) return;
      const path = typeof event.composedPath === 'function' ? event.composedPath() : [];
      if (path.includes(target) || (event.target instanceof Node && target.contains(event.target))) {
        onTargetClickRef.current?.();
      }
    };
    window.addEventListener('click', handleClick, true);
    return () => window.removeEventListener('click', handleClick, true);
  }, [specKey]);

  if (!spec) return null;

  const showBackdrop = spec.backdrop === true;
  const interactive = spec.interactive !== false;
  const handleBackdropClick = () => onBackdropClickRef.current?.();

  return createPortal(
    <div
      ref={layerRef}
      popover="manual"
      data-shell-spotlight-el="true"
      style={{ ...MANUAL_POPOVER_LAYER_STYLE, zIndex: 2147483640 }}
    >
      {showBackdrop && cutout ? (
        <>
          <div
            data-shell-spotlight-el="true"
            className="shell-surface-spotlight-backdrop"
            style={{ top: 0, left: 0, width: '100vw', height: `${cutout.top}px` }}
            onClick={handleBackdropClick}
            aria-hidden="true"
          />
          <div
            data-shell-spotlight-el="true"
            className="shell-surface-spotlight-backdrop"
            style={{
              top: `${cutout.bottom}px`,
              left: 0,
              width: '100vw',
              height: `${Math.max(0, viewport.height - cutout.bottom)}px`
            }}
            onClick={handleBackdropClick}
            aria-hidden="true"
          />
          <div
            data-shell-spotlight-el="true"
            className="shell-surface-spotlight-backdrop"
            style={{
              top: `${cutout.top}px`,
              left: 0,
              width: `${cutout.left}px`,
              height: `${cutout.height}px`
            }}
            onClick={handleBackdropClick}
            aria-hidden="true"
          />
          <div
            data-shell-spotlight-el="true"
            className="shell-surface-spotlight-backdrop"
            style={{
              top: `${cutout.top}px`,
              left: `${cutout.right}px`,
              width: `${Math.max(0, viewport.width - cutout.right)}px`,
              height: `${cutout.height}px`
            }}
            onClick={handleBackdropClick}
            aria-hidden="true"
          />
          {!interactive ? (
            <div
              data-shell-spotlight-el="true"
              className="shell-surface-spotlight-blocker"
              style={{
                top: `${cutout.top}px`,
                left: `${cutout.left}px`,
                width: `${cutout.width}px`,
                height: `${cutout.height}px`
              }}
              aria-hidden="true"
            />
          ) : null}
        </>
      ) : showBackdrop ? (
        <div
          data-shell-spotlight-el="true"
          className="shell-surface-spotlight-backdrop shell-surface-spotlight-backdrop--full"
          onClick={handleBackdropClick}
          aria-hidden="true"
        />
      ) : null}
      <div
        data-shell-spotlight-el="true"
        hidden={!cutout}
        ref={overlay}
        className={`shell-surface-spotlight${showBackdrop ? ' shell-surface-spotlight--backdrop' : ''}`}
        style={
          cutout
            ? {
                left: `${cutout.left}px`,
                top: `${cutout.top}px`,
                width: `${cutout.width}px`,
                height: `${cutout.height}px`,
                borderRadius: spec.radius !== undefined ? `${spec.radius}px` : undefined
              }
            : undefined
        }
        aria-hidden="true"
      />
    </div>,
    document.body
  );
}
