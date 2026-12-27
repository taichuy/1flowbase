import { ApiClientError } from '@1flowbase/api-client';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { useAuthStore } from '../../../../state/auth-store';
import { resolveAppLocale } from '../../../../shared/i18n/locales';
import { createFrontstageBlockCatalogPermissionFingerprint } from '../../api/block-catalog-scope';
import { fetchFrontstageRuntimeI18nCatalog } from '../../api/runtime-i18n';
import { createBlockI18n } from '../../lib/runtime-i18n/translator';

export function useBlockI18n(workspaceId: string, active: boolean) {
  const { i18n } = useTranslation();
  const locale = resolveAppLocale(i18n.resolvedLanguage ?? i18n.language);
  const actor = useAuthStore((state) => state.actor);
  const me = useAuthStore((state) => state.me);
  const sessionStatus = useAuthStore((state) => state.sessionStatus);
  const enabled =
    active &&
    sessionStatus === 'authenticated' &&
    actor?.current_workspace_id === workspaceId;
  const policyFingerprint = me
    ? createFrontstageBlockCatalogPermissionFingerprint(me)
    : '';
  const query = useQuery({
    queryKey: [
      'frontstage',
      workspaceId,
      'runtime-i18n',
      actor?.id,
      policyFingerprint,
      locale
    ],
    queryFn: () => fetchFrontstageRuntimeI18nCatalog(locale),
    enabled,
    staleTime: 5 * 60 * 1000,
    retry: false
  });
  // React Query retains data even across 403 → network error. Only continue
  // showing a snapshot this consumer was already allowed to display.
  const [displayed, setDisplayed] = useState<typeof query.data>(undefined);
  const transientRefresh =
    displayed === query.data &&
    query.isRefetchError &&
    (query.error instanceof TypeError ||
      (query.error instanceof ApiClientError && query.error.status >= 500));
  const catalog =
    enabled && !query.isPlaceholderData && (!query.isError || transientRefresh)
      ? query.data
      : undefined;
  if (displayed !== catalog) setDisplayed(catalog);
  const status = query.isError ? 'error' : catalog ? 'ready' : 'loading';
  return useMemo(
    () => createBlockI18n({ locale, status, messages: catalog?.messages }),
    [catalog, locale, status]
  );
}
