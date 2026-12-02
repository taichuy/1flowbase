import { fireEvent, render, waitFor } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { resolveSpotlightTarget } from '../spotlight-query';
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

test('resolves nested scopes through the scoped host and selects an exact row', () => {
  const host = document.createElement('section');
  host.id = 'query-host';
  const shadow = host.attachShadow({ mode: 'open' });
  shadow.innerHTML = `<table><tbody>${['1flowbase_zh_hans', '1flowbase'].map(name =>
    `<tr><td>${name}</td><td><button aria-label=" Edit "></button></td></tr>`
  ).join('')}</tbody></table>`;
  document.body.append(host);
  const within = { within: { selector: '#query-host' }, selector: 'td', textExact: ' 1flowbase ', highlightAncestor: 'tr' };
  try {
    expect(resolveSpotlightTarget({ within, ariaLabel: 'Edit' })).toBe(shadow.querySelector('tr:last-child button'));
    expect(resolveSpotlightTarget({ within: { ...within, textExact: 'missing' }, ariaLabel: 'Edit' })).toBeNull();
  } finally {
    host.remove();
  }
});

test('prefers a measured candidate, falling back only to non-hidden matches', () => {
  const root = document.createElement('div');
  root.innerHTML = '<button hidden></button><button aria-hidden="true"></button><button style="display:none"></button><button style="visibility:hidden"></button><button></button><button></button>';
  const measured = root.lastElementChild!;
  measured.getBoundingClientRect = () => ({ width: 12, height: 4 }) as DOMRect;
  expect(resolveSpotlightTarget({ selector: 'button' }, root)).toBe(measured);
  const fallback = measured.previousElementSibling;
  measured.remove();
  expect(resolveSpotlightTarget({ selector: 'button' }, root)).toBe(fallback);
});
