import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test } from 'vitest';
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
  expect(view.container.querySelector('h3')).toHaveStyle({ width: '38%' });
  view.rerender(<AnonymousLoadingState />);
  expect(view.container.querySelectorAll('li')).toHaveLength(5);
  expect(view.container.querySelector('h3')).toHaveStyle({ width: '28%' });
});
test('SSR switches omit only requested visuals, not the accessible status', () => {
  const view = render(
    <AnonymousLoadingState showSpinner={false} showSkeleton={false} />
  );
  expect(screen.getByRole('status', { name: 'thinking' })).toBeInTheDocument();
  expect(view.container.querySelector('svg')).toBeNull();
  expect(view.container.querySelector('li')).toBeNull();
});

test('the anonymous spinner and workspace skeleton use the URL locale without a provider', () => {
  const previous = location.href;
  try {
    history.replaceState(null, '', '?language=zh');
    render(<><AnonymousLoadingState /><WorkspaceShellSkeleton /></>);
    expect(screen.getAllByRole('status', { name: '正在加载' })).toHaveLength(2);
    expect(screen.getByText('正在加载')).toBeVisible();
  } finally {
    history.replaceState(null, '', previous);
  }
});
