import { fireEvent, render, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { ShellSpotlightOverlay } from '../ShellSpotlightOverlay';

test('tracks a late-mounted target, updates viewport coordinates on scroll, clears on removal', async () => {
  const escape = vi.fn((value: string) => value.replaceAll('"', '\\"'));
  vi.stubGlobal('CSS', { ...globalThis.CSS, escape });
  const targetId = 'special"target';
  const view = render(<ShellSpotlightOverlay targetId={targetId} />);
  const target = document.createElement('button');
  target.dataset.guideTarget = targetId;
  let left = 11;
  target.getBoundingClientRect = () =>
    ({ left, top: 3, width: 100, height: 22 }) as DOMRect;
  try {
    document.body.appendChild(target);
    const ring = document.querySelector<HTMLElement>(
      '.shell-surface-spotlight'
    )!;
    await waitFor(() => expect(ring).toBeVisible());
    expect(escape).toHaveBeenCalledWith(targetId);
    expect(ring.style.left).toBe('11px');
    left = 42;
    fireEvent.scroll(window);
    expect(ring.style.left).toBe('42px');
    target.remove();
    await waitFor(() => expect(ring).not.toBeVisible());
    view.rerender(<ShellSpotlightOverlay targetId={null} />);
    expect(ring.isConnected).toBe(false);
  } finally {
    target.remove();
    view.unmount();
    vi.unstubAllGlobals();
  }
});

test('supports backdrop 4-panel cutout, shadow DOM piercing, geometry reporting and target click callback', async () => {
  const host = document.createElement('div');
  const shadow = host.attachShadow({ mode: 'open' });
  const btn = document.createElement('button');
  btn.textContent = '创建应用';
  btn.getBoundingClientRect = () =>
    ({ left: 100, top: 80, width: 120, height: 36, right: 220, bottom: 116 }) as DOMRect;
  shadow.appendChild(btn);
  document.body.appendChild(host);

  const onGeometry = vi.fn();
  const onTargetClick = vi.fn();
  const view = render(
    <ShellSpotlightOverlay
      spec={{ selector: 'button', textIncludes: '创建应用', backdrop: true, padding: 6 }}
      onGeometryChange={onGeometry}
      onTargetClick={onTargetClick}
    />
  );
  try {
    await waitFor(() =>
      expect(document.querySelectorAll('.shell-surface-spotlight-backdrop').length).toBe(4)
    );
    expect(onGeometry).toHaveBeenCalledWith(
      true,
      expect.objectContaining({ left: 94, top: 74, width: 132, height: 48 }),
      expect.any(Object)
    );
    fireEvent.click(btn);
    expect(onTargetClick).toHaveBeenCalledTimes(1);
  } finally {
    host.remove();
    view.unmount();
  }
});
