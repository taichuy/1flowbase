import { useEffect, useMemo, useRef, useState } from 'react';
import {
  useInfiniteQuery,
  useMutation,
  infiniteQueryOptions,
  useQueryClient
} from '@tanstack/react-query';
import { Alert, Button, Empty, Input, Spin } from 'antd';
import SearchOutlined from '@ant-design/icons/es/icons/SearchOutlined';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useAuthStore } from '../../../../state/auth-store';
import { ExtensionCenterHeader } from '../extension-center/ExtensionCenterHeader';
import { i18nText } from '../../../../shared/i18n/text';
import {
  getSettingsPricingCatalog,
  importSettingsPricingCatalog,
  settingsPricingCatalogQueryKey,
  settingsPricingRulesQueryKey,
  type SettingsPricingCatalogFilter
} from '../../api/billing';
import { SettingsSectionSurface } from '../SettingsSectionSurface';
import { PricingSyncDialog } from './PricingSyncDialog';
import { usePricingSync } from './use-pricing-sync';
import { PricingCatalogCard, type CatalogModel } from './PricingCatalogCard';
import { PricingCatalogDetail } from './PricingCatalogDetail';
import './pricing-catalog-panel.css';

const PAGE_SIZE = 20;
class CatalogChanged extends Error {}

export function PricingCatalogPanel() {
  const can = useConsoleOperationAccess();
  const csrf = useAuthStore((s) => s.csrfToken);
  const client = useQueryClient();
  const [provider, setProvider] = useState('');
  const [model, setModel] = useState('');
  const [filters, setFilters] = useState<SettingsPricingCatalogFilter>({});
  const [selected, setSelected] = useState<CatalogModel>();
  const viewport = useRef<HTMLDivElement>(null);
  const next = useRef<HTMLDivElement>(null);
  const syncing = usePricingSync(csrf);
  const options = infiniteQueryOptions({
    queryKey: [...settingsPricingCatalogQueryKey(filters), 'infinite'],
    networkMode: 'always',
    staleTime: 60_000,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    refetchOnMount: false,
    initialPageParam: { page: 1, version: undefined as string | undefined },
    queryFn: async ({ pageParam }) => {
      const result = await getSettingsPricingCatalog({
        ...filters,
        page: pageParam.page,
        page_size: PAGE_SIZE
      });
      if (pageParam.version && result.catalog_version !== pageParam.version)
        throw new CatalogChanged();
      return result;
    },
    getNextPageParam: (last) =>
      last.items.length && last.page * PAGE_SIZE < last.total_count
        ? { page: last.page + 1, version: last.catalog_version }
        : undefined
  });
  const catalog = useInfiniteQuery(options);
  const rows = useMemo(
    () => catalog.data?.pages.flatMap((p) => p.items) ?? [],
    [catalog.data]
  );
  const total = catalog.data?.pages[0]?.total_count;
  const { error, isFetching: busy } = catalog;
  const { fetchNextPage, hasNextPage } = catalog;
  useEffect(() => {
    if (
      !hasNextPage ||
      busy ||
      error ||
      !next.current ||
      typeof IntersectionObserver === 'undefined'
    )
      return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting))
          void fetchNextPage({ cancelRefetch: false });
      },
      { root: viewport.current, rootMargin: '0px 0px 160px' }
    );
    observer.observe(next.current);
    return () => observer.disconnect();
  }, [hasNextPage, busy, error, fetchNextPage, rows.length]);

  const importing = useMutation({
    mutationFn: () => {
      if (!csrf) throw new Error('missing csrf token');
      return importSettingsPricingCatalog(
        rows.map((row) => row.id),
        csrf
      );
    },
    onSuccess: () =>
      client.invalidateQueries({ queryKey: settingsPricingRulesQueryKey })
  });
  function apply(provider_code: string, upstream_model_id: string) {
    importing.reset();
    setFilters({
      provider_code: provider_code.trim() || undefined,
      upstream_model_id: upstream_model_id.trim() || undefined
    });
    if (viewport.current) viewport.current.scrollTop = 0;
  }
  async function refresh() {
    importing.reset();
    // Replace all batches atomically on success; a failed fetch keeps the old cards.
    try {
      await client.fetchInfiniteQuery({ ...options, pages: 1, staleTime: 0 });
      if (viewport.current) viewport.current.scrollTop = 0;
    } catch {
      // The query observer exposes the failure and retry action below.
    }
  }
  const retryNext =
    catalog.isFetchNextPageError && !(error instanceof CatalogChanged);
  return (
    <SettingsSectionSurface heightMode="fill">
      <section className="pricing-catalog-panel">
        <PricingSyncDialog sync={syncing} />
        <ExtensionCenterHeader activeCategory="model-pricing" />
        <form
          className="pricing-shelf__filters"
          onSubmit={(e) => {
            e.preventDefault();
            apply(provider, model);
          }}
          onReset={() => {
            setProvider('');
            setModel('');
            apply('', '');
          }}
        >
          <Input
            allowClear
            aria-label={i18nText('settings', 'auto.billing_provider_code')}
            placeholder={i18nText('settings', 'auto.billing_provider_code')}
            value={provider}
            onChange={(e) => setProvider(e.target.value)}
          />
          <Input
            prefix={<SearchOutlined />}
            allowClear
            aria-label={i18nText('settings', 'auto.billing_model_id')}
            placeholder={i18nText('settings', 'auto.billing_model_id')}
            value={model}
            onChange={(e) => setModel(e.target.value)}
          />
          <Button htmlType="submit">
            {i18nText('settings', 'auto.translation_catalog_filter')}
          </Button>
          <Button htmlType="reset" type="text">
            {i18nText('settings', 'auto.reset')}
          </Button>
        </form>
        <div className="pricing-shelf__toolbar">
          <strong aria-live="polite">
            {total !== undefined &&
              i18nText('settingsBilling', 'auto.catalog_count', {
                loaded: rows.length,
                total
              })}
          </strong>
          <Button
            type="text"
            icon={<ReloadOutlined />}
            disabled={catalog.isFetchingNextPage}
            loading={busy && !catalog.isFetchingNextPage}
            onClick={() => void refresh()}
          >
            {i18nText('settingsBilling', 'auto.billing_refresh_remote_catalog')}
          </Button>
          <Button
            disabled={
              !csrf ||
              !can('billing.pricing_catalog.import') ||
              busy ||
              !!error ||
              !rows.length ||
              syncing.active
            }
            loading={importing.isPending}
            onClick={() => importing.mutate()}
          >
            {i18nText('settingsBilling', 'auto.install_loaded', {
              loaded: rows.length
            })}
          </Button>
          <Button
            type="primary"
            loading={syncing.active && syncing.open}
            disabled={
              !csrf ||
              importing.isPending ||
              !can('billing.pricing_catalog.sync')
            }
            onClick={() => {
              importing.reset();
              syncing.begin();
            }}
          >
            {i18nText('settingsBilling', 'auto.billing_catalog_sync')}
          </Button>
        </div>
        {importing.isError && (
          <Alert
            showIcon
            type="error"
            title={i18nText('settingsBilling', 'auto.install_failed')}
          />
        )}
        {importing.data && (
          <Alert
            showIcon
            type="success"
            title={i18nText(
              'settingsBilling',
              'auto.billing_catalog_install_complete'
            )}
            description={`${i18nText('settingsBilling', 'auto.billing_catalog_inserted')}: ${importing.data.inserted}; ${i18nText('settingsBilling', 'auto.billing_catalog_skipped')}: ${importing.data.skipped}`}
          />
        )}
        {error && (
          <Alert
            showIcon
            type="warning"
            title={
              error instanceof CatalogChanged
                ? i18nText('settingsBilling', 'auto.changed')
                : rows.length
                  ? i18nText('settingsBilling', 'auto.billing_catalog_retained')
                  : i18nText(
                      'settingsBilling',
                      'auto.billing_remote_catalog_unavailable'
                    )
            }
            action={
              <Button
                loading={busy}
                onClick={() =>
                  retryNext ? void fetchNextPage() : void refresh()
                }
              >
                {i18nText('settingsBilling', 'auto.retry')}
              </Button>
            }
          />
        )}
        <div className="pricing-shelf__viewport" ref={viewport}>
          <div className="pricing-shelf__grid">
            {rows.map((row) => (
              <PricingCatalogCard key={row.id} row={row} onOpen={setSelected} />
            ))}
          </div>
          {!rows.length && !error && !busy && (
            <Empty
              description={i18nText('settings', 'auto.billing_catalog_empty')}
            />
          )}
          <div className="pricing-shelf__next" ref={next}>
            {busy ? (
              <Spin />
            ) : (
              hasNextPage &&
              !error && (
                <Button type="link" onClick={() => void fetchNextPage()}>
                  {i18nText('settingsBilling', 'auto.load_more')}
                </Button>
              )
            )}
          </div>
        </div>
        <PricingCatalogDetail
          row={selected}
          onClose={() => setSelected(undefined)}
        />
      </section>
    </SettingsSectionSurface>
  );
}
