import { act, renderHook } from '@testing-library/react';
import { expect, it } from 'vitest';
import { useFrontstageCanvasViewportHeight } from '../use-canvas-viewport-height';

it('uses the host content box, not the device or scrolled canvas bottom', () => {
  const host = document.createElement('main');
  host.dataset.flowbasePageViewport = '';
  const owner = host.appendChild(document.createElement('div'));
  owner.dataset.flowbaseFrontstageScrollOwner = '';
  owner.style.paddingBottom = '8px';
  const canvas = owner.appendChild(document.createElement('div'));
  let bottom = 600;
  host.getBoundingClientRect = () => new DOMRect(0, 50, 360, bottom - 50);
  canvas.getBoundingClientRect = () =>
    new DOMRect(0, 70 - host.scrollTop, 360, 999);
  const { result, unmount } = renderHook(() =>
    useFrontstageCanvasViewportHeight(canvas, true)
  );
  expect(result.current).toBe(522);
  host.scrollTop = 40;
  bottom = 440;
  act(() => {
    window.dispatchEvent(new Event('resize'));
  });
  expect(result.current).toBe(362);
  unmount();
});
