import { useMemo, useState } from 'react';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import {
  Alert,
  App,
  Button,
  Empty,
  Input,
  Modal,
  Segmented,
  Table,
  Typography
} from 'antd';
import type { ColumnsType } from 'antd/es/table';
import { PlusOutlined, SaveOutlined } from '@ant-design/icons';

import {
  FALLBACK_APP_LOCALE,
  toAppLocale
} from '../../../../shared/i18n/locales';
import { i18nText } from '../../../../shared/i18n/text';
import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { useAuthStore } from '../../../../state/auth-store';
import {
  fetchSettingsRoleApplicationScope,
  replaceSettingsRoleApplicationScope,
  settingsRoleApplicationScopeQueryKey,
  type SettingsRoleApplicationKind,
  type SettingsRoleApplicationScopeItem,
  type SettingsRoleApplicationScopeLocale,
  type SettingsRoleApplicationScopeMode,
  type SettingsRoleApplicationScopeRule
} from '../../api/identity-access/roles';

interface RoleApplicationScopeSectionProps {
  roleCode: string;
  canEdit: boolean;
}

interface RuleState {
  mode: SettingsRoleApplicationScopeMode;
  application_ids: string[];
}

interface ScopeDraft {
  roleCode: string;
  rulesByKind: Partial<Record<SettingsRoleApplicationKind, RuleState>>;
}

const DEFAULT_RULE: RuleState = {
  mode: 'unrestricted',
  application_ids: []
};

function sameIdSet(left: string[], right: string[]): boolean {
  if (left.length !== right.length) return false;
  const set = new Set(left);
  return right.every((id) => set.has(id));
}

function buildRuleMap(
  rules: SettingsRoleApplicationScopeRule[]
): Partial<Record<SettingsRoleApplicationKind, RuleState>> {
  const map: Partial<Record<SettingsRoleApplicationKind, RuleState>> = {};
  for (const rule of rules) {
    map[rule.kind] = {
      mode: rule.mode,
      application_ids: [...rule.application_ids]
    };
  }
  return map;
}

function formatKindStatus(rule: RuleState): string {
  if (rule.mode === 'unrestricted') {
    return i18nText('settings', 'application_allowlist.mode_unrestricted');
  }
  if (rule.mode === 'own_plus_allowlist') {
    return i18nText('settings', 'application_allowlist.kind_status_own_plus', {
      count: rule.application_ids.length
    });
  }
  return i18nText('settings', 'application_allowlist.kind_status_allowlist', {
    count: rule.application_ids.length
  });
}

function renderApplicationEndpoint(item: SettingsRoleApplicationScopeItem) {
  if (item.kind === 'workflow_extension') {
    if (item.extension_slug) {
      const method = (item.extension_method ?? 'POST').toUpperCase();
      return (
        <Typography.Text code className="role-application-scope__endpoint-code">
          {`${method} /api/ex/${item.extension_slug}`}
        </Typography.Text>
      );
    }
    return (
      <Typography.Text type="secondary">
        {i18nText('settings', 'application_allowlist.endpoint_unpublished')}
      </Typography.Text>
    );
  }
  if (item.kind === 'agent_flow') {
    return (
      <Typography.Text type={item.api_enabled ? undefined : 'secondary'}>
        {i18nText(
          'settings',
          item.api_enabled
            ? 'application_allowlist.endpoint_api_enabled'
            : 'application_allowlist.endpoint_api_disabled'
        )}
      </Typography.Text>
    );
  }
  if (item.kind === 'workflow_schedule') {
    return (
      <Typography.Text type="secondary">
        {i18nText('settings', 'application_allowlist.endpoint_schedule')}
      </Typography.Text>
    );
  }
  if (item.kind === 'workflow_event') {
    return (
      <Typography.Text type="secondary">
        {i18nText('settings', 'application_allowlist.endpoint_event')}
      </Typography.Text>
    );
  }
  return (
    <Typography.Text type="secondary">
      {i18nText('settings', 'application_allowlist.endpoint_logs')}
    </Typography.Text>
  );
}

