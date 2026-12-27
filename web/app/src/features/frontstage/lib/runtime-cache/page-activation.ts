import type { QueryClient } from '@tanstack/react-query';
export interface ActivePage {
  slug: string;
  pageId: string;
  tabRef?: string;
  tabId: string;
  isProtected: () => boolean;
  changed: () => void;
  applied: () => void;
  denied: () => void;
  fallback: () => Promise<void>;
}
export interface PageActivation {
  activate: (page: ActivePage) => () => void;
  refresh: () => boolean;
}
export const pageActivation = new WeakMap<QueryClient, PageActivation>();
