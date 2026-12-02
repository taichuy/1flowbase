import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { ShellSpotlightRect, ShellSpotlightSpec } from './bridge';
import './shell-spotlight.css';

function normalizeText(value: string | null | undefined): string {
  return (value ?? '').replace(/\s+/g, ' ').trim().toLowerCase();
}

function isVisibleElement(el: Element): boolean {
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

function queryDeepAll(root: ParentNode, selector: string): Element[] {
  const results: Element[] = [];
  const visit = (node: ParentNode) => {
    try {
      const matched = node.querySelectorAll(selector);
      for (const el of matched) {
        if (!el.closest('[data-shell-surface-root="true"]')) {
          results.push(el);
        }
      }
    } catch {
      return;
    }
    const all = node.querySelectorAll('*');
    for (const el of all) {
      if (el.getAttribute('data-shell-surface-root') === 'true') continue;
      if (el.shadowRoot) visit(el.shadowRoot);
    }
  };
  visit(root);
  return results;
}

function resolveSpotlightElement(spec: ShellSpotlightSpec): Element | null {
  const selector = spec.targetId?.trim()
    ? `[data-guide-target="${CSS.escape(spec.targetId.trim())}"]`
    : spec.selector?.trim();
  if (!selector) return null;

  const candidates = queryDeepAll(document, selector).filter(isVisibleElement);
  if (candidates.length === 0) return null;

  const needles = [
    ...(spec.textIncludes?.trim() ? [spec.textIncludes.trim()] : []),
    ...(spec.textAnyOf ?? []).map((item) => item.trim()).filter(Boolean)
  ].map((item) => item.toLowerCase());

  if (needles.length === 0) return candidates[0];

  let best: { el: Element; score: number } | null = null;
  for (const el of candidates) {
    const text = normalizeText(el.textContent);
    const compact = text.replace(/\s+/g, '');
    if (!text) continue;
    for (const needle of needles) {
      const compactNeedle = needle.replace(/\s+/g, '');
      const matched = text.includes(needle) || compact.includes(compactNeedle);
      if (!matched) continue;
      const exact = text === needle || compact === compactNeedle;
      // Prefer exact match, then shortest text so a leaf button/item wins over a parent container.
      const score = (exact ? 0 : 1000) + text.length;
      if (!best || score < best.score) {
        best = { el, score };
      }
    }
  }
  const matched = best?.el ?? null;
  if (!matched) return null;
  if (spec.highlightAncestor?.trim()) {
    try {
      return matched.closest(spec.highlightAncestor.trim()) ?? matched;
    } catch {
      return matched;
    }
  }
  return matched;
}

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
    if (!spec) {
      targetRef.current = null;
      lastRectRef.current = null;
      setCutout(null);
      return;
    }

    const activeSpec = spec;
    const padding = activeSpec.backdrop ? (activeSpec.padding ?? 6) : 0;
    const observedShadows = new Set<ShadowRoot>();
    let scrolledTarget: Element | null = null;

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
            attributeFilter: ['data-guide-target']
          });
        }
      }
    }

    function update() {
      const vw = window.innerWidth || 1280;
      const vh = window.innerHeight || 800;
      const next = resolveSpotlightElement(activeSpec);
      if (next !== targetRef.current) {
        if (targetRef.current) sizes.unobserve(targetRef.current);
        targetRef.current = next;
        if (next) {
          sizes.observe(next);
          if (activeSpec.backdrop && next !== scrolledTarget) {
            const raw = next.getBoundingClientRect();
            if (raw.top < 56 || raw.bottom > vh - 56) {
              scrolledTarget = next;
              try {
                next.scrollIntoView({
                  behavior: 'smooth',
                  block: 'center',
                  inline: 'nearest'
                });
              } catch {
                // Ignore unsupported smooth scroll in jsdom.
              }
            }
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
    window.addEventListener('scroll', update, true);
    window.addEventListener('resize', update);
    update();
    // Poll briefly while async page chunks or Shadow DOM blocks finish mounting.
    const poll = window.setInterval(() => {
      attachShadowObservers();
      update();
    }, 280);

    return () => {
      window.clearInterval(poll);
      changes.disconnect();
      sizes.disconnect();
      window.removeEventListener('scroll', update, true);
      window.removeEventListener('resize', update);
    };
  }, [specKey]);

  // Capture clicks on the real highlighted target element so plugins can advance steps interactively.
  useEffect(() => {
    if (!spec) return;
    const handleClick = (event: MouseEvent) => {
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
    <>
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
    </>,
    document.body
  );
}
