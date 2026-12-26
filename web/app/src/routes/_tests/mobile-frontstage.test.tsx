import { useContext } from 'react';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import { MobileFrontstage } from '../MobileFrontstage';
import { MobileHomePath } from '../mobile-home-path';
import { FRONTSTAGE_SLUG_PAGE_TAB_PATH } from '../route-config';
import { resetAuthStore, useAuthStore } from '../../state/auth-store';

const route = vi.hoisted(() => ({ profile: false }));
vi.mock('@tanstack/react-router', () => ({
  Outlet: () => <div>profile</div>,
  useRouterState: ({ select }: { select: (state: unknown) => unknown }) =>
    select({
      matches: [
        route.profile
          ? { pathname: '/me' }
          : {
              pathname: '/work/pages/a/tabs/b',
              fullPath: FRONTSTAGE_SLUG_PAGE_TAB_PATH,
              params: { slug: 'work', pageId: 'a', tabRef: 'b' },
              status: 'success'
            }
      ],
      location: { pathname: '/me' }
    })
}));
function Page() {
  return <input aria-label="draft" />;
}
function Home() {
  return <a href={useContext(MobileHomePath)}>home</a>;
}
function view() {
  return (
    <MobileFrontstage Page={Page}>
      {(body) => (
        <>
          <Home />
          {body}
        </>
      )}
    </MobileFrontstage>
  );
}
afterEach(() => {
  resetAuthStore();
  route.profile = false;
});
test('keeps the committed page and tab across dock navigation, but not across sessions', () => {
  const ui = render(view());
  try {
    const input = screen.getByLabelText('draft');
    fireEvent.change(input, { target: { value: 'work in progress' } });
    route.profile = true;
    ui.rerender(view());
    expect(input.closest('[hidden]')).not.toBeNull();
    expect(screen.getByText('home').getAttribute('href')).toBe(
      '/work/pages/a/tabs/b'
    );
    route.profile = false;
    ui.rerender(view());
    expect(screen.getByDisplayValue('work in progress')).toBe(input);
    route.profile = true;
    ui.rerender(view());
    act(() => useAuthStore.setState({ csrfToken: 'other-session' }));
    expect(input.isConnected).toBe(false);
    expect(screen.getByText('home').getAttribute('href')).toBe('/');
  } finally {
    ui.unmount();
  }
});
