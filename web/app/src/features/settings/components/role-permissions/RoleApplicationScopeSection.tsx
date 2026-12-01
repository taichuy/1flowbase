import { useMemo, useState } from 'react';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  App,
  Button,
  Empty,
  Segmented,
  Select,
  Space,
  Table,
  Typography
} from 'antd';
import type { ColumnsType } from 'antd/es/table';
import { SaveOutlined } from '@ant-design/icons';

import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { i18nText } from '../../../../shared/i18n/text';
import { useAuthStore } from '../../../../state/auth-store';
import {
  fetchSettingsRoleApplicationScope,
  replaceSettingsRoleApplicationScope,
  settingsRoleApplicationScopeQueryKey,
  type SettingsRoleApplicationScopeItem,
  type SettingsRoleApplicationScopeMode
} from '../../api/identity-access/roles';

interface RoleApplicationScopeSectionProps {
  roleCode: string;
  canEdit: boolean;
  hasCreateApplicationGrant: boolean;
}

interface ScopeDraft {
  roleCode: string;
  mode: SettingsRoleApplicationScopeMode;
  applicationIds: string[];
}

function formatApplicationType(item: SettingsRoleApplicationScopeItem): string {
  if (item.application_type === 'agent_flow') {
    return i18nText('settings', 'application_allowlist.type_agent_flow');
  }
  if (item.application_type === 'agent_logs') {
    return i18nText('settings', 'application_allowlist.type_agent_logs');
  }
  if (item.workflow_trigger_type === 'extension') {
    return i18nText('settings', 'application_allowlist.type_workflow_extension');
  }
  if (item.workflow_trigger_type === 'schedule') {
    return i18nText('settings', 'application_allowlist.type_workflow_schedule');
  }
  if (item.workflow_trigger_type === 'event') {
    return i18nText('settings', 'application_allowlist.type_workflow_event');
  }
  return i18nText('settings', 'application_allowlist.type_workflow');
}

function sameIdSet(left: string[], right: string[]): boolean {
  if (left.length !== right.length) return false;
  const set = new Set(left);
  return right.every((id) => set.has(id));
}

