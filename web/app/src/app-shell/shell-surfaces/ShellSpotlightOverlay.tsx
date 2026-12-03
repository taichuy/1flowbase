import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { ShellSpotlightRect, ShellSpotlightSpec } from './bridge';
import { observeSpotlight, type SpotlightObservation } from './observation/observe-spotlight';
import { isProgrammaticSpotlightClick } from './spotlight-query';
import { MANUAL_POPOVER_LAYER_STYLE } from './top-layer';
import './shell-spotlight.css';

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
  const observation = useRef<SpotlightObservation>({
    target: null,
    geometry: {
      cutout: null,
      viewport: {
        width: typeof window !== 'undefined' ? window.innerWidth : 1280,
        height: typeof window !== 'undefined' ? window.innerHeight : 800
      }
    }
  });
  const onGeometryRef = useRef(onGeometryChange);
  const onTargetClickRef = useRef(onTargetClick);
  const onBackdropClickRef = useRef(onBackdropClick);
  onGeometryRef.current = onGeometryChange;
  onTargetClickRef.current = onTargetClick;
  onBackdropClickRef.current = onBackdropClick;

  const [{ cutout, viewport }, setGeometry] = useState(observation.current.geometry);

  useLayoutEffect(() => {
    const committedSpec = readCommittedSpec();
    const current = observation.current;
    if (!committedSpec) {
      current.target = null;
      if (current.geometry.cutout) {
        current.geometry = { ...current.geometry, cutout: null };
        setGeometry(current.geometry);
      }
      return;
    }

    return observeSpotlight(committedSpec, layerRef.current, overlay.current, current, (geometry) => {
      setGeometry(geometry);
      onGeometryRef.current?.(Boolean(geometry.cutout), geometry.cutout, { ...geometry.viewport });
    });
  }, [specKey]);

  // Capture clicks on the real highlighted target element so plugins can advance steps interactively.
  useEffect(() => {
    if (specKey === null) return;
    const handleClick = (event: MouseEvent) => {
      if (isProgrammaticSpotlightClick()) return;
      const target = observation.current.target;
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
