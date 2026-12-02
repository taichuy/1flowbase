import { useLayoutEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import './shell-spotlight.css';

export function ShellSpotlightOverlay({
  targetId
}: {
  targetId: string | null;
}) {
  const overlay = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const ring = overlay.current;
    if (!targetId || !ring) return;
    const selector = `[data-guide-target="${CSS.escape(targetId)}"]`;
    let target: Element | null = null;
    const update = () => {
      const next = document.querySelector(selector);
      if (next !== target) {
        if (target) sizes.unobserve(target);
        target = next;
        if (target) sizes.observe(target);
      }
      const rect = target?.getBoundingClientRect();
      ring.hidden = !rect?.width || !rect.height;
      if (rect)
        Object.assign(ring.style, {
          left: `${rect.left}px`,
          top: `${rect.top}px`,
          width: `${rect.width}px`,
          height: `${rect.height}px`
        });
    };
    const sizes = new ResizeObserver(update);
    const changes = new MutationObserver(update);
    changes.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['data-guide-target']
    });
    window.addEventListener('scroll', update, true);
    window.addEventListener('resize', update);
    update();
    return () => {
      changes.disconnect();
      sizes.disconnect();
      window.removeEventListener('scroll', update, true);
      window.removeEventListener('resize', update);
    };
  }, [targetId]);
  return targetId
    ? createPortal(
        <div
          hidden
          ref={overlay}
          className="shell-surface-spotlight"
          aria-hidden="true"
        />,
        document.body
      )
    : null;
}
