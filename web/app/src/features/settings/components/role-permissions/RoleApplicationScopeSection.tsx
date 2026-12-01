import { useMemo, useState, type Key } from 'react';

import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient
} from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import {
  Alert,
  App,
  Button,
  Empty,
  Input,
  Segmented,
  Select,
  Table,
  Tree,
  Typography
} from 'antd';
import type { ColumnsType } from 'antd/es/table';
import type { DataNode } from 'antd/es/tree';
import { SaveOutlined } from '@ant-design/icons';

import {
  FALLBACK_APP_LOCALE,
  toAppLocale
} from '../../../../shared/i18n/locales';
import { i18nText } from '../../../../shared/i18n/text';
import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { useAuthStore } from '../../../../state/auth-store';
import {
  fetchSettingsRoleApplicationScope,
  fetchSettingsRoleApplicationScopeApplications,
  replaceSettingsRoleApplicationScope,
  settingsRoleApplicationScopeApplicationsQueryKey,
  settingsRoleApplicationScopeQueryKey,
  type SettingsRoleApplicationKind,
  type SettingsRoleApplicationScopeItem,
  type SettingsRoleApplicationScopeKindNode,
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

interface LeafEntry {
  kind: SettingsRoleApplicationKind;
  key: string;
  label: string;
  parentLabel: string | null;
}

interface TreeMetaNode extends DataNode {
  key: string;
  node: SettingsRoleApplicationScopeKindNode;
  children?: TreeMetaNode[];
}

type ListFilterMode = 'all' | 'selected';

const DEFAULT_RULE: RuleState = {
  mode: 'unrestricted',
  application_ids: []
};

const PAGE_SIZE_OPTIONS = [10, 20, 50] as const;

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

function collectLeafEntries(
  nodes: SettingsRoleApplicationScopeKindNode[],
  parentLabel: string | null = null
): LeafEntry[] {
  const result: LeafEntry[] = [];
  for (const node of nodes) {
    if (node.kind) {
      result.push({
        kind: node.kind,
        key: node.key,
        label: node.label,
        parentLabel
      });
    }
    if (node.children.length > 0) {
      result.push(...collectLeafEntries(node.children, node.label));
    }
  }
  return result;
}

function collectGroupKeys(
  nodes: SettingsRoleApplicationScopeKindNode[]
): string[] {
  const keys: string[] = [];
  for (const node of nodes) {
    if (node.children.length > 0) {
      keys.push(node.key);
      keys.push(...collectGroupKeys(node.children));
    }
  }
  return keys;
}

function collectDescendantKinds(
  node: SettingsRoleApplicationScopeKindNode
): SettingsRoleApplicationKind[] {
  const kinds: SettingsRoleApplicationKind[] = [];
  if (node.kind) {
    kinds.push(node.kind);
  }
  for (const child of node.children) {
    kinds.push(...collectDescendantKinds(child));
  }
  return kinds;
}

function toTreeData(
  nodes: SettingsRoleApplicationScopeKindNode[]
): TreeMetaNode[] {
  return nodes.map((node) => ({
    key: node.key,
    node,
    selectable: Boolean(node.kind),
    children: node.children.length > 0 ? toTreeData(node.children) : undefined
  }));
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

function formatUpdatedAt(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const yyyy = date.getFullYear();
  const mm = String(date.getMonth() + 1).padStart(2, '0');
  const dd = String(date.getDate()).padStart(2, '0');
  const hh = String(date.getHours()).padStart(2, '0');
  const min = String(date.getMinutes()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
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
  const [collapsedGroupKeys, setCollapsedGroupKeys] = useState<string[]>([]);
  const [searchInput, setSearchInput] = useState('');
  const [appliedQuery, setAppliedQuery] = useState('');
  const [filterMode, setFilterMode] = useState<ListFilterMode>('all');
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState<number>(10);

  const scopeQuery = useQuery({
    queryKey: settingsRoleApplicationScopeQueryKey(roleCode, locale),
    queryFn: () => fetchSettingsRoleApplicationScope(roleCode, locale)
  });

  const serverScope = scopeQuery.data;
  const kindTree = useMemo(
    () => serverScope?.kind_tree ?? [],
    [serverScope?.kind_tree]
  );

  const leafEntries = useMemo(() => collectLeafEntries(kindTree), [kindTree]);
  const allGroupKeys = useMemo(() => collectGroupKeys(kindTree), [kindTree]);
  const treeData = useMemo(() => toTreeData(kindTree), [kindTree]);

  const expandedKeys = useMemo(
    () => allGroupKeys.filter((key) => !collapsedGroupKeys.includes(key)),
    [allGroupKeys, collapsedGroupKeys]
  );

  const activeLeaf = useMemo(() => {
    if (leafEntries.length === 0) return null;
    if (selectedKind) {
      const matched = leafEntries.find((entry) => entry.kind === selectedKind);
      if (matched) return matched;
    }
    return leafEntries[0];
  }, [leafEntries, selectedKind]);
  const activeKind = activeLeaf?.kind ?? null;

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
    return leafEntries.some(({ kind }) => {
      const serverRule = serverRulesByKind[kind] ?? DEFAULT_RULE;
      const draftRule = activeDraft.rulesByKind[kind] ?? DEFAULT_RULE;
      if (draftRule.mode !== serverRule.mode) return true;
      if (draftRule.mode === 'unrestricted') return false;
      return !sameIdSet(draftRule.application_ids, serverRule.application_ids);
    });
  }, [activeDraft, leafEntries, serverRulesByKind, serverScope]);

  const activeKindRule = activeKind ? getRuleForKind(activeKind) : DEFAULT_RULE;
  const isRestrictedMode = activeKindRule.mode !== 'unrestricted';

  const applicationsQueryParams = useMemo(
    () =>
      activeKind
        ? {
            kind: activeKind,
            q: appliedQuery.trim() || undefined,
            selected_only: filterMode === 'selected',
            page,
            page_size: pageSize
          }
        : null,
    [activeKind, appliedQuery, filterMode, page, pageSize]
  );

  const applicationsQuery = useQuery({
    queryKey: applicationsQueryParams
      ? settingsRoleApplicationScopeApplicationsQueryKey(
          roleCode,
          applicationsQueryParams
        )
      : ['settings', 'roles', roleCode, 'application-scope', 'applications', 'idle'],
    queryFn: () => {
      if (!applicationsQueryParams) {
        throw new Error('missing active kind');
      }
      return fetchSettingsRoleApplicationScopeApplications(
        roleCode,
        applicationsQueryParams
      );
    },
    enabled: Boolean(serverScope && applicationsQueryParams && isRestrictedMode),
    placeholderData: keepPreviousData
  });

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
      const rules: SettingsRoleApplicationScopeRule[] = leafEntries.map(
        ({ kind }) => {
          const rule = getRuleForKind(kind);
          return {
            kind,
            mode: rule.mode,
            application_ids:
              rule.mode === 'unrestricted' ? [] : [...rule.application_ids]
          };
        }
      );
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
      await queryClient.invalidateQueries({
        queryKey: [
          'settings',
          'roles',
          roleCode,
          'application-scope',
          'applications'
        ]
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
          <Button size="small" onClick={() => void scopeQuery.refetch()}>
            {i18nText('settings', 'system_settings.retry')}
          </Button>
        }
      />
    );
  }

  const handleSelectLeaf = (kind: SettingsRoleApplicationKind) => {
    if (kind === activeKind) return;
    setSelectedKind(kind);
    setPage(1);
    setSearchInput('');
    setAppliedQuery('');
    setFilterMode('all');
  };

  const handleToggleGroup = (groupKey: string) => {
    setCollapsedGroupKeys((prev) =>
      prev.includes(groupKey)
        ? prev.filter((item) => item !== groupKey)
        : [...prev, groupKey]
    );
  };

  const handleTreeExpand = (nextExpandedKeys: Key[]) => {
    const expandedSet = new Set(nextExpandedKeys.map(String));
    setCollapsedGroupKeys(
      allGroupKeys.filter((groupKey) => !expandedSet.has(groupKey))
    );
  };

  const handleModeChange = (nextMode: SettingsRoleApplicationScopeMode) => {
    if (!canEdit || !activeKind) return;
    updateKindRule(activeKind, (current) => ({
      mode: nextMode,
      application_ids: current.application_ids
    }));
    setPage(1);
  };

  const handleToggleApplications = (ids: string[], selected: boolean) => {
    if (!canEdit || !activeKind || ids.length === 0) return;
    updateKindRule(activeKind, (current) => {
      const nextSet = new Set(current.application_ids);
      for (const id of ids) {
        if (selected) {
          nextSet.add(id);
        } else {
          nextSet.delete(id);
        }
      }
      return {
        ...current,
        application_ids: Array.from(nextSet)
      };
    });
  };

  const handleSearchSubmit = (value: string) => {
    setSearchInput(value);
    setAppliedQuery(value.trim());
    setPage(1);
  };

  const handleFilterModeChange = (nextMode: ListFilterMode) => {
    setFilterMode(nextMode);
    setPage(1);
  };

  const handlePageSizeChange = (nextSize: number) => {
    setPageSize(nextSize);
    setPage(1);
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
      width: 240,
      render: (_value, record) => renderApplicationEndpoint(record)
    },
    {
      title: i18nText('settings', 'application_allowlist.column_updated_at'),
      dataIndex: 'updated_at',
      key: 'updated_at',
      width: 152,
      render: (value: string) => (
        <Typography.Text
          type="secondary"
          className="role-application-scope__time"
        >
          {formatUpdatedAt(value)}
        </Typography.Text>
      )
    }
  ];

  const modeHintKey =
    activeKindRule.mode === 'own_plus_allowlist'
      ? 'application_allowlist.own_plus_allowlist_hint'
      : 'application_allowlist.allowlist_hint';

  const pageItems = applicationsQuery.data?.items ?? [];
  const hasMore = applicationsQuery.data?.has_more ?? false;
  const emptyTableDescription = appliedQuery.trim()
    ? i18nText('settings', 'application_allowlist.empty_search')
    : filterMode === 'selected'
      ? i18nText('settings', 'application_allowlist.empty_selected_only')
      : i18nText('settings', 'application_allowlist.empty_applications');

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
          aria-label={i18nText(
            'settings',
            'application_allowlist.kinds_aria_label'
          )}
        >
          <Tree<TreeMetaNode>
            blockNode
            showIcon={false}
            treeData={treeData}
            expandedKeys={expandedKeys}
            selectedKeys={activeLeaf ? [activeLeaf.key] : []}
            onExpand={handleTreeExpand}
            onSelect={(_keys, info) => {
              const target = info.node.node;
              if (target.kind) {
                handleSelectLeaf(target.kind);
              } else {
                handleToggleGroup(target.key);
              }
            }}
            titleRender={(treeNode) => {
              const { node } = treeNode;
              if (!node.kind) {
                const restrictedCount = collectDescendantKinds(node).filter(
                  (childKind) => getRuleForKind(childKind).mode !== 'unrestricted'
                ).length;
                return (
                  <div
                    className="role-application-scope__tree-row role-application-scope__tree-row--group"
                    onClick={() => handleToggleGroup(node.key)}
                  >
                    <span className="role-application-scope__kind-label">
                      {node.label}
                    </span>
                    {restrictedCount > 0 ? (
                      <span className="role-application-scope__kind-status role-application-scope__kind-status--restricted">
                        {i18nText(
                          'settings',
                          'application_allowlist.group_restricted_summary',
                          { count: restrictedCount }
                        )}
                      </span>
                    ) : null}
                  </div>
                );
              }

              const rule = getRuleForKind(node.kind);
              const isRestricted = rule.mode !== 'unrestricted';
              return (
                <div className="role-application-scope__tree-row">
                  <span className="role-application-scope__kind-label">
                    {node.label}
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
                </div>
              );
            }}
          />
        </div>

        {activeLeaf ? (
          <div className="role-application-scope__detail">
            <div className="role-application-scope__detail-header">
              <div className="role-application-scope__detail-title">
                {activeLeaf.parentLabel ? (
                  <Typography.Text type="secondary">
                    {`${activeLeaf.parentLabel} /`}
                  </Typography.Text>
                ) : null}
                <Typography.Text strong>{activeLeaf.label}</Typography.Text>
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

            {!isRestrictedMode ? (
              <Typography.Paragraph
                type="secondary"
                className="role-application-scope__hint"
              >
                {i18nText('settings', 'application_allowlist.unrestricted_hint')}
              </Typography.Paragraph>
            ) : (
              <>
                <Typography.Paragraph
                  type="secondary"
                  className="role-application-scope__hint"
                >
                  {i18nText('settings', modeHintKey)}
                </Typography.Paragraph>

                <div className="role-application-scope__toolbar">
                  <Input.Search
                    allowClear
                    className="role-application-scope__search"
                    value={searchInput}
                    onChange={(event) => {
                      const nextValue = event.target.value;
                      setSearchInput(nextValue);
                      if (nextValue === '' && appliedQuery !== '') {
                        setAppliedQuery('');
                        setPage(1);
                      }
                    }}
                    onSearch={handleSearchSubmit}
                    placeholder={i18nText(
                      'settings',
                      'application_allowlist.search_placeholder'
                    )}
                  />
                  <div className="role-application-scope__toolbar-right">
                    <Typography.Text
                      type="secondary"
                      className="role-application-scope__selected-count"
                    >
                      {i18nText(
                        'settings',
                        'application_allowlist.selected_count',
                        { count: activeKindRule.application_ids.length }
                      )}
                    </Typography.Text>
                    <Segmented<ListFilterMode>
                      size="small"
                      aria-label={i18nText(
                        'settings',
                        'application_allowlist.filter_aria_label'
                      )}
                      value={filterMode}
                      onChange={handleFilterModeChange}
                      options={[
                        {
                          label: i18nText('settings', 'auto.api_key_status_all'),
                          value: 'all'
                        },
                        {
                          label: i18nText(
                            'settings',
                            'application_allowlist.filter_selected_only'
                          ),
                          value: 'selected'
                        }
                      ]}
                    />
                  </div>
                </div>

                {applicationsQuery.isError ? (
                  <Alert
                    type="error"
                    showIcon
                    title={i18nText(
                      'settings',
                      'application_allowlist.load_applications_failed'
                    )}
                    action={
                      <Button
                        size="small"
                        onClick={() => void applicationsQuery.refetch()}
                      >
                        {i18nText('settings', 'system_settings.retry')}
                      </Button>
                    }
                  />
                ) : (
                  <>
                    <Table<SettingsRoleApplicationScopeItem>
                      rowKey="id"
                      size="middle"
                      pagination={false}
                      loading={applicationsQuery.isFetching}
                      columns={tableColumns}
                      dataSource={pageItems}
                      rowSelection={{
                        type: 'checkbox',
                        preserveSelectedRowKeys: true,
                        selectedRowKeys: activeKindRule.application_ids,
                        getCheckboxProps: () => ({ disabled: !canEdit }),
                        onSelect: (record, selected) =>
                          handleToggleApplications([record.id], selected),
                        onSelectAll: (selected, _selectedRows, changeRows) =>
                          handleToggleApplications(
                            changeRows.map((row) => row.id),
                            selected
                          )
                      }}
                      locale={{
                        emptyText: (
                          <Empty
                            image={Empty.PRESENTED_IMAGE_SIMPLE}
                            description={emptyTableDescription}
                          />
                        )
                      }}
                    />

                    <div className="role-application-scope__pager">
                      <Typography.Text type="secondary">
                        {i18nText(
                          'settings',
                          'application_allowlist.page_indicator',
                          { page }
                        )}
                      </Typography.Text>
                      <div className="role-application-scope__pager-controls">
                        <Select<number>
                          size="small"
                          value={pageSize}
                          onChange={handlePageSizeChange}
                          options={PAGE_SIZE_OPTIONS.map((size) => ({
                            value: size,
                            label: i18nText(
                              'settings',
                              'application_allowlist.page_size_option',
                              { size }
                            )
                          }))}
                        />
                        <Button
                          size="small"
                          disabled={page <= 1 || applicationsQuery.isFetching}
                          onClick={() => setPage((prev) => Math.max(1, prev - 1))}
                        >
                          {i18nText('settings', 'auto.previous_page')}
                        </Button>
                        <Button
                          size="small"
                          disabled={!hasMore || applicationsQuery.isFetching}
                          onClick={() => setPage((prev) => prev + 1)}
                        >
                          {i18nText('settings', 'auto.next_page')}
                        </Button>
                      </div>
                    </div>
                  </>
                )}
              </>
            )}
          </div>
        ) : null}
      </div>
    </div>
  );
}
