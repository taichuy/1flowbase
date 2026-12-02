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
    expect(ring).toHaveStyle({ left: '11px' });
    left = 42;
    fireEvent.scroll(window);
    expect(ring).toHaveStyle({ left: '42px' });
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
