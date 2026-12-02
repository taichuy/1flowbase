import { useCallback, useMemo, useState } from 'react';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Button,
  Flex,
  Popconfirm,
  Select,
  Tag,
  Typography
} from 'antd';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';

import { useAuthStore } from '../../../state/auth-store';
import { useConsoleOperationAccess } from '../../../state/console-operation-access';
import { formatDateTime as formatLocalizedDateTime } from '../../../shared/i18n/format';
import {
  fetchSettingsPersonalAccessTokens,
  revokeSettingsPersonalAccessToken,
  settingsPersonalAccessTokensQueryKey,
  type SettingsPersonalAccessToken
} from '../api/identity-access/personal-access-tokens';
import { i18nText } from '../../../shared/i18n/text';
import {
  DataTable,
  DataTableColumnSettings,
  type DataTableColumn
} from '../../../shared/ui/data-table/DataTable';
import {
  DataTableFilterField,
  DataTableFilterForm,
  DataTableLayout
} from '../../../shared/ui/data-table/DataTableLayout';
import { usePersistedDataTableConfiguration } from '../../../shared/ui/data-table/data-table-state';
import { SettingsSectionSurface } from './SettingsSectionSurface';
import { PersonalAccessTokenCreateModal } from './PersonalAccessTokenCreateModal';

const PAGE_SIZE = 20;

type PersonalAccessTokenStatusFilter = 'all' | 'active' | 'deleted';

function personalAccessTokenStatus(
  token: SettingsPersonalAccessToken
): Exclude<PersonalAccessTokenStatusFilter, 'all'> {
  return token.revoked || !token.enabled ? 'deleted' : 'active';
}

function formatDateTime(value: string | null) {
  if (!value) {
    return i18nText('settings', 'auto.never_expires');
  }

  const date = new Date(value);

  if (Number.isNaN(date.getTime())) {
    return value;
  }

  return formatLocalizedDateTime(date, {
    dateStyle: 'medium',
    timeStyle: 'short'
  });
}

function formatLastUsedAt(value: string | null) {
  return value
    ? formatDateTime(value)
    : i18nText('settings', 'auto.not_used_yet');
}

