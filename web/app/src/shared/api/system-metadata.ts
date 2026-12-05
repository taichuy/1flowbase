import { useEffect } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { fetchPublicSystemMetadata } from '@1flowbase/api-client/auth';
import {
  type PublicSystemMetadataSeed,
  setSeededPublicSystemMetadata,
  getSeededPublicSystemMetadata,
  getSeededPublicSystemMetadataUpdatedAt,
  SYSTEM_METADATA_INVALIDATE_EVENT
} from './system-metadata-seed';

export const systemMetadataQueryKey = ['public', 'system-metadata'] as const;

type SystemMetadataResponse = Awaited<
  ReturnType<typeof fetchPublicSystemMetadata>
>;

export function applyDocumentBranding(branding: Pick<PublicSystemMetadataSeed, 'page_title' | 'system_name' | 'logo_url'>) {
  if (typeof document === 'undefined') return;
  const nextTitle = branding.page_title?.trim() || branding.system_name?.trim();
  if (nextTitle && document.title !== nextTitle) document.title = nextTitle;
  const link = document.querySelector<HTMLLinkElement>('link[rel=icon]');
  if (link) {
    link.removeAttribute('type');
    link.href = branding.logo_url?.trim() || '/icon.svg';
  }
}

export async function fetchSystemMetadata({ signal }: { signal: AbortSignal }) {
  const metadata = await fetchPublicSystemMetadata(signal);
  if (!signal.aborted) {
    setSeededPublicSystemMetadata(metadata);
    applyDocumentBranding(metadata);
  }
  return metadata;
}

export function useSystemMetadata() {
  const queryClient = useQueryClient();
  const seeded = getSeededPublicSystemMetadata();
  const seededAt = getSeededPublicSystemMetadataUpdatedAt();
  const hasCompleteSeed = Boolean(
    seeded?.system_name !== undefined &&
    seeded?.hide_login_tagline !== undefined &&
    seededAt > 0
  );

  const query = useQuery({
    queryKey: systemMetadataQueryKey,
    queryFn: fetchSystemMetadata,
    staleTime: 60_000,
    initialData: hasCompleteSeed
      ? (seeded as SystemMetadataResponse)
      : undefined,
    initialDataUpdatedAt: hasCompleteSeed ? seededAt : undefined,
    placeholderData: () => {
      const current = getSeededPublicSystemMetadata();
      return current?.system_name
        ? (current as SystemMetadataResponse)
        : undefined;
    }
  });

  useEffect(() => {
    if (query.data) applyDocumentBranding(query.data);
  }, [query.data]);

  useEffect(() => {
    const onInvalidate = () => {
      void queryClient.invalidateQueries({ queryKey: systemMetadataQueryKey });
    };
    window.addEventListener(SYSTEM_METADATA_INVALIDATE_EVENT, onInvalidate);
    return () => {
      window.removeEventListener(
        SYSTEM_METADATA_INVALIDATE_EVENT,
        onInvalidate
      );
    };
  }, [queryClient]);

  return query;
}
