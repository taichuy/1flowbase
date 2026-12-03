import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useCallback, useMemo, useState, type HTMLAttributes } from 'react';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Alert, App, Button, Flex } from 'antd';
import { useTranslation } from 'react-i18next';

import {
  DataTable,
  DataTableColumnSettings,
  type DataTableColumn
} from '../../../../shared/ui/data-table/DataTable';
import { usePersistedDataTableConfiguration } from '../../../../shared/ui/data-table/data-table-state';

import { useAuthStore } from '../../../../state/auth-store';
import {
  createSettingsUiTemplate,
  fetchSettingsUiTemplates,
  settingsUiTemplatesQueryKey,
  updateSettingsUiTemplate,
  type SettingsUiManagedTemplate,
  type SettingsUiTemplateInput
} from '../../api/ui-management';
import { SettingsSectionSurface } from '../SettingsSectionSurface';
import {
  UiCodeTemplateStudio,
  type UiCodeTemplateStudioMode
} from './UiCodeTemplateStudio';
import {
  buildCodeTemplateColumns,
  requireToken,
  type OfficialRow,
  type ManagedRow,
  type TemplateRow
} from './code-templates/table-columns';

type StudioSession = {
  mode: UiCodeTemplateStudioMode;
  templateId: string | null;
  managedTemplate?: SettingsUiManagedTemplate;
  initialValue: SettingsUiTemplateInput;
};

