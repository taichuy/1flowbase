import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { ApiClientError } from '@1flowbase/api-client';
import CopyOutlined from '@ant-design/icons/es/icons/CopyOutlined';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import ExportOutlined from '@ant-design/icons/es/icons/ExportOutlined';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Button,
  Flex,
  Input,
  App,
  Modal,
  Progress,
  Select,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography
} from 'antd';
import { useCallback, useEffect, useMemo, useState } from 'react';

import { useAuthStore } from '../../../../state/auth-store';
import { formatDateTime } from '../../../../shared/i18n/format';
import { i18nText } from '../../../../shared/i18n/text';
import {
  DataTable,
  DataTableColumnSettings,
  type DataTableColumn
} from '../../../../shared/ui/data-table/DataTable';
import {
  DataTableFilterField,
  DataTableFilterForm,
  DataTableLayout
} from '../../../../shared/ui/data-table/DataTableLayout';
import { DataTableRowActions } from '../../../../shared/ui/data-table/DataTableRowActions';
import { usePersistedDataTableConfiguration } from '../../../../shared/ui/data-table/data-table-state';
import {
  applicationCatalogQueryKey,
  applicationsQueryKey,
  createApplication,
  deleteApplication,
  exportApplicationArchive,
  fetchApplicationCatalog,
  type ApplicationCatalog
} from '../../../applications/api/applications';
import {
  fetchApplicationApiMapping,
  publishApplicationApiVersion,
  unpublishApplicationApiVersion,
  updateApplicationApiStatus
} from '../../../applications/api/public-api';
import { ApplicationFormDrawer } from '../../../applications/components/ApplicationFormDrawer';
import { downloadApplicationArchive } from '../../../applications/lib/template-download';
import { SettingsSectionSurface } from '../SettingsSectionSurface';
import {
  fetchSettingsApplicationManagement,
  stopApplicationDeletion,
  resumeApplicationDeletion,
  settingsApplicationManagementQueryKey,
  settingsApplicationManagementQueryPrefix,
  type SettingsApplicationManagementItem,
  type SettingsApplicationManagementQuery
} from '../../api/application-management';
import {
  fetchSettingsMembers,
  settingsMembersQueryKey
} from '../../api/identity-access/members';
import {
  APPLICATION_MANAGEMENT_DEFAULT_SORT,
  APPLICATION_PAGE_SIZES,
  pushApplicationManagementRouteState,
  readApplicationManagementRouteState,
  type ApplicationManagementRouteState
} from './application-management-route-state';
import { ApplicationManagementImportButton } from './ApplicationManagementImportButton';
import './application-management-panel.css';

function triggerTypeLabel(
  triggerType: SettingsApplicationManagementItem['workflow_trigger_type']
) {
  if (triggerType === 'event')
    return i18nText('settings', 'auto.workflow_trigger_event');
  if (triggerType === 'schedule') {
    return i18nText('settings', 'auto.workflow_trigger_schedule');
  }
  if (triggerType === 'extension') {
    return i18nText('settings', 'auto.workflow_trigger_extension');
  }
  return '—';
}

function managementFilter(
  state: ApplicationManagementRouteState
): Record<string, unknown> | undefined {
  const clauses: Array<Record<string, unknown>> = [];
  if (state.application_type) {
    clauses.push({ application_type: state.application_type });
  }
  if (state.publication_status) {
    clauses.push({ publication_status: state.publication_status });
  }
  if (state.created_by) {
    clauses.push({ created_by: state.created_by });
  }
  if (state.tag_id) {
    clauses.push({ 'tags.id': state.tag_id });
  }
  if (state.keyword) {
    clauses.push({
      $or: [
        { name: { $includes: state.keyword } },
        { id: { $includes: state.keyword } }
      ]
    });
  }

  return clauses.length > 0 ? { $and: clauses } : undefined;
}