export function RoleApplicationScopeSection({
  roleCode,
  canEdit,
  hasCreateApplicationGrant
}: RoleApplicationScopeSectionProps) {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const [draft, setDraft] = useState<ScopeDraft | null>(null);

  const scopeQuery = useQuery({
    queryKey: settingsRoleApplicationScopeQueryKey(roleCode),
    queryFn: () => fetchSettingsRoleApplicationScope(roleCode)
  });

  const serverScope = scopeQuery.data;
  const activeDraft = draft && draft.roleCode === roleCode ? draft : null;
  const mode: SettingsRoleApplicationScopeMode =
    activeDraft?.mode ?? serverScope?.mode ?? 'unrestricted';
  const selectedIds: string[] = useMemo(
    () => activeDraft?.applicationIds ?? serverScope?.application_ids ?? [],
    [activeDraft?.applicationIds, serverScope?.application_ids]
  );

  const isDirty = useMemo(() => {
    if (!serverScope || !activeDraft) return false;
    if (activeDraft.mode !== serverScope.mode) return true;
    if (activeDraft.mode === 'unrestricted') return false;
    return !sameIdSet(activeDraft.applicationIds, serverScope.application_ids);
  }, [activeDraft, serverScope]);

  const workspaceApplications = useMemo(
    () => serverScope?.applications ?? [],
    [serverScope?.applications]
  );

  const selectedIdSet = useMemo(() => new Set(selectedIds), [selectedIds]);

  const selectedApplications = useMemo(() => {
    const byId = new Map(
      workspaceApplications.map((item) => [item.id, item] as const)
    );
    return selectedIds
      .map((id) => byId.get(id))
      .filter((item): item is SettingsRoleApplicationScopeItem =>
        Boolean(item)
      );
  }, [selectedIds, workspaceApplications]);

  const availableOptions = useMemo(
    () =>
      workspaceApplications
        .filter((item) => !selectedIdSet.has(item.id))
        .map((item) => ({
          value: item.id,
          label: item.name
        })),
    [selectedIdSet, workspaceApplications]
  );

  const replaceScopeMutation = useMutation({
    mutationFn: async () => {
      if (!csrfToken) throw new Error('missing csrf token');
      const nextApplicationIds = mode === 'allowlist' ? selectedIds : [];
      return replaceSettingsRoleApplicationScope(
        roleCode,
        {
          mode,
          application_ids: nextApplicationIds
        },
        csrfToken
      );
    },
    onSuccess: async (saved) => {
      queryClient.setQueryData(
        settingsRoleApplicationScopeQueryKey(roleCode),
        saved
      );
      setDraft(null);
      await queryClient.invalidateQueries({
        queryKey: settingsRoleApplicationScopeQueryKey(roleCode)
      });
      message.success(i18nText('settings', 'application_allowlist.saved'));
    },
    onError: () => {
      message.error(i18nText('settings', 'application_allowlist.save_failed'));
    }
  });

  if (scopeQuery.isLoading) {
    return <LoadingState />;
  }

  if (scopeQuery.isError || !serverScope) {
    return (
      <Alert
        type="error"
        showIcon
        title={i18nText('settings', 'application_allowlist.load_failed')}
        action={
          <Button onClick={() => void scopeQuery.refetch()}>
            {i18nText('settings', 'application_allowlist.retry')}
          </Button>
        }
      />
    );
  }

  const updateDraft = (
    nextMode: SettingsRoleApplicationScopeMode,
    nextIds: string[]
  ) => {
    setDraft({
      roleCode,
      mode: nextMode,
      applicationIds: nextIds
    });
  };

  const handleAddApplication = (applicationId: string) => {
    if (!applicationId || selectedIdSet.has(applicationId)) return;
    updateDraft('allowlist', [...selectedIds, applicationId]);
  };

  const handleRemoveApplication = (applicationId: string) => {
    updateDraft(
      'allowlist',
      selectedIds.filter((id) => id !== applicationId)
    );
  };

  const columns: ColumnsType<SettingsRoleApplicationScopeItem> = [
    {
      title: i18nText('settings', 'application_allowlist.column_application'),
      key: 'application',
      render: (_value, item) => (
        <Space orientation="vertical" size={0}>
          <Typography.Text strong>{item.name}</Typography.Text>
          {item.description ? (
            <Typography.Text type="secondary" className="role-application-scope__desc">
              {item.description}
            </Typography.Text>
          ) : null}
        </Space>
      )
    },
    {
      title: i18nText('settings', 'application_allowlist.column_type'),
      key: 'type',
      width: 200,
      render: (_value, item) => (
        <Typography.Text type="secondary">
          {formatApplicationType(item)}
        </Typography.Text>
      )
    },
    {
      title: i18nText('settings', 'application_allowlist.column_action'),
      key: 'action',
      width: 100,
      align: 'right',
      render: (_value, item) => (
        <Button
          type="link"
          danger
          disabled={!canEdit || replaceScopeMutation.isPending}
          onClick={() => handleRemoveApplication(item.id)}
        >
          {i18nText('settings', 'application_allowlist.remove')}
        </Button>
      )
    }
  ];

  return (
    <div className="role-application-scope">
      <div className="role-application-scope__header">
        <div className="role-application-scope__heading">
          <Typography.Text strong>
            {i18nText('settings', 'application_allowlist.title')}
          </Typography.Text>
          <Typography.Paragraph
            type="secondary"
            className="role-application-scope__summary"
          >
            {i18nText('settings', 'application_allowlist.description')}
          </Typography.Paragraph>
        </div>
        <div className="role-application-scope__controls">
          <Segmented<SettingsRoleApplicationScopeMode>
            aria-label={i18nText('settings', 'application_allowlist.title')}
            disabled={!canEdit || replaceScopeMutation.isPending}
            value={mode}
            options={[
              {
                label: i18nText(
                  'settings',
                  'application_allowlist.mode_unrestricted'
                ),
                value: 'unrestricted'
              },
              {
                label: i18nText(
                  'settings',
                  'application_allowlist.mode_allowlist'
                ),
                value: 'allowlist'
              }
            ]}
            onChange={(nextMode) => updateDraft(nextMode, selectedIds)}
          />
          <Button
            type="primary"
            icon={<SaveOutlined />}
            loading={replaceScopeMutation.isPending}
            disabled={!canEdit || !isDirty || replaceScopeMutation.isPending}
            onClick={() => replaceScopeMutation.mutate()}
          >
            {i18nText('settings', 'application_allowlist.save')}
          </Button>
        </div>
      </div>

      {mode === 'unrestricted' ? (
        <Typography.Paragraph
          type="secondary"
          className="role-application-scope__hint"
        >
          {i18nText('settings', 'application_allowlist.unrestricted_hint')}
        </Typography.Paragraph>
      ) : (
        <Space orientation="vertical" size="middle" style={{ width: '100%' }}>
          {selectedApplications.length === 0 ? (
            <Alert
              type="warning"
              showIcon
              title={i18nText(
                'settings',
                'application_allowlist.empty_allowlist_warning'
              )}
            />
          ) : null}
          {hasCreateApplicationGrant ? (
            <Alert
              type="info"
              showIcon
              title={i18nText(
                'settings',
                'application_allowlist.create_application_notice'
              )}
            />
          ) : null}
          <div className="role-application-scope__add-row">
            <Select<string>
              className="role-application-scope__select"
              showSearch
              optionFilterProp="label"
              value={undefined}
              disabled={
                !canEdit ||
                replaceScopeMutation.isPending ||
                availableOptions.length === 0
              }
              placeholder={
                workspaceApplications.length === 0
                  ? i18nText(
                      'settings',
                      'application_allowlist.empty_workspace_apps'
                    )
                  : availableOptions.length === 0
                    ? i18nText(
                        'settings',
                        'application_allowlist.all_selected_placeholder'
                      )
                    : i18nText(
                        'settings',
                        'application_allowlist.add_placeholder'
                      )
              }
              options={availableOptions}
              onChange={handleAddApplication}
            />
          </div>
          <Table
            rowKey="id"
            pagination={false}
            scroll={{ x: 'max-content' }}
            dataSource={selectedApplications}
            columns={columns}
            locale={{
              emptyText: (
                <Empty
                  image={Empty.PRESENTED_IMAGE_SIMPLE}
                  description={i18nText(
                    'settings',
                    'application_allowlist.empty_selected'
                  )}
                />
              )
            }}
          />
        </Space>
      )}
    </div>
  );
}
