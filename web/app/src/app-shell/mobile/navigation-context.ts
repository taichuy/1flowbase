import { createContext, useContext } from 'react';
import type { AccountPanel } from '../../shared/surface';

export type Navigation = {
  tab?: 'ai' | 'inbox';
  panel?: AccountPanel;
  open: (panel: AccountPanel) => void;
  back: () => void;
  close: () => void;
};
export const NavigationContext = createContext<Navigation | null>(null);
export function useMobilePage() {
  const navigation = useContext(NavigationContext);
  if (!navigation) throw Error('Missing mobile navigation');
  return navigation;
}