export function ApplicationManagementPanel() {
  const actor = useAuthStore((state) => state.actor);
  const csrfToken = useAuthStore((state) => state.csrfToken) ?? '';
  const queryClient = useQueryClient();
  const { message: messageApi } = App.useApp();
  const [modalApi, modalContextHolder] = Modal.useModal();
  const [routeState, setRouteState] = useState(
    readApplicationManagementRouteState
  );
  const [filterDraft, setFilterDraft] = useState(routeState);
  const [selection, setSelectedApplicationIds] = useState<string[]>([]);
  const [detailsApplicationId, setDetailsApplicationId] = useState<
    string | null
  >(null);
  const [createOpen, setCreateOpen] = useState(false);

  useEffect(() => {
    const handlePopState = () => {
      const nextState = readApplicationManagementRouteState();
      setRouteState(nextState);
      setFilterDraft(nextState);
      setSelectedApplicationIds([]);
    };
    window.addEventListener('popstate', handlePopState);
    return () => window.removeEventListener('popstate', handlePopState);
  }, []);

  const updateRouteState = useCallback(
    (patch: Partial<ApplicationManagementRouteState>) => {
      const nextState = { ...routeState, ...patch };
      pushApplicationManagementRouteState(nextState);
      setRouteState(nextState);
    },
    [routeState]
  );
  const applyFilters = useCallback(() => {
    const nextState = {
      ...filterDraft,
      page: 1,
      pageSize: routeState.pageSize,
      keyword: filterDraft.keyword?.trim() || undefined
    };
    pushApplicationManagementRouteState(nextState);
    setRouteState(nextState);
    setFilterDraft(nextState);
    setSelectedApplicationIds([]);
  }, [filterDraft, routeState.pageSize]);
  const resetFilters = useCallback(() => {
    const nextState: ApplicationManagementRouteState = {
      page: 1,
      pageSize: routeState.pageSize,
      sort: APPLICATION_MANAGEMENT_DEFAULT_SORT
    };
    pushApplicationManagementRouteState(nextState);
    setRouteState(nextState);
    setFilterDraft(nextState);
    setSelectedApplicationIds([]);
  }, [routeState.pageSize]);
  const managementQuery = useMemo<SettingsApplicationManagementQuery>(
    () => ({
      page: routeState.page,
      page_size: routeState.pageSize,
      filter: managementFilter(routeState),
      sort: routeState.sort
    }),
    [routeState]
  );
  const applicationsQuery = useQuery({
    queryKey: settingsApplicationManagementQueryKey(managementQuery),
    queryFn: () => fetchSettingsApplicationManagement(managementQuery),
    refetchInterval: ({ state }) =>
      state.data?.items.some((item) => item.lifecycle_state === 'deleting')
        ? 1500
        : false
  });
  const detailsApplication = applicationsQuery.data?.items.find(
    (item) =>
      item.id === detailsApplicationId && item.lifecycle_state === 'active'
  );
  const catalogQuery = useQuery({
    queryKey: applicationCatalogQueryKey,
    queryFn: fetchApplicationCatalog
  });
  const membersQuery = useQuery({
    queryKey: settingsMembersQueryKey,
    queryFn: () => fetchSettingsMembers(),
    retry: false
  });

  const invalidateApplications = useCallback(async () => {
    await Promise.all([
      queryClient.invalidateQueries({
        queryKey: settingsApplicationManagementQueryPrefix
      }),
      queryClient.invalidateQueries({ queryKey: applicationsQueryKey }),
      queryClient.invalidateQueries({ queryKey: applicationCatalogQueryKey })
    ]);
  }, [queryClient]);
  const deleteMutation = useMutation({
    mutationFn: (applicationId: string) =>
      deleteApplication(applicationId, csrfToken),
    onSuccess: async () => {
      await invalidateApplications();
      messageApi.success(i18nText('applications', 'auto.application_deleted'));
    },
    onError: () =>
      messageApi.error(
        i18nText('applications', 'auto.delete_application_failed')
      )
  });
  const { mutate: controlDeletion, isPending: changingDeletion } = useMutation({
    mutationFn: (application: SettingsApplicationManagementItem) =>
      (application.lifecycle_state === 'deleting'
        ? stopApplicationDeletion
        : resumeApplicationDeletion)(application.id, csrfToken),
    onSettled: () =>
      queryClient.invalidateQueries({
        queryKey: settingsApplicationManagementQueryPrefix
      }),
    onError: () =>
      messageApi.error(
        i18nText('settingsApplicationManagement', 'deletion.change_failed')
      )
  });
  const batchDeleteMutation = useMutation({
    mutationFn: async (applications: SettingsApplicationManagementItem[]) => {
      const succeededIds = new Set<string>();
      const failures: Array<{ id: string; name: string; reason: string }> = [];
      for (const application of applications) {
        try {
          await deleteApplication(application.id, csrfToken);
          succeededIds.add(application.id);
        } catch (error) {
          const status = error instanceof ApiClientError ? error.status : null;
          const reason =
            status === 403
              ? i18nText(
                  'settingsApplicationManagement',
                  'batch_delete.permission_required'
                )
              : status === 404
                ? i18nText(
                    'settingsApplicationManagement',
                    'batch_delete.not_found'
                  )
                : status === 401
                  ? i18nText(
                      'settingsApplicationManagement',
                      'batch_delete.session_expired'
                    )
                  : i18nText(
                      'settingsApplicationManagement',
                      'batch_delete.request_failed'
                    );
          failures.push({ id: application.id, name: application.name, reason });
        }
      }
      return { succeededIds, failures };
    },
    onSuccess: async ({ succeededIds, failures }) => {
      setSelectedApplicationIds((current) =>
        current.filter((id) => !succeededIds.has(id))
      );
      await invalidateApplications();
      const summary = i18nText(
        'settingsApplicationManagement',
        'batch_delete.summary',
        {
          succeeded: succeededIds.size,
          failed: failures.length
        }
      );
      if (failures.length === 0) {
        messageApi.success(summary);
      } else {
        modalApi.warning({
          title: summary,
          okText: i18nText('applications', 'auto.close'),
          content: (
            <ul>
              {failures.map(({ id, name, reason }) => (
                <li key={id}>
                  <strong>{name}</strong>：{reason}
                </li>
              ))}
            </ul>
          )
        });
      }
    }
  });
  const copyMutation = useMutation({
    mutationFn: (application: SettingsApplicationManagementItem) =>
      createApplication(
        {
          application_type: application.application_type,
          name: i18nText('applications', 'auto.copied_application_name', {
            value1: application.name
          }),
          description: application.description,
          icon: application.icon,
          icon_type: application.icon_type,
          icon_background: application.icon_background
        },
        csrfToken
      ),
    onSuccess: async () => {
      await invalidateApplications();
      messageApi.success(i18nText('applications', 'auto.application_copied'));
    },
    onError: () =>
      messageApi.error(i18nText('applications', 'auto.copy_application_failed'))
  });
  const exportMutation = useMutation({
    mutationFn: exportApplicationArchive,
    onSuccess: (archive) => {
      downloadApplicationArchive(archive);
      messageApi.success(i18nText('applications', 'auto.template_exported'));
    },
    onError: () =>
      messageApi.error(i18nText('applications', 'auto.template_export_failed'))
  });
  const revertToDraftMutation = useMutation({
    mutationFn: (applicationId: string) =>
      unpublishApplicationApiVersion(applicationId, csrfToken),
    onSuccess: async () => {
      await invalidateApplications();
      messageApi.success(
        i18nText('applications', 'auto.revert_to_draft_success')
      );
    },
    onError: () =>
      messageApi.error(i18nText('applications', 'auto.revert_to_draft_failed'))
  });
  const receptionMutation = useMutation({
    mutationFn: ({ id, api_enabled }: { id: string; api_enabled: boolean }) =>
      updateApplicationApiStatus(id, api_enabled, csrfToken),
    onSuccess: async () => {
      await invalidateApplications();
      messageApi.success(
        i18nText('applications', 'agent_logs.reception_updated')
      );
    },
    onError: () =>
      messageApi.error(
        i18nText('applications', 'agent_logs.reception_update_failed')
      )
  });
  const publishMutation = useMutation({
    mutationFn: async (applicationId: string) => {
      const mapping = await fetchApplicationApiMapping(applicationId);
      return publishApplicationApiVersion(applicationId, mapping, csrfToken);
    },
    onSuccess: async () => {
      await invalidateApplications();
      messageApi.success(i18nText('agentFlow', 'auto.posted_successfully'));
    },
    onError: () =>
      messageApi.error(i18nText('agentFlow', 'auto.publishing_failed'))
  });
  const setReception = receptionMutation.mutate;
  const updatingReceptionId = receptionMutation.isPending
    ? receptionMutation.variables?.id
    : null;
  const copyApplication = copyMutation.mutate;
  const exportApplications = exportMutation.mutate;
  const deleteApplicationById = deleteMutation.mutateAsync;
  const revertToDraft = revertToDraftMutation.mutateAsync;
  const publishApplication = publishMutation.mutate;
  const publishingApplicationId = publishMutation.isPending
    ? publishMutation.variables
    : null;
  const revertingApplicationId = revertToDraftMutation.isPending
    ? revertToDraftMutation.variables
    : null;

  const can = useConsoleOperationAccess();
  const canCreate = can('application.create.all');
  const canEditAny = can('application.edit.all');
  const canEditOwn = can('application.edit.own');
  const canDeleteAny = can('application.delete.all');
  const canDeleteOwn = can('application.delete.own');
  const canEdit = useCallback(
    (application: SettingsApplicationManagementItem) =>
      canEditAny || (canEditOwn && application.created_by === actor?.id),
    [actor?.id, canEditAny, canEditOwn]
  );
  const canDelete = useCallback(
    (application: SettingsApplicationManagementItem) =>
      canDeleteAny || (canDeleteOwn && application.created_by === actor?.id),
    [actor?.id, canDeleteAny, canDeleteOwn]
  );

  const selectedApplications = (applicationsQuery.data?.items ?? []).filter(
    (application) =>
      application.lifecycle_state === 'active' &&
      selection.includes(application.id)
  );
  const selectedApplicationIds = selectedApplications.map(
    (application) => application.id
  );
  const canDeleteSelection =
    selectedApplicationIds.length > 0 && selectedApplications.every(canDelete);
  const confirmBatchDelete = () => {
    const confirmation = modalApi.confirm({
      title: i18nText('settingsApplicationManagement', 'batch_delete.title'),
      content: `${i18nText(
        'settingsApplicationManagement',
        'batch_delete.confirm',
        {
          count: selectedApplications.length
        }
      )} ${i18nText('settingsApplicationManagement', 'deletion.warning')}`,
      okText: i18nText('applications', 'auto.delete'),
      okButtonProps: { danger: true },
      cancelText: i18nText('applications', 'auto.cancel'),
      onOk: () => {
        confirmation.update({
          cancelButtonProps: { disabled: true },
          keyboard: false
        });
        return batchDeleteMutation.mutateAsync(selectedApplications);
      }
    });
  };

  const confirmDelete = useCallback(
    (application: SettingsApplicationManagementItem) => {
      const confirmation = modalApi.confirm({
        title: i18nText('applications', 'auto.delete_application'),
        content: `${i18nText('settingsApplicationManagement', 'deletion.confirm', { name: application.name })} ${i18nText('settingsApplicationManagement', 'deletion.warning')}`,
        okText: i18nText('applications', 'auto.delete'),
        okButtonProps: { danger: true },
        cancelText: i18nText('applications', 'auto.cancel'),
        onOk: async () => {
          confirmation.update({
            cancelButtonProps: { disabled: true },
            keyboard: false
          });
          try {
            await deleteApplicationById(application.id);
          } finally {
            confirmation.update({
              cancelButtonProps: { disabled: false },
              keyboard: true
            });
          }
        }
      });
    },
    [deleteApplicationById, modalApi]
  );

  const confirmRevertToDraft = useCallback(
    (application: SettingsApplicationManagementItem) => {
      modalApi.confirm({
        title: i18nText('applications', 'auto.revert_to_draft'),
        content: i18nText(
          'applications',
          'auto.revert_to_draft_confirm_content'
        ),
        okText: i18nText('applications', 'auto.revert_to_draft'),
        cancelText: i18nText('applications', 'auto.cancel'),
        onOk: () => revertToDraft(application.id)
      });
    },
    [modalApi, revertToDraft]
  );

  const columns = useMemo<
    Array<DataTableColumn<SettingsApplicationManagementItem>>
  >(
    () => [
      {
        key: 'name',
        title: i18nText('applications', 'auto.name'),
        width: 220,
        render: (_, application) => (
          <Typography.Text strong>{application.name}</Typography.Text>
        )
      },
      {
        key: 'description',
        title: i18nText('applications', 'auto.description'),
        width: 320,
        sizing: 'fill',
        render: (_, application) => (
          <Typography.Text
            className="application-management-panel__application-description"
            type="secondary"
          >
            {application.description ||
              i18nText('applications', 'auto.application_description_empty')}
          </Typography.Text>
        )
      },
      {
        key: 'application_type',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_type'
        ),
        width: 120,
        render: (_, application) => (
          <Tag>
            {catalogQuery.data?.types.find(
              (type) => type.value === application.application_type
            )?.label ?? '—'}
          </Tag>
        )
      },
      {
        key: 'workflow_trigger_type',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_trigger'
        ),
        width: 120,
        render: (_, application) =>
          triggerTypeLabel(application.workflow_trigger_type)
      },
      {
        key: 'publication_status',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_availability_status'
        ),
        width: 120,
        render: (_, application) =>
          application.lifecycle_state !== 'active' ? (
            <div>
              <Tag>
                {application.lifecycle_state === 'deleting'
                  ? i18nText(
                      'settingsApplicationManagement',
                      'deletion.deleting'
                    )
                  : i18nText(
                      'settingsApplicationManagement',
                      'deletion.paused'
                    )}
              </Tag>
              <Progress
                size="small"
                showInfo={false}
                percent={
                  application.deletion_total_units
                    ? (100 * application.deletion_completed_units) /
                      application.deletion_total_units
                    : 0
                }
              />
              <Typography.Text>
                {application.deletion_completed_units} /{' '}
                {application.deletion_total_units}
              </Typography.Text>
            </div>
          ) : application.application_type === 'agent_logs' ? (
            <Tag color={application.api_enabled ? 'success' : 'default'}>
              {application.api_enabled
                ? i18nText('applications', 'agent_logs.reception_enabled')
                : i18nText('applications', 'agent_logs.reception_disabled')}
            </Tag>
          ) : (
            <Tag
              color={
                application.publication_status === 'published'
                  ? 'success'
                  : 'default'
              }
            >
              {application.publication_status === 'published'
                ? i18nText('settings', 'auto.published')
                : i18nText('settings', 'auto.unpublished')}
            </Tag>
          )
      },
      {
        key: 'created_by_display_name',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_creator'
        ),
        dataIndex: 'created_by_display_name',
        width: 150
      },
      {
        key: 'tags',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_tags'
        ),
        width: 180,
        render: (_, application) =>
          application.tags.length > 0 ? (
            <Space size={[4, 4]} wrap>
              {application.tags.map((tag) => (
                <Tag key={tag.id}>{tag.name}</Tag>
              ))}
            </Space>
          ) : (
            '—'
          )
      },
      {
        key: 'created_at',
        title: i18nText('applications', 'auto.created_at'),
        dataIndex: 'created_at',
        width: 180,
        render: (value) => formatDateTime(value as string)
      },
      {
        key: 'updated_at',
        title: i18nText('applications', 'auto.updated_at'),
        dataIndex: 'updated_at',
        width: 180,
        render: (value) => formatDateTime(value as string)
      },
      {
        key: 'publication_control',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_publication_control'
        ),
        width: 100,
        render: (_, application) => {
          const editAllowed =
            application.lifecycle_state === 'active' && canEdit(application);
          if (application.application_type === 'agent_logs') {
            return (
              <Tooltip
                title={i18nText('applications', 'agent_logs.reception_help')}
              >
                <Switch
                  aria-label={i18nText('applications', 'agent_logs.reception')}
                  checked={application.api_enabled}
                  disabled={!editAllowed}
                  loading={updatingReceptionId === application.id}
                  onClick={(_, event) => event.stopPropagation()}
                  onChange={(api_enabled) =>
                    setReception({ id: application.id, api_enabled })
                  }
                />
              </Tooltip>
            );
          }
          return (
            <Tooltip
              title={i18nText(
                'settingsApplicationManagement',
                'auto.application_management_publication_control'
              )}
            >
              <Switch
                checked={application.publication_status === 'published'}
                disabled={!editAllowed}
                loading={
                  publishingApplicationId === application.id ||
                  revertingApplicationId === application.id
                }
                onClick={(_, event) => event.stopPropagation()}
                onChange={(published) => {
                  if (published) {
                    publishApplication(application.id);
                  } else {
                    confirmRevertToDraft(application);
                  }
                }}
              />
            </Tooltip>
          );
        }
      },
      {
        key: 'actions',
        title: i18nText(
          'settingsApplicationManagement',
          'auto.application_management_actions'
        ),
        width: 160,
        minWidth: 160,
        align: 'center',
        render: (_, application) => {
          const editAllowed =
            application.lifecycle_state === 'active' && canEdit(application);
          const deleteAllowed = canDelete(application);
          if (application.lifecycle_state !== 'active') {
            return (
              <Button
                size="small"
                disabled={!deleteAllowed || changingDeletion}
                onClick={() => controlDeletion(application)}
              >
                {application.lifecycle_state === 'deleting'
                  ? i18nText('settingsApplicationManagement', 'deletion.stop')
                  : i18nText(
                      'settingsApplicationManagement',
                      'deletion.resume'
                    )}
              </Button>
            );
          }
          return (
            <DataTableRowActions
              moreAriaLabel={i18nText(
                'applications',
                'auto.more_actions_named',
                { value1: application.name }
              )}
              actions={[
                {
                  key: 'view',
                  label: i18nText('settings', 'auto.view'),
                  href: `/applications/${application.id}/orchestration`
                },
                {
                  key: 'edit',
                  label: i18nText('settings', 'auto.edit'),
                  disabled: !editAllowed,
                  tooltip: editAllowed
                    ? undefined
                    : i18nText(
                        'settingsApplicationManagement',
                        'auto.application_management_permission_required'
                      ),
                  onClick: () => setDetailsApplicationId(application.id)
                },
                {
                  key: 'copy',
                  icon: <CopyOutlined />,
                  label: i18nText('applications', 'auto.copy'),
                  disabled: !canCreate,
                  onClick: () => copyApplication(application)
                },
                {
                  key: 'export',
                  icon: <ExportOutlined />,
                  label: i18nText('applications', 'auto.export_template'),
                  disabled: exportMutation.isPending,
                  onClick: () => exportApplications([application.id])
                },
                {
                  key: 'delete',
                  icon: <DeleteOutlined />,
                  label: i18nText('applications', 'auto.delete'),
                  danger: true,
                  disabled:
                    !deleteAllowed ||
                    batchDeleteMutation.isPending ||
                    deleteMutation.isPending,
                  onClick: () => confirmDelete(application)
                }
              ]}
            />
          );
        }
      }
    ],
    [
      batchDeleteMutation.isPending,
      catalogQuery.data,
      deleteMutation.isPending,
      controlDeletion,
      changingDeletion,
      canCreate,
      canDelete,
      canEdit,
      confirmDelete,
      confirmRevertToDraft,
      copyApplication,
      exportApplications,
      exportMutation.isPending,
      publishApplication,
      setReception,
      updatingReceptionId,
      publishingApplicationId,
      revertingApplicationId
    ]
  );
  const tableConfiguration = usePersistedDataTableConfiguration({
    columns,
    storageKey: 'settings.application_management'
  });
  const catalog: ApplicationCatalog = catalogQuery.data ?? {
    collectors: [],
    types: [],
    workflow_triggers: [],
    tags: []
  };
  const expandedFilterFields = (
    <>
      <DataTableFilterField
        label={i18nText(
          'settingsApplicationManagement',
          'auto.application_management_publication_status'
        )}
      >
        <Select
          allowClear
          aria-label={i18nText(
            'settingsApplicationManagement',
            'auto.application_management_publication_status'
          )}
          placeholder={i18nText(
            'settingsApplicationManagement',
            'auto.application_management_all_publication_statuses'
          )}
          value={filterDraft.publication_status}
          options={[
            {
              value: 'published',
              label: i18nText('settings', 'auto.published')
            },
            {
              value: 'unpublished',
              label: i18nText('settings', 'auto.unpublished')
            },
            {
              value: 'not_applicable',
              label: i18nText(
                'applications',
                'agent_logs.publication_not_applicable'
              )
            }
          ]}
          onChange={(publication_status) =>
            setFilterDraft((current) => ({
              ...current,
              publication_status
            }))
          }
        />
      </DataTableFilterField>
      <DataTableFilterField
        label={i18nText(
          'settingsApplicationManagement',
          'auto.application_management_creator'
        )}
      >
        <Select
          allowClear
          showSearch
          loading={membersQuery.isPending}
          status={membersQuery.isError ? 'error' : undefined}
          optionFilterProp="label"
          aria-label={i18nText(
            'settingsApplicationManagement',
            'auto.application_management_creator'
          )}
          placeholder={i18nText(
            'settingsApplicationManagement',
            'auto.application_management_all_creators'
          )}
          notFoundContent={
            membersQuery.isError
              ? i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_creators_load_failed'
                )
              : undefined
          }
          value={filterDraft.created_by}
          options={(membersQuery.data ?? []).map((member) => ({
            value: member.id,
            label: member.name || member.nickname || member.account
          }))}
          onChange={(created_by) =>
            setFilterDraft((current) => ({ ...current, created_by }))
          }
        />
      </DataTableFilterField>
      <DataTableFilterField
        label={i18nText(
          'settingsApplicationManagement',
          'auto.application_management_tags'
        )}
      >
        <Select
          allowClear
          aria-label={i18nText(
            'settingsApplicationManagement',
            'auto.application_management_tags'
          )}
          placeholder={i18nText(
            'settingsApplicationManagement',
            'auto.application_management_all_tags'
          )}
          value={filterDraft.tag_id}
          options={catalog.tags.map((tag) => ({
            value: tag.id,
            label: tag.name
          }))}
          onChange={(tag_id) =>
            setFilterDraft((current) => ({ ...current, tag_id }))
          }
        />
      </DataTableFilterField>
    </>
  );

  return (
    <SettingsSectionSurface heightMode="fill">
      {modalContextHolder}
      <DataTableLayout
        filters={
          <DataTableFilterForm
            ariaLabel={i18nText(
              'settingsApplicationManagement',
              'auto.application_management_apply_filters'
            )}
            collapseLabel={i18nText(
              'settingsApplicationManagement',
              'auto.application_management_collapse_filters'
            )}
            expandLabel={i18nText(
              'settingsApplicationManagement',
              'auto.application_management_expand_filters'
            )}
            expandedFields={expandedFilterFields}
            resetLabel={i18nText(
              'settingsApplicationManagement',
              'auto.application_management_reset_filters'
            )}
            submitLabel={i18nText(
              'settingsApplicationManagement',
              'auto.application_management_apply_filters'
            )}
            onReset={resetFilters}
            onSubmit={applyFilters}
          >
            <DataTableFilterField
              label={i18nText(
                'settingsApplicationManagement',
                'auto.application_management_type'
              )}
            >
              <Select<SettingsApplicationManagementItem['application_type']>
                allowClear
                aria-label={i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_type'
                )}
                placeholder={i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_all_types'
                )}
                value={filterDraft.application_type}
                options={catalog.types}
                onChange={(application_type) =>
                  setFilterDraft((current) => ({
                    ...current,
                    application_type
                  }))
                }
              />
            </DataTableFilterField>
            <DataTableFilterField
              label={i18nText(
                'settingsApplicationManagement',
                'auto.application_management_keyword'
              )}
            >
              <Input
                aria-label={i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_search'
                )}
                placeholder={i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_search'
                )}
                type="search"
                value={filterDraft.keyword ?? ''}
                onChange={(event) =>
                  setFilterDraft((current) => ({
                    ...current,
                    keyword: event.target.value
                  }))
                }
              />
            </DataTableFilterField>
            <DataTableFilterField
              label={i18nText(
                'settingsApplicationManagement',
                'auto.application_management_sort'
              )}
            >
              <Select
                aria-label={i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_sort'
                )}
                value={filterDraft.sort}
                options={[
                  {
                    value: 'updated_at:desc',
                    label: i18nText(
                      'settingsApplicationManagement',
                      'auto.application_management_sort_updated_desc'
                    )
                  },
                  {
                    value: 'created_at:desc',
                    label: i18nText(
                      'settingsApplicationManagement',
                      'auto.application_management_sort_created_desc'
                    )
                  },
                  {
                    value: 'name:asc',
                    label: i18nText(
                      'settingsApplicationManagement',
                      'auto.application_management_sort_name_asc'
                    )
                  }
                ]}
                onChange={(sort) =>
                  setFilterDraft((current) => ({ ...current, sort }))
                }
              />
            </DataTableFilterField>
          </DataTableFilterForm>
        }
      >
        <DataTable<SettingsApplicationManagementItem>
          columns={columns}
          configuration={tableConfiguration}
          dataSource={applicationsQuery.data?.items ?? []}
          loading={applicationsQuery.isLoading}
          page={routeState.page}
          pageSize={routeState.pageSize}
          pageSizeOptions={APPLICATION_PAGE_SIZES}
          rowKey="id"
          rowSelection={{
            selectedRowKeys: selectedApplicationIds,
            getCheckboxProps: (application) => ({
              disabled:
                application.lifecycle_state !== 'active' ||
                batchDeleteMutation.isPending
            }),
            onChange: (keys) =>
              setSelectedApplicationIds(keys.map((key) => String(key)))
          }}
          toolbar={
            <Flex justify="flex-end" gap={8} wrap>
              {canCreate ? (
                <Button
                  aria-label={i18nText('settings', 'auto.new')}
                  icon={<PlusOutlined />}
                  type="primary"
                  onClick={() => setCreateOpen(true)}
                >
                  {i18nText('settings', 'auto.new')}
                </Button>
              ) : null}
              {canDeleteAny || canDeleteOwn ? (
                <Tooltip
                  title={
                    selectedApplicationIds.length > 0 && !canDeleteSelection
                      ? i18nText(
                          'settingsApplicationManagement',
                          'batch_delete.selection_permission_required'
                        )
                      : undefined
                  }
                >
                  <span className={selectedApplicationIds.length ? undefined : 'application-management-panel__empty-batch'}>
                    <Button
                      danger
                      aria-label={i18nText(
                        'settingsApplicationManagement',
                        'batch_delete.action',
                        {
                          count: selectedApplicationIds.length
                        }
                      )}
                      icon={<DeleteOutlined />}
                      disabled={
                        !canDeleteSelection ||
                        batchDeleteMutation.isPending ||
                        deleteMutation.isPending
                      }
                      loading={batchDeleteMutation.isPending}
                      onClick={confirmBatchDelete}
                    >
                      {i18nText(
                        'settingsApplicationManagement',
                        'batch_delete.action',
                        {
                          count: selectedApplicationIds.length
                        }
                      )}
                    </Button>
                  </span>
                </Tooltip>
              ) : null}
              {canCreate ? (
                <ApplicationManagementImportButton
                  csrfToken={csrfToken}
                  onImported={invalidateApplications}
                />
              ) : null}
              <Button
                className={selectedApplicationIds.length ? undefined : 'application-management-panel__empty-batch'}
                icon={<ExportOutlined />}
                disabled={selectedApplicationIds.length === 0}
                loading={exportMutation.isPending}
                onClick={() => exportApplications(selectedApplicationIds)}
              >
                {i18nText(
                  'settingsApplicationManagement',
                  'auto.application_management_export_applications',
                  { value1: selectedApplicationIds.length }
                )}
              </Button>
              <Button onClick={() => applicationsQuery.refetch()}>
                {i18nText('settings', 'auto.refresh')}
              </Button>
              <DataTableColumnSettings
                columns={columns}
                configuration={tableConfiguration}
              />
            </Flex>
          }
          total={applicationsQuery.data?.total ?? 0}
          onPageChange={(page, pageSize) => {
            setSelectedApplicationIds([]);
            updateRouteState({ page, pageSize });
          }}
        />
      </DataTableLayout>

      <ApplicationFormDrawer
        open={createOpen}
        csrfToken={csrfToken}
        intent={{
          kind: 'create',
          onCreated: () => void invalidateApplications()
        }}
        onClose={() => setCreateOpen(false)}
      />

      <ApplicationFormDrawer
        open={Boolean(detailsApplication)}
        csrfToken={csrfToken}
        intent={{
          kind: 'edit',
          applicationId: detailsApplication?.id ?? '',
          onSaved: () => void invalidateApplications()
        }}
        onClose={() => setDetailsApplicationId(null)}
      />
    </SettingsSectionSurface>
  );
}