export function PersonalAccessTokensPanel() {
  const queryClient = useQueryClient();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const can = useConsoleOperationAccess();
  const canCreate = can('create_user_api_key');
  const canRevoke = can('revoke_user_api_key');
  const [createModalOpen, setCreateModalOpen] = useState(false);
  const [statusFilterDraft, setStatusFilterDraft] =
    useState<PersonalAccessTokenStatusFilter>('active');
  const [statusFilter, setStatusFilter] =
    useState<PersonalAccessTokenStatusFilter>('active');
  const [page, setPage] = useState(1);

  const tokensQuery = useQuery({
    queryKey: settingsPersonalAccessTokensQueryKey,
    queryFn: fetchSettingsPersonalAccessTokens
  });
  const { mutate: revokeToken, isPending: revokePending } = useMutation({
    mutationFn: async (apiKeyId: string) => {
      if (!csrfToken) {
        throw new Error('missing csrf token');
      }

      return revokeSettingsPersonalAccessToken(apiKeyId, csrfToken);
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: settingsPersonalAccessTokensQueryKey
      });
    }
  });

  const sectionStatus = useMemo(
    () => (
      <Typography.Text type="secondary">
        {i18nText('settings', 'auto.user_api_key_security_notice')}
      </Typography.Text>
    ),
    []
  );

  const columns = useMemo<Array<DataTableColumn<SettingsPersonalAccessToken>>>(
    () => [
      {
        key: 'name',
        title: i18nText('settings', 'auto.name'),
        dataIndex: 'name',
        width: 200,
        render: (_: unknown, token) => (
          <Typography.Text strong>{token.name}</Typography.Text>
        )
      },
      {
        key: 'token_prefix',
        title: i18nText('settings', 'auto.api_key_prefix'),
        dataIndex: 'token_prefix',
        width: 160,
        render: (_value: unknown, token) => (
          <Typography.Text code>{token.token_prefix}</Typography.Text>
        )
      },
      {
        key: 'status',
        title: i18nText('settings', 'auto.status'),
        width: 120,
        render: (_: unknown, token) =>
          token.revoked || !token.enabled ? (
            <Tag>{i18nText('settings', 'auto.revoked')}</Tag>
          ) : (
            <Tag color="green">{i18nText('settings', 'auto.enabled_alt')}</Tag>
          )
      },
      {
        key: 'expires_at',
        title: i18nText('settings', 'auto.expires'),
        dataIndex: 'expires_at',
        width: 180,
        render: (_value: unknown, token) => formatDateTime(token.expires_at)
      },
      {
        key: 'last_used_at',
        title: i18nText('settings', 'auto.last_used_at'),
        dataIndex: 'last_used_at',
        width: 180,
        render: (_value: unknown, token) => formatLastUsedAt(token.last_used_at)
      },
      {
        key: 'created_at',
        title: i18nText('settings', 'auto.created'),
        dataIndex: 'created_at',
        width: 180,
        render: (_value: unknown, token) => formatDateTime(token.created_at)
      },
      {
        key: 'action',
        title: i18nText('settings', 'auto.operation'),
        width: 120,
        render: (_: unknown, token) =>
          token.revoked || !token.enabled ? null : (
            <Popconfirm
              title={i18nText('settings', 'auto.delete_api_key')}
              description={i18nText(
                'settings',
                'auto.delete_api_key_description',
                { value1: token.name }
              )}
              okText={i18nText('settings', 'auto.confirm_delete')}
              cancelText={i18nText('settings', 'auto.cancel')}
              disabled={!canRevoke}
              okButtonProps={{ danger: true, disabled: !canRevoke }}
              onConfirm={() => { if (canRevoke) revokeToken(token.id); }}
            >
              <Button
                danger
                size="small"
                icon={<DeleteOutlined />}
                loading={revokePending}
                disabled={!canRevoke}
              >
                {i18nText('settings', 'auto.delete')}
              </Button>
            </Popconfirm>
          )
      }
    ],
    [canRevoke, revokePending, revokeToken]
  );
  const tableConfiguration = usePersistedDataTableConfiguration({
    columns,
    storageKey: 'settings.personal_access_tokens'
  });
  const filteredTokens = useMemo(() => {
    const tokens = tokensQuery.data ?? [];
    if (statusFilter === 'all') return tokens;

    return tokens.filter(
      (token) => personalAccessTokenStatus(token) === statusFilter
    );
  }, [statusFilter, tokensQuery.data]);
  const pagedTokens = useMemo(
    () => filteredTokens.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE),
    [filteredTokens, page]
  );

  const applyFilters = useCallback(() => {
    setStatusFilter(statusFilterDraft);
    setPage(1);
  }, [statusFilterDraft]);
  const resetFilters = useCallback(() => {
    setStatusFilterDraft('active');
    setStatusFilter('active');
    setPage(1);
  }, []);

  return (
    <SettingsSectionSurface heightMode="fill" status={sectionStatus}>
      <DataTableLayout
        filters={
          <DataTableFilterForm
            ariaLabel={i18nText('settings', 'auto.translation_catalog_filter')}
            resetLabel={i18nText('settings', 'auto.reset')}
            submitLabel={i18nText(
              'settings',
              'auto.translation_catalog_filter'
            )}
            onReset={resetFilters}
            onSubmit={applyFilters}
          >
            <DataTableFilterField label={i18nText('settings', 'auto.status')}>
              <Select<PersonalAccessTokenStatusFilter>
                aria-label={i18nText('settings', 'auto.status')}
                value={statusFilterDraft}
                options={[
                  {
                    value: 'all',
                    label: i18nText('settings', 'auto.api_key_status_all')
                  },
                  {
                    value: 'active',
                    label: i18nText('settings', 'auto.api_key_status_active')
                  },
                  {
                    value: 'deleted',
                    label: i18nText('settings', 'auto.revoked')
                  }
                ]}
                onChange={setStatusFilterDraft}
              />
            </DataTableFilterField>
          </DataTableFilterForm>
        }
      >
        <DataTable<SettingsPersonalAccessToken>
          columns={columns}
          configuration={tableConfiguration}
          dataSource={pagedTokens}
          emptyText={i18nText('settings', 'auto.no_user_api_keys')}
          loading={tokensQuery.isLoading || tokensQuery.isFetching}
          page={page}
          pageSize={PAGE_SIZE}
          rowKey="id"
          toolbar={
            <Flex justify="flex-end" gap={8} wrap>
              <Button
                type="primary"
                icon={<PlusOutlined />}
                disabled={!canCreate}
                onClick={() => { if (canCreate) setCreateModalOpen(true); }}
              >
                {i18nText('settings', 'auto.create_api_key')}
              </Button>
              <Button onClick={() => tokensQuery.refetch()}>
                {i18nText('settings', 'auto.refresh')}
              </Button>
              <DataTableColumnSettings
                columns={columns}
                configuration={tableConfiguration}
              />
            </Flex>
          }
          total={filteredTokens.length}
          onPageChange={setPage}
        />
      </DataTableLayout>

      <PersonalAccessTokenCreateModal
        open={createModalOpen}
        onClose={() => setCreateModalOpen(false)}
      />
    </SettingsSectionSurface>
  );
}
