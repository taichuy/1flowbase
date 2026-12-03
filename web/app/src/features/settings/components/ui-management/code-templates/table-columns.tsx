import { Button, Space, Tag, type App } from 'antd';
import type { useTranslation } from 'react-i18next';
import type { DataTableColumn } from '../../../../../shared/ui/data-table/DataTable';
import type { useConsoleOperationAccess } from '../../../../../state/console-operation-access';
import {
  deleteSettingsUiTemplate,
  publishSettingsUiTemplate,
  resetSettingsUiTemplateDefault,
  setSettingsUiTemplateDefault,
  type SettingsUiManagedTemplate,
  type SettingsUiOfficialTemplate
} from '../../../api/ui-management';

export type OfficialRow = SettingsUiOfficialTemplate & {
  key: string;
  kind: 'official';
  name: string;
  revision: string;
  status: 'published';
};

export type ManagedRow = SettingsUiManagedTemplate & {
  key: string;
  kind: 'managed';
  revision: string;
  status: 'published' | 'draft';
};

export type TemplateRow = OfficialRow | ManagedRow;

export function requireToken(token: string | null): string {
  if (!token) throw new Error('missing csrf token');
  return token;
}

export function buildCodeTemplateColumns({
  t, can, csrfToken, modal, runAction, runActionAsync, actionPending, openOfficial, openManaged
}: {
  t: ReturnType<typeof useTranslation<'settingsUiManagement'>>['t'];
  can: ReturnType<typeof useConsoleOperationAccess>;
  csrfToken: string | null;
  modal: ReturnType<typeof App.useApp>['modal'];
  runAction: (work: () => Promise<unknown>) => void;
  runActionAsync: (work: () => Promise<unknown>) => Promise<unknown>;
  actionPending: boolean;
  openOfficial: (row: OfficialRow, mode: 'view' | 'copy') => void;
  openManaged: (row: ManagedRow, mode: 'view' | 'edit' | 'copy') => void;
}): DataTableColumn<TemplateRow>[] {
  return [
      {
        key: 'name',
        title: t('name'),
        dataIndex: 'name',
        width: 240,
        minWidth: 180,
        sizing: 'fill',
        ellipsis: true,
        mobileRole: 'title'
      },
      {
        key: 'contribution',
        title: t('contribution'),
        width: 300,
        ellipsis: true,
        render: (_, row) => `${row.provider_code}/${row.contribution_code}`
      },
      {
        key: 'source',
        title: t('source'),
        width: 110,
        render: (_, row) => (
          <Tag>{row.kind === 'official' ? t('official') : t('managed')}</Tag>
        )
      },
      {
        key: 'revision',
        title: t('revision'),
        dataIndex: 'revision',
        width: 100,
        minWidth: 80
      },
      {
        key: 'status',
        title: t('status'),
        width: 170,
        render: (_, row) => (
          <Space>
            <Tag color={row.status === 'published' ? 'green' : 'default'}>
              {t(row.status)}
            </Tag>
            {row.is_default ? <Tag color="blue">{t('default')}</Tag> : null}
          </Space>
        )
      },
      {
        key: 'actions',
        title: t('actions'),
        width: 340,
        minWidth: 340,
        mobileRole: 'actions',
        render: (_, row) => (
          <Space size={2}>
            {row.kind === 'official' ? (
              <Button
                type="text"
                size="small"
                onClick={() => openOfficial(row, 'view')}
              >
                {t('view')}
              </Button>
            ) : (
              <Button
                type="text"
                size="small"
                onClick={() => openManaged(row, can('ui_management.templates.update') ? 'edit' : 'view')}
              >
                {t(can('ui_management.templates.update') ? 'edit' : 'view')}
              </Button>
            )}
            <Button
              type="text"
              size="small"
              disabled={!can('ui_management.templates.create')}
              onClick={() =>
                row.kind === 'official'
                  ? openOfficial(row, 'copy')
                  : openManaged(row, 'copy')
              }
            >
              {t('copy')}
            </Button>
            {row.kind === 'managed' ? (
              <Button
                type="text"
                size="small"
                disabled={!can('ui_management.templates.publish') || row.latest_revision.is_published}
                onClick={() =>
                  runAction(() =>
                    publishSettingsUiTemplate(
                      row.id,
                      row.latest_revision.revision,
                      requireToken(csrfToken)
                    )
                  )
                }
              >
                {t('publish')}
              </Button>
            ) : null}
            <Button
              type="text"
              size="small"
              disabled={
                !can(row.kind === 'official' ? 'ui_management.templates.default.reset' : 'ui_management.templates.default.set') ||
                row.is_default ||
                (row.kind === 'managed' && !row.published_revision)
              }
              onClick={() =>
                runAction(() =>
                  row.kind === 'official'
                    ? resetSettingsUiTemplateDefault(
                        {
                          provider_code: row.provider_code,
                          contribution_code: row.contribution_code
                        },
                        requireToken(csrfToken)
                      )
                    : setSettingsUiTemplateDefault(
                        row.id,
                        requireToken(csrfToken)
                      )
                )
              }
            >
              {t('set_default')}
            </Button>
            {row.kind === 'managed' ? (
              <Button
                type="text"
                size="small"
                danger
                disabled={!can('ui_management.templates.delete') || !csrfToken || actionPending}
                onClick={async () => {
                  await modal.confirm({
                    title: t('delete_template_title'),
                    content: t('delete_template_description', {
                      name: row.name
                    }),
                    okText: t('delete'),
                    cancelText: t('cancel'),
                    okButtonProps: { danger: true },
                    onOk: () =>
                      runActionAsync(() =>
                        deleteSettingsUiTemplate(
                          row.id,
                          requireToken(csrfToken)
                        )
                      )
                  });
                }}
              >
                {t('delete')}
              </Button>
            ) : null}
          </Space>
        )
      }
    ];
}
