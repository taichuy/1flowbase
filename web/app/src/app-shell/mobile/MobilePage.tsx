import { useHostBack } from './host-back';
import { createContext, useContext, useState, type ReactNode } from 'react';
import { useRouter, useRouterState } from '@tanstack/react-router';
import ArrowLeftOutlined from '@ant-design/icons/es/icons/ArrowLeftOutlined';
import CloseOutlined from '@ant-design/icons/es/icons/CloseOutlined';
import { useTranslation } from 'react-i18next';
import {
  accountPanel,
  accountPresentation,
  rendererFor,
  type AccountPanel
} from '../../shared/surface';
import './mobile-page.css';

type Navigation = {
  tab?: 'ai' | 'inbox';
  panel?: AccountPanel;
  open: (panel: AccountPanel) => void;
  back: () => void;
  close: () => void;
};
const NavigationContext = createContext<Navigation | null>(null);
export function useMobilePage() {
  const navigation = useContext(NavigationContext);
  if (!navigation) throw Error('Missing mobile navigation');
  return navigation;
}
export function MobileNavigation({
  routed,
  children
}: {
  routed: boolean;
  children: ReactNode;
}) {
  const [panel, setPanel] = useState<AccountPanel>();
  if (routed) return <RoutedNavigation>{children}</RoutedNavigation>;
  const dismiss = () => setPanel(undefined);
  return (
    <NavigationContext.Provider
      value={{ panel, open: setPanel, back: dismiss, close: dismiss }}
    >
      {children}
    </NavigationContext.Provider>
  );
}
function RoutedNavigation({ children }: { children: ReactNode }) {
  const router = useRouter();
  const location = useRouterState({ select: (s) => s.location });
  const profile = location.pathname.replace(/\/$/, '') === '/me';
  const tab =
    profile &&
    'tab' in location.search &&
    (location.search.tab === 'ai' || location.search.tab === 'inbox')
      ? location.search.tab
      : undefined;
  const id =
    profile && !tab
      ? accountPanel(
          'panel' in location.search ? location.search.panel : undefined
        )
      : undefined;
  const panel =
    id && rendererFor(`account.${id}`) === 'mobile' ? id : undefined;
  function open(next: AccountPanel) {
    void router.navigate({
      to: '/me',
      search: { panel: next },
      resetScroll: accountPresentation[next] === 'page',
      state: (prev) => ({ ...prev, fromMobileMe: true })
    });
  }
  function close() {
    if (
      'fromMobileMe' in location.state &&
      location.state.fromMobileMe === true
    )
      router.history.back();
    else void router.navigate({ to: '/me', replace: true });
  }
  useHostBack(Boolean(panel), close);
  function back() {
    if (router.history.canGoBack()) router.history.back();
    else close();
  }
  return (
    <NavigationContext.Provider value={{ tab, panel, open, back, close }}>
      {children}
    </NavigationContext.Provider>
  );
}
export function MobilePage({
  title,
  children
}: {
  title: string;
  children: ReactNode;
}) {
  const { t } = useTranslation('appShell');
  const { back, close } = useMobilePage();
  return (
    <section className="mobile-detail">
      <header data-window-workspace-top-inset>
        <button aria-label={t('dock.previous')} onClick={back}>
          <ArrowLeftOutlined />
        </button>
        <h1>{title}</h1>
        <button aria-label={t('dock.close')} onClick={close}>
          <CloseOutlined />
        </button>
      </header>
      {children}
    </section>
  );
}
