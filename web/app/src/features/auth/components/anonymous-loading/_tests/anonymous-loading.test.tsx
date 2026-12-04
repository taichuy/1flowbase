import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { AnonymousLoadingState } from '../AnonymousLoadingState';
import { WorkspaceShellSkeleton } from '../WorkspaceShellSkeleton';

const storageKey = '1flowbase.ui.locale_preference';
let previousLocale: string | null;
beforeEach(() => {
  previousLocale = localStorage.getItem(storageKey);
  localStorage.removeItem(storageKey);
});
afterEach(() => {
  if (previousLocale !== null) localStorage.setItem(storageKey, previousLocale);
});

test('loading preserves status, compact skeleton rows, spinner and caller classes', () => {
  const view = render(
    <AnonymousLoadingState compact fullscreen className="overlay" />
  );
  expect(screen.getByRole('status', { name: 'thinking' })).toHaveClass(
    'loading-state--compact',
    'loading-state--fullscreen',
    'overlay'
  );
  expect(view.container.querySelectorAll('li')).toHaveLength(3);
  expect(view.container.querySelector('svg')).toHaveAttribute(
    'viewBox',
    '0 0 1024 1024'
  );
  expect(view.container.querySelector('.anonymous-loading__title')).toHaveStyle({ width: '38%' });
  view.rerender(<AnonymousLoadingState />);
  expect(view.container.querySelectorAll('li')).toHaveLength(5);
  expect(view.container.querySelector('.anonymous-loading__title')).toHaveStyle({ width: '28%' });
});
test('SSR switches omit only requested visuals, not the accessible status', () => {
  const view = render(
    <AnonymousLoadingState showSpinner={false} showSkeleton={false} />
  );
  expect(screen.getByRole('status', { name: 'thinking' })).toBeInTheDocument();
  expect(view.container.querySelector('svg')).toBeNull();
  expect(view.container.querySelector('li')).toBeNull();
});

test('the anonymous spinner and workspace skeleton keep the fixed thinking label with a Chinese URL', () => {
  const previous = location.href;
  try {
    history.replaceState(null, '', '?language=zh');
    render(<><AnonymousLoadingState /><WorkspaceShellSkeleton /></>);
    expect(screen.getAllByRole('status', { name: 'thinking' })).toHaveLength(2);
    expect(screen.getByText('thinking')).toBeVisible();
  } finally {
    history.replaceState(null, '', previous);
  }
});

test('the loader does not read locale storage, even when access is denied', () => {
  const previous = location.href;
  const storage = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
    throw new DOMException('Storage unavailable', 'SecurityError');
  });
  try {
    history.replaceState(null, '', '?language=zh');
    render(<AnonymousLoadingState />);
    expect(screen.getByRole('status', { name: 'thinking' })).toBeVisible();
    expect(storage).not.toHaveBeenCalled();
  } finally {
    storage.mockRestore();
    history.replaceState(null, '', previous);
  }
});
