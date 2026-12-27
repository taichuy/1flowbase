import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { useBlockI18n } from '../hooks/runtime-i18n/use-block-i18n';
import { frontstagePageTreeQueryOptions } from './page-tree';
import { mobilePages } from './mobile-pages';
import { useMobileNavigation } from './mobile-navigation';
export function useMobilePages() {
  const mobile = useMobileNavigation();
  const { workspaceId, scope } = mobile;
  const tree = useQuery(frontstagePageTreeQueryOptions(workspaceId, scope));
  const runtime = useBlockI18n(workspaceId, Boolean(workspaceId && tree.data));
  const { t } = useTranslation('appShell');
  const pages = mobilePages(tree.data ?? []);
  function title(text?: string | null) {
    return text?.trim() ? runtime.t(text.trim()) : t('auto.unnamed_page');
  }
  return { ...mobile, tree, pages, title };
}