export function RoleApplicationScopeSection({
  roleCode,
  canEdit
}: RoleApplicationScopeSectionProps) {
  const { message } = App.useApp();
  const { i18n } = useTranslation();
  const queryClient = useQueryClient();
  const csrfToken = useAuthStore((state) => state.csrfToken);

  const locale: SettingsRoleApplicationScopeLocale =
    toAppLocale(i18n.resolvedLanguage) ??
    toAppLocale(i18n.language) ??
    FALLBACK_APP_LOCALE;

  const [draft, setDraft] = useState<ScopeDraft | null>(null);
  const [selectedKind, setSelectedKind] =
    useState<SettingsRoleApplicationKind | null>(null);
  const [isAddModalOpen, setIsAddModalOpen] = useState(false);
  const [modalSearch, setModalSearch] = useState('');
  const [modalSelectedIds, setModalSelectedIds] = useState<string[]>([]);

  const scopeQuery = useQuery({
    queryKey: settingsRoleApplicationScopeQueryKey(roleCode, locale),
    queryFn: () => fetchSettingsRoleApplicationScope(roleCode, locale)
  });

  const serverScope = scopeQuery.data;
  const kinds = useMemo(() => serverScope?.kinds ?? [], [serverScope?.kinds]);
  const activeKindEntry = useMemo(() => {
    if (kinds.length === 0) return null;
    if (selectedKind) {
      const matched = kinds.find((entry) => entry.kind === selectedKind);
      if (matched) return matched;
    }
    return kinds[0];
  }, [kinds, selectedKind]);
  const activeKind = activeKindEntry?.kind ?? null;

  const serverRulesByKind = useMemo(
    () => buildRuleMap(serverScope?.rules ?? []),
    [serverScope?.rules]
  );

  const activeDraft = draft && draft.roleCode === roleCode ? draft : null;
  const effectiveRulesByKind = activeDraft?.rulesByKind ?? serverRulesByKind;

  const getRuleForKind = (kind: SettingsRoleApplicationKind): RuleState =>
    effectiveRulesByKind[kind] ?? DEFAULT_RULE;

  const isDirty = useMemo(() => {
    if (!serverScope || !activeDraft) return false;
    return kinds.some(({ kind }) => {
      const serverRule = serverRulesByKind[kind] ?? DEFAULT_RULE;
      const draftRule = activeDraft.rulesByKind[kind] ?? DEFAULT_RULE;
      if (draftRule.mode !== serverRule.mode) return true;
      if (draftRule.mode === 'unrestricted') return false;
      return !sameIdSet(draftRule.application_ids, serverRule.application_ids);
    });
  }, [activeDraft, kinds, serverRulesByKind, serverScope]);

  const appsByKind = useMemo(() => {
    const grouped = new Map<
      SettingsRoleApplicationKind,
      SettingsRoleApplicationScopeItem[]
    >();
    for (const item of serverScope?.applications ?? []) {
      const list = grouped.get(item.kind);
      if (list) {
        list.push(item);
      } else {
        grouped.set(item.kind, [item]);
      }
    }
    return grouped;
  }, [serverScope?.applications]);

  const activeKindRule = activeKind ? getRuleForKind(activeKind) : DEFAULT_RULE;
  const activeKindApplications = useMemo(
    () => (activeKind ? (appsByKind.get(activeKind) ?? []) : []),
    [activeKind, appsByKind]
  );

  const activeSelectedIdSet = useMemo(
    () => new Set(activeKindRule.application_ids),
    [activeKindRule.application_ids]
  );

  const selectedApplications = useMemo(() => {
    const byId = new Map(
      activeKindApplications.map((item) => [item.id, item] as const)
    );
    return activeKindRule.application_ids
      .map((id) => byId.get(id))
      .filter((item): item is SettingsRoleApplicationScopeItem =>
        Boolean(item)
      );
  }, [activeKindApplications, activeKindRule.application_ids]);

  const availableApplicationsForKind = useMemo(
    () =>
      activeKindApplications.filter(
        (item) => !activeSelectedIdSet.has(item.id)
      ),
    [activeKindApplications, activeSelectedIdSet]
  );

  const filteredModalApplications = useMemo(() => {
    const keyword = modalSearch.trim().toLowerCase();
    if (!keyword) return availableApplicationsForKind;
    return availableApplicationsForKind.filter((item) => {
      const slug = item.extension_slug
        ? `${item.extension_method ?? ''} /api/ex/${item.extension_slug}`.toLowerCase()
        : '';
      return (
        item.name.toLowerCase().includes(keyword) ||
        item.description.toLowerCase().includes(keyword) ||
        slug.includes(keyword)
      );
    });
  }, [availableApplicationsForKind, modalSearch]);

  const updateKindRule = (
    kind: SettingsRoleApplicationKind,
    updater: (current: RuleState) => RuleState
  ) => {
    setDraft((prev) => {
      const baseMap =
        prev && prev.roleCode === roleCode
          ? { ...prev.rulesByKind }
          : { ...serverRulesByKind };
      const current = baseMap[kind] ?? DEFAULT_RULE;
      baseMap[kind] = updater(current);
      return {
        roleCode,
        rulesByKind: baseMap
      };
    });
  };

  const replaceScopeMutation = useMutation({
    mutationFn: async () => {
      if (!csrfToken) throw new Error('missing csrf token');
      const rules: SettingsRoleApplicationScopeRule[] = kinds.map(({ kind }) => {
        const rule = getRuleForKind(kind);
        return {
          kind,
          mode: rule.mode,
          application_ids:
            rule.mode === 'unrestricted' ? [] : [...rule.application_ids]
        };
      });
      return replaceSettingsRoleApplicationScope(
        roleCode,
        { rules },
        csrfToken,
        locale
      );
    },
    onSuccess: async (saved) => {
      queryClient.setQueryData(
        settingsRoleApplicationScopeQueryKey(roleCode, locale),
        saved
      );
      setDraft(null);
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
          <Button size="small" onClick={() => void scopeQuery.refetch()}>
            {i18nText('settings', 'system_settings.retry')}
          </Button>
        }
      />
    );
  }

  const handleModeChange = (nextMode: SettingsRoleApplicationScopeMode) => {
    if (!canEdit || !activeKind) return;
    updateKindRule(activeKind, (current) => ({
      mode: nextMode,
      application_ids: current.application_ids
    }));
  };

  const handleRemoveApplication = (applicationId: string) => {
    if (!canEdit || !activeKind) return;
    updateKindRule(activeKind, (current) => ({
      ...current,
      application_ids: current.application_ids.filter(
        (id) => id !== applicationId
      )
    }));
  };

  const handleOpenAddModal = () => {
    if (!canEdit || !activeKind) return;
    setModalSearch('');
    setModalSelectedIds([]);
    setIsAddModalOpen(true);
  };

  const handleConfirmAddApplications = () => {
    if (!canEdit || !activeKind || modalSelectedIds.length === 0) return;
    updateKindRule(activeKind, (current) => {
      const merged = [...current.application_ids];
      for (const id of modalSelectedIds) {
        if (!merged.includes(id)) {
          merged.push(id);
        }
      }
      return {
        ...current,
        application_ids: merged
      };
    });
    setIsAddModalOpen(false);
    setModalSelectedIds([]);
    setModalSearch('');
  };

  const tableColumns: ColumnsType<SettingsRoleApplicationScopeItem> = [
    {
      title: i18nText('settings', 'auto.request_log_application'),
      dataIndex: 'name',
      key: 'name',
      render: (_value, record) => (
        <div className="role-application-scope__app-cell">
          <Typography.Text strong>{record.name}</Typography.Text>
          {record.description ? (
            <Typography.Text
              type="secondary"
              className="role-application-scope__desc"
            >
              {record.description}
            </Typography.Text>
          ) : null}
        </div>
      )
    },
    {
      title: i18nText('settings', 'application_allowlist.column_endpoint'),
      key: 'endpoint',
      width: 260,
      render: (_value, record) => renderApplicationEndpoint(record)
    },
    {
      title: i18nText('settings', 'application_allowlist.column_action'),
      key: 'action',
      width: 96,
      align: 'right',
      render: (_value, record) => (
        <Button
          type="link"
          danger
          size="small"
          disabled={!canEdit}
          onClick={() => handleRemoveApplication(record.id)}
        >
          {i18nText('settings', 'auto.extension_upload_remove')}
        </Button>
      )
    }
  ];

  const modalColumns: ColumnsType<SettingsRoleApplicationScopeItem> = [
    {
      title: i18nText('settings', 'auto.request_log_application'),
      dataIndex: 'name',
      key: 'name',
      render: (_value, record) => (
        <div className="role-application-scope__app-cell">
          <Typography.Text strong>{record.name}</Typography.Text>
          {record.description ? (
            <Typography.Text
              type="secondary"
              className="role-application-scope__desc"
            >
              {record.description}
            </Typography.Text>
          ) : null}
        </div>
      )
    },
    {
      title: i18nText('settings', 'application_allowlist.column_endpoint'),
      key: 'endpoint',
      width: 240,
      render: (_value, record) => renderApplicationEndpoint(record)
    }
  ];

  const modeHintKey =
    activeKindRule.mode === 'own_plus_allowlist'
      ? 'application_allowlist.own_plus_allowlist_hint'
      : 'application_allowlist.allowlist_hint';

  return (
    <div className="role-application-scope">
      <div className="role-application-scope__header">
        <div className="role-application-scope__heading">
          <Typography.Title level={5} style={{ margin: 0 }}>
            {i18nText('settings', 'application_allowlist.tab')}
          </Typography.Title>
          <Typography.Paragraph
            type="secondary"
            className="role-application-scope__summary"
          >
            {i18nText('settings', 'application_allowlist.description')}
          </Typography.Paragraph>
        </div>
        <div className="role-application-scope__controls">
          <Button
            type="primary"
            icon={<SaveOutlined />}
            loading={replaceScopeMutation.isPending}
            disabled={!canEdit || !isDirty}
            onClick={() => replaceScopeMutation.mutate()}
          >
            {i18nText('settings', 'application_allowlist.save')}
          </Button>
        </div>
      </div>

      <div className="role-application-scope__body">
        <div
          className="role-application-scope__kinds"
          role="tablist"
          aria-label={i18nText(
            'settings',
            'application_allowlist.kinds_aria_label'
          )}
        >
          {kinds.map((entry) => {
            const rule = getRuleForKind(entry.kind);
            const isSelected = entry.kind === activeKind;
            const isRestricted = rule.mode !== 'unrestricted';
            return (
              <button
                key={entry.kind}
                type="button"
                role="tab"
                aria-selected={isSelected}
                className={[
                  'role-application-scope__kind-item',
                  isSelected
                    ? 'role-application-scope__kind-item--active'
                    : ''
                ]
                  .filter(Boolean)
                  .join(' ')}
                onClick={() => setSelectedKind(entry.kind)}
              >
                <span className="role-application-scope__kind-label">
                  {entry.label}
                </span>
                <span
                  className={[
                    'role-application-scope__kind-status',
                    isRestricted
                      ? 'role-application-scope__kind-status--restricted'
                      : ''
                  ]
                    .filter(Boolean)
                    .join(' ')}
                >
                  {formatKindStatus(rule)}
                </span>
              </button>
            );
          })}
        </div>

        {activeKindEntry ? (
          <div className="role-application-scope__detail" role="tabpanel">
            <div className="role-application-scope__detail-header">
              <div className="role-application-scope__detail-title">
                <Typography.Text strong>{activeKindEntry.label}</Typography.Text>
                <Typography.Text type="secondary">
                  {i18nText('settings', 'application_allowlist.kind_total_count', {
                    count: activeKindApplications.length
                  })}
                </Typography.Text>
              </div>
              <Segmented<SettingsRoleApplicationScopeMode>
                aria-label={i18nText(
                  'settings',
                  'application_allowlist.mode_aria_label'
                )}
                disabled={!canEdit}
                value={activeKindRule.mode}
                onChange={handleModeChange}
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
                      'application_allowlist.mode_own_plus_allowlist'
                    ),
                    value: 'own_plus_allowlist'
                  },
                  {
                    label: i18nText(
                      'settings',
                      'application_allowlist.mode_allowlist'
                    ),
                    value: 'allowlist'
                  }
                ]}
              />
            </div>

            {activeKindRule.mode === 'unrestricted' ? (
              <Typography.Paragraph
                type="secondary"
                className="role-application-scope__hint"
              >
                {i18nText('settings', 'application_allowlist.unrestricted_hint')}
              </Typography.Paragraph>
            ) : (
              <>
                <div className="role-application-scope__toolbar">
                  <Typography.Paragraph
                    type="secondary"
                    className="role-application-scope__hint"
                  >
                    {i18nText('settings', modeHintKey)}
                  </Typography.Paragraph>
                  <Button
                    icon={<PlusOutlined />}
                    disabled={!canEdit}
                    onClick={handleOpenAddModal}
                  >
                    {i18nText(
                      'settings',
                      'application_allowlist.add_applications'
                    )}
                  </Button>
                </div>

                <Table<SettingsRoleApplicationScopeItem>
                  rowKey="id"
                  size="middle"
                  pagination={false}
                  columns={tableColumns}
                  dataSource={selectedApplications}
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
              </>
            )}
          </div>
        ) : null}
      </div>

      <Modal
        open={isAddModalOpen}
        width={680}
        destroyOnHidden
        title={i18nText('settings', 'application_allowlist.modal_title', {
          kind: activeKindEntry?.label ?? ''
        })}
        okText={i18nText('settings', 'application_allowlist.modal_confirm', {
          count: modalSelectedIds.length
        })}
        cancelText={i18nText('settings', 'auto.cancel')}
        okButtonProps={{ disabled: modalSelectedIds.length === 0 }}
        onOk={handleConfirmAddApplications}
        onCancel={() => {
          setIsAddModalOpen(false);
          setModalSelectedIds([]);
          setModalSearch('');
        }}
      >
        <div className="role-application-scope__modal-body">
          <Input.Search
            allowClear
            value={modalSearch}
            onChange={(event) => setModalSearch(event.target.value)}
            placeholder={i18nText(
              'settings',
              'application_allowlist.modal_search_placeholder'
            )}
          />
          <Table<SettingsRoleApplicationScopeItem>
            rowKey="id"
            size="small"
            pagination={false}
            scroll={{ y: 320 }}
            columns={modalColumns}
            dataSource={filteredModalApplications}
            rowSelection={{
              type: 'checkbox',
              selectedRowKeys: modalSelectedIds,
              onChange: (keys) =>
                setModalSelectedIds(keys.map((key) => String(key)))
            }}
            onRow={(record) => ({
              onClick: () => {
                setModalSelectedIds((prev) =>
                  prev.includes(record.id)
                    ? prev.filter((id) => id !== record.id)
                    : [...prev, record.id]
                );
              }
            })}
            locale={{
              emptyText: (
                <Empty
                  image={Empty.PRESENTED_IMAGE_SIMPLE}
                  description={i18nText(
                    'settings',
                    modalSearch.trim()
                      ? 'application_allowlist.modal_empty_search'
                      : 'application_allowlist.modal_empty_available'
                  )}
                />
              )
            }}
          />
        </div>
      </Modal>
    </div>
  );
}
