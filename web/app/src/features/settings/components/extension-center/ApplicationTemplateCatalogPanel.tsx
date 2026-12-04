import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  ApplicationTemplateCatalogItem,
  ApplicationTemplateReference
} from '@1flowbase/api-client';
import SearchOutlined from '@ant-design/icons/es/icons/SearchOutlined';
import UploadOutlined from '@ant-design/icons/es/icons/UploadOutlined';
import { useNavigate } from '@tanstack/react-router';
import { Alert, Button, Flex, Input } from 'antd';
import { useTranslation } from 'react-i18next';
import { useAuthStore } from '../../../../state/auth-store';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useApplicationTemplateCatalog } from '../../api/system-templates/useSystemTemplates';
import { SettingsSectionSurface } from '../SettingsSectionSurface';
import { SystemTemplateDialog } from '../system-templates/SystemTemplateDialog';
import { ApplicationTemplateCatalogList } from './ApplicationTemplateCatalogList';
import { ExtensionCenterHeader } from './ExtensionCenterHeader';

export function ApplicationTemplateCatalogPanel({
  cursor,
  q
}: {
  cursor?: string;
  q?: string;
}) {
  const navigate = useNavigate();
  const { t } = useTranslation('settingsSystemTemplates');
  const can = useConsoleOperationAccess();
  const canViewCatalog = can('system_templates.catalog');
  const canInstall = can('system_templates.install');
  const canPreview = can('system_templates.preview');
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const catalog = useApplicationTemplateCatalog(canViewCatalog, { cursor, q });
  const { isFetching, hasNextPage, fetchNextPage } = catalog;
  const [searchText, setSearchText] = useState(q ?? '');
  const [selected, setSelected] = useState<{
    name: string;
    body: ApplicationTemplateReference;
  }>();
  const [file, setFile] = useState<File>();
  const fileInput = useRef<HTMLInputElement>(null);
  const loadingMore = useRef<Set<string> | null>(null);
  useEffect(() => setSearchText(q ?? ''), [q]);

  const loadMore = useCallback(async () => {
    const key = JSON.stringify([q, cursor]);
    const inFlight = (loadingMore.current ??= new Set<string>());
    if (inFlight.has(key) || isFetching || !hasNextPage) return;
    inFlight.add(key);
    try {
      await fetchNextPage({ cancelRefetch: false });
    } finally {
      inFlight.delete(key);
    }
  }, [q, cursor, isFetching, hasNextPage, fetchNextPage]);

  const goTo = (nextCursor?: string, query = q) =>
    void navigate({
      to: '/settings/extension-center/$category',
      params: { category: 'application-templates' },
      search: { q: query || undefined, cursor: nextCursor }
    });

  const items = useMemo(
    () =>
      catalog.data?.pages.flatMap((page) => page.application_templates) ?? [],
    [catalog.data]
  );

  const headerToolbar = canViewCatalog ? (
    <>
      <input
        ref={fileInput}
        type="file"
        hidden
        accept=".json,.zip,application/json,application/zip"
        aria-label={t('upload')}
        disabled={!csrfToken || !canPreview || !canInstall}
        onChange={(event) => {
          const selectedFile = event.target.files?.[0];
          event.target.value = '';
          if (selectedFile && csrfToken && canPreview && canInstall) {
            setSelected(undefined);
            setFile(selectedFile);
          }
        }}
      />
      <Input
        type="search"
        allowClear
        prefix={<SearchOutlined className="ext-center__search-icon" />}
        aria-label={t('catalog_search')}
        placeholder={t('catalog_search')}
        className="ext-center__search"
        value={searchText}
        onChange={(event) => setSearchText(event.target.value)}
        onClear={() => goTo(undefined, '')}
        onPressEnter={(event) =>
          goTo(undefined, event.currentTarget.value.trim())
        }
      />
      <Button
        icon={<UploadOutlined />}
        aria-label={t('upload')}
        disabled={!csrfToken || !canPreview || !canInstall}
        onClick={() => fileInput.current?.click()}
      >
        {t('upload')}
      </Button>
    </>
  ) : undefined;

  return (
    <SettingsSectionSurface heightMode="fill">
      <Flex vertical gap={16} className="application-template-catalog">
        <ExtensionCenterHeader
          activeCategory="application-templates"
          toolbar={headerToolbar}
        />
        {!canViewCatalog ? (
          <Alert type="warning" showIcon title={t('access_denied')} />
        ) : (
          <>
            {catalog.isError && (
              <Alert
                type="error"
                showIcon
                title={t('catalog_load_failed')}
                action={
                  <Button
                    onClick={() =>
                      void (catalog.isFetchNextPageError
                        ? loadMore()
                        : catalog.refetch())
                    }
                  >
                    {t('catalog_retry')}
                  </Button>
                }
              />
            )}
            <ApplicationTemplateCatalogList
              key={JSON.stringify([q, cursor])}
              items={items}
              total={catalog.data?.pages[0]?.total ?? 0}
              loading={catalog.isFetching}
              failed={catalog.isError}
              hasMore={catalog.hasNextPage}
              onLoadMore={loadMore}
              canInstall={canInstall && Boolean(csrfToken)}
              onInstall={(item: ApplicationTemplateCatalogItem) => {
                setFile(undefined);
                setSelected({
                  name: item.name,
                  body: {
                    catalog_id: item.catalog_id,
                    release_version: item.release_version
                  }
                });
              }}
            />
          </>
        )}
      </Flex>
      {(selected || file) && canViewCatalog && (
        <SystemTemplateDialog
          mode="import"
          template={selected}
          file={file}
          canInstall={canInstall && Boolean(csrfToken)}
          onClose={() => {
            setSelected(undefined);
            setFile(undefined);
          }}
        />
      )}
    </SettingsSectionSurface>
  );
}
