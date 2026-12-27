import { apiFetch } from '@1flowbase/api-client/auth';
import { useQuery } from '@tanstack/react-query';
import { useAuthStore } from '../../../state/auth-store';
import {
  navigationQueryStaleTime,
  selectNavigationQueryScope
} from '../../../state/navigation-query-scope';
export interface MobileNavigation {
  home_page_id: string | null;
  home_icon: string | null;
  shortcuts: { page_id: string; label: string | null; icon: string | null }[];
}
const path = '/api/console/settings/mobile-navigation';
export function saveMobileNavigation(
  body: MobileNavigation,
  csrfToken: string
) {
  return apiFetch<MobileNavigation>({ path, method: 'PUT', csrfToken, body });
}
export function useMobileNavigation(enabled = true) {
  const workspaceId = useAuthStore((s) => s.actor?.current_workspace_id) ?? '';
  const scope = useAuthStore(selectNavigationQueryScope);
  const queryKey = ['mobile-navigation', scope];
  const query = useQuery({
    queryKey,
    queryFn: () => apiFetch<MobileNavigation>({ path }),
    enabled: enabled && !!workspaceId,
    staleTime: navigationQueryStaleTime,
    retry: false
  });
  return { query, queryKey, workspaceId, scope };
}
