import { useEffect, useRef, type RefObject } from 'react';
import { Button, Spin } from 'antd';
import { useTranslation } from 'react-i18next';

export function ExtensionInfiniteScrollFooter({
  scrollRootRef,
  loadedCount,
  totalCount,
  hasMore,
  loadingMore,
  loadMoreFailed,
  onLoadMore
}: {
  scrollRootRef?: RefObject<HTMLElement | null>;
  loadedCount: number;
  totalCount: number;
  hasMore: boolean;
  loadingMore: boolean;
  loadMoreFailed: boolean;
  onLoadMore: () => void;
}) {
  const { t } = useTranslation('settings');
  const sentinelRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const sentinel = sentinelRef.current;
    if (
      !sentinel ||
      !hasMore ||
      loadingMore ||
      loadMoreFailed ||
      typeof IntersectionObserver === 'undefined'
    ) {
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          onLoadMore();
        }
      },
      {
        root: scrollRootRef?.current ?? null,
        rootMargin: '240px'
      }
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMore, loadMoreFailed, loadingMore, onLoadMore, scrollRootRef]);

  if (loadedCount === 0 && !loadingMore && !loadMoreFailed) {
    return null;
  }

  return (
    <div ref={sentinelRef} className="ext-scroll-footer">
      {loadingMore ? (
        <Spin size="small" />
      ) : loadMoreFailed ? (
        <>
          <span>{t('extension_market.scroll_load_failed')}</span>
          <Button size="small" type="link" onClick={onLoadMore}>
            {t('extension_market.scroll_retry')}
          </Button>
        </>
      ) : hasMore ? (
        <span>
          {t('extension_market.scroll_load_more', {
            loaded: loadedCount,
            total: Math.max(totalCount, loadedCount)
          })}
        </span>
      ) : (
        <span>
          {t('extension_market.scroll_loaded_all', {
            total: Math.max(totalCount, loadedCount)
          })}
        </span>
      )}
    </div>
  );
}