export function CodeTemplatesTab(_props: { canManage?: boolean } = {}) {
  const can = useConsoleOperationAccess();
  const { t } = useTranslation('settingsUiManagement');
  const { message, modal } = App.useApp();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const workspaceId = useAuthStore(
    (state) => state.actor?.current_workspace_id ?? null
  );
  const queryClient = useQueryClient();
  // Capture the editor's starting revision when it opens. Background registration/template
  // refreshes update the table, but must not replace an open editor's unsaved source.
  const [studio, setStudio] = useState<StudioSession | null>(null);
  const query = useQuery({
    queryKey: settingsUiTemplatesQueryKey,
    queryFn: () => fetchSettingsUiTemplates()
  });
  const save = useMutation({
    mutationFn: async (value: SettingsUiTemplateInput) => {
      if (!studio) throw new Error('missing template studio session');
      return studio.mode === 'edit' && studio.templateId
        ? updateSettingsUiTemplate(
            studio.templateId,
            {
              name: value.name,
              source: value.source,
              language: value.language
            },
            requireToken(csrfToken)
          )
        : createSettingsUiTemplate(value, requireToken(csrfToken));
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: settingsUiTemplatesQueryKey
      });
      setStudio(null);
      void message.success(t('saved'));
    },
    onError: (error) =>
      void message.error(
        error instanceof Error ? error.message : t('template_save_failed')
      )
  });
  const action = useMutation({
    mutationFn: async (run: () => Promise<unknown>) => run(),
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: settingsUiTemplatesQueryKey
        }),
        queryClient.invalidateQueries({
          predicate: ({ queryKey }) =>
            queryKey[0] === 'frontstage' && queryKey[2] === 'ui-templates'
        })
      ]);
    },
    onError: (error) =>
      void message.error(
        error instanceof Error ? error.message : t('template_action_failed')
      )
  });
  const officialTemplates = query.data?.official ?? [];
  const rows = useMemo<TemplateRow[]>(
    () => [
      ...(query.data?.official.map((row) => ({
        key: `official:${row.provider_code}:${row.contribution_code}`,
        kind: 'official' as const,
        ...row,
        name: row.title,
        revision: row.version,
        status: 'published' as const
      })) ?? []),
      ...(query.data?.managed.map((row) => ({
        key: row.id,
        kind: 'managed' as const,
        ...row,
        revision: `r${row.latest_revision.revision}`,
        status: row.published_revision
          ? ('published' as const)
          : ('draft' as const)
      })) ?? [])
    ],
    [query.data]
  );

  const openCreate = () => {
    const template = query.data?.default_template;
    setStudio({
      mode: 'create',
      templateId: null,
      initialValue: {
        provider_code: template?.provider_code ?? '',
        contribution_code: template?.contribution_code ?? '',
        name: '',
        source: template?.source ?? '',
        language: template?.language ?? 'tsx'
      }
    });
  };
  const openOfficial = useCallback(
    (row: OfficialRow, mode: 'view' | 'copy') =>
      setStudio({
        mode,
        templateId: null,
        initialValue: {
          provider_code: row.provider_code,
          contribution_code: row.contribution_code,
          name:
            mode === 'copy'
              ? `${row.title} - ${t('copy_name_suffix')}`
              : row.title,
          source: row.source,
          language: row.language
        }
      }),
    [t]
  );
  const openManaged = useCallback(
    (row: ManagedRow, mode: 'view' | 'edit' | 'copy') =>
      setStudio({
        mode,
        templateId: mode !== 'copy' ? row.id : null,
        managedTemplate: mode !== 'copy' ? row : undefined,
        initialValue: {
          provider_code: row.provider_code,
          contribution_code: row.contribution_code,
          name:
            mode === 'copy'
              ? `${row.name} - ${t('copy_name_suffix')}`
              : row.name,
          source: row.latest_revision.source,
          language: row.latest_revision.language
        }
      }),
    [t]
  );

  const {
    mutate: runAction,
    mutateAsync: runActionAsync,
    isPending: actionPending
  } = action;
  const columns = useMemo<Array<DataTableColumn<TemplateRow>>>(
    () => buildCodeTemplateColumns({
      t,
      can,
      csrfToken,
      modal,
      runAction,
      runActionAsync,
      actionPending,
      openOfficial,
      openManaged
    }),
    [
      t,
      can,
      csrfToken,
      modal,
      runAction,
      runActionAsync,
      actionPending,
      openOfficial,
      openManaged
    ]
  );
  const tableConfiguration = usePersistedDataTableConfiguration({
    columns,
    storageKey: 'settings.ui_management.code_templates'
  });
  const [page, setPage] = useState(1);
  const pageSize = 10;
  const currentPage = Math.min(
    page,
    Math.max(1, Math.ceil(rows.length / pageSize))
  );

  const loadError = query.isError ? (
    <Alert
      type="error"
      showIcon
      title={t('templates_load_failed')}
      action={
        <Button loading={query.isFetching} onClick={() => void query.refetch()}>
          {t('routes_retry')}
        </Button>
      }
    />
  ) : undefined;

  return (
    <SettingsSectionSurface
      heightMode="fill"
      status={loadError}
      toolbar={
        <Flex justify="space-between" align="center" gap={8} wrap>
          <Button
            type="primary"
            disabled={!can('ui_management.templates.create') || !query.data?.default_template}
            onClick={openCreate}
          >
            {t('new_template')}
          </Button>
          <DataTableColumnSettings
            columns={columns}
            configuration={tableConfiguration}
          />
        </Flex>
      }
    >
      {!query.isError || rows.length > 0 ? (
        <DataTable<TemplateRow>
          columns={columns}
          configuration={tableConfiguration}
          page={currentPage}
          pageSize={pageSize}
          total={rows.length}
          onPageChange={setPage}
          loading={query.isFetching}
          rowKey="key"
          onRow={(row) =>
            ({
              'data-template-id': row.kind === 'managed' ? row.id : undefined
            }) as HTMLAttributes<HTMLTableRowElement>
          }
          dataSource={rows.slice(
            (currentPage - 1) * pageSize,
            currentPage * pageSize
          )}
        />
      ) : null}
      {studio ? (
        <UiCodeTemplateStudio
          initialValue={studio.initialValue}
          managedTemplate={studio.managedTemplate}
          mode={studio.mode}
          officialTemplates={officialTemplates}
          open
          saving={save.isPending}
          workspaceId={workspaceId}
          onClose={() => setStudio(null)}
          onSave={(value) => { if (can(studio.mode === 'edit' ? 'ui_management.templates.update' : 'ui_management.templates.create')) save.mutate(value); }}
        />
      ) : null}
    </SettingsSectionSurface>
  );
}
