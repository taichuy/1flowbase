import { useId, useMemo, useState, type Key } from 'react';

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
  Modal,
  Tag,
  Segmented,
  Switch,
  Table,
  Tree,
  Typography
} from 'antd';
import type { ColumnsType } from 'antd/es/table';
import type { DataNode } from 'antd/es/tree';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import SaveOutlined from '@ant-design/icons/es/icons/SaveOutlined';

import {
  FALLBACK_APP_LOCALE,
  toAppLocale
} from '../../../../shared/i18n/locales';
import { i18nText } from '../../../../shared/i18n/text';
import { CountFreePaginationBar } from '../../../../shared/ui/data-table/CountFreePaginationBar';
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

type RuleState = Omit<SettingsRoleApplicationScopeRule, 'kind'>;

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

type ScopeItem = SettingsRoleApplicationScopeItem;
type ItemsById = Record<string, ScopeItem>;

const DEFAULT_RULE: RuleState = {
  mode: 'unrestricted',
  include_shared: false,
  application_ids: []
};

const PAGE_SIZE_OPTIONS = [10, 20, 50];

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
      include_shared: rule.include_shared ?? false,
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
  if (rule.include_shared) {
    const count = rule.application_ids.length;
    return rule.mode === 'own_plus_allowlist'
      ? i18nText('settings', 'application_allowlist.kind_status_own_shared', {
          count
        })
      : i18nText('settings', 'application_allowlist.kind_status_shared', {
          count
        });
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

function applicationColumns(
  manualIds: Set<string>,
  source: 'picker' | 'manual' | 'combined'
): ColumnsType<ScopeItem> {
  return [
    {
      title: i18nText('settings', 'auto.request_log_application'),
      dataIndex: 'name',
      key: 'name',
      render: (_value, record) => (
        <div className="role-application-scope__app-cell">
          <div className="role-application-scope__app-name">
            <Typography.Text strong>{record.name}</Typography.Text>
            {source !== 'manual' && record.shared && (
              <Tag color="blue">
                {i18nText('settings', 'application_allowlist.shared_tag')}
              </Tag>
            )}
            {manualIds.has(record.id) && (
              <Tag>
                {source === 'picker'
                  ? i18nText('settings', 'application_allowlist.added_tag')
                  : i18nText('settings', 'application_allowlist.manual_tag')}
              </Tag>
            )}
          </div>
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
      responsive: ['md'],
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
}

function useApplicationListControls() {
  const [searchInput, setSearchInput] = useState('');
  const [appliedQuery, setAppliedQuery] = useState('');
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState<number>(10);

  function search(value: string) {
    setSearchInput(value);
    setAppliedQuery(value.trim());
    setPage(1);
  }
  function changePageSize(size: number) {
    setPageSize(size);
    setPage(1);
  }
  return {
    page,
    setPage,
    pageSize,
    changePageSize,
    searchInput,
    setSearchInput,
    appliedQuery,
    search
  };
}

type ListControls = ReturnType<typeof useApplicationListControls>;

function useApplicationList(
  roleCode: string,
  kind: SettingsRoleApplicationKind | null,
  selectedOnly: boolean,
  list: ListControls,
  enabled: boolean,
  includeShared = false
) {
  const params = kind && {
    kind,
    selected_only: selectedOnly,
    ...(includeShared && { include_shared: true }),
    q: list.appliedQuery || undefined,
    page: list.page,
    page_size: list.pageSize
  };
  return useQuery({
    queryKey: params
      ? settingsRoleApplicationScopeApplicationsQueryKey(roleCode, params)
      : [
          'settings',
          'roles',
          roleCode,
          'application-scope',
          'applications',
          'idle'
        ],
    queryFn: () => {
      if (!params) throw new Error('missing active kind');
      return fetchSettingsRoleApplicationScopeApplications(roleCode, params);
    },
    enabled: Boolean(enabled && params),
    placeholderData: selectedOnly ? undefined : keepPreviousData
  });
}

function ApplicationSearch({ list }: { list: ListControls }) {
  return (
    <Input.Search
      allowClear
      className="role-application-scope__search"
      value={list.searchInput}
      onChange={(event) => list.setSearchInput(event.target.value)}
      onSearch={list.search}
      placeholder={i18nText(
        'settings',
        'application_allowlist.search_placeholder'
      )}
    />
  );
}

function ApplicationPager({
  list,
  hasMore,
  loading
}: {
  list: ListControls;
  hasMore: boolean;
  loading: boolean;
}) {
  const { page, pageSize } = list;
  return (
    <CountFreePaginationBar
      page={page}
      pageSize={pageSize}
      pageSizeOptions={PAGE_SIZE_OPTIONS}
      loading={loading}
      hasPreviousPage={page > 1}
      hasNextPage={hasMore}
      onPreviousPage={() => list.setPage(page - 1)}
      onNextPage={() => list.setPage(page + 1)}
      onPageSizeChange={list.changePageSize}
    />
  );
}

function AddApplicationsModal({
  roleCode,
  kind,
  label,
  addedIds,
  onCancel,
  onAdd
}: {
  roleCode: string;
  kind: SettingsRoleApplicationKind;
  label: string;
  addedIds: Set<string>;
  onCancel: () => void;
  onAdd: (items: ItemsById) => void;
}) {
  const list = useApplicationListControls();
  const apps = useApplicationList(roleCode, kind, false, list, true);
  const [picked, setPicked] = useState<ItemsById>({});
  const pickedIds = Object.keys(picked);
  function toggle(rows: ScopeItem[], selected: boolean) {
    setPicked((prev) => {
      const next = { ...prev };
      for (const row of rows) {
        if (addedIds.has(row.id)) continue;
        if (selected) next[row.id] = row;
        else delete next[row.id];
      }
      return next;
    });
  }
  return (
    <Modal
      open
      destroyOnHidden
      width={780}
      title={i18nText('settings', 'application_allowlist.add_title', {
        kind: label
      })}
      okText={i18nText('settings', 'application_allowlist.add_confirm', {
        count: pickedIds.length
      })}
      okButtonProps={{ disabled: !pickedIds.length }}
      cancelText={i18nText('settings', 'auto.cancel')}
      onCancel={onCancel}
      onOk={() => onAdd(picked)}
    >
      <div className="role-application-scope__picker">
        <ApplicationSearch list={list} />
        {apps.isError ? (
          <Alert
            type="error"
            showIcon
            title={i18nText(
              'settings',
              'application_allowlist.load_applications_failed'
            )}
            action={
              <Button size="small" onClick={() => void apps.refetch()}>
                {i18nText('settings', 'system_settings.retry')}
              </Button>
            }
          />
        ) : (
          <Table<ScopeItem>
            rowKey="id"
            size="small"
            pagination={false}
            scroll={{ y: 340 }}
            loading={apps.isFetching}
            dataSource={apps.data?.items}
            columns={applicationColumns(addedIds, 'picker')}
            rowSelection={{
              type: 'checkbox',
              preserveSelectedRowKeys: true,
              selectedRowKeys: [...addedIds, ...pickedIds],
              getCheckboxProps: (record) => ({
                disabled: addedIds.has(record.id)
              }),
              onSelect: (record, selected) => toggle([record], selected),
              onSelectAll: (selected, _rows, changeRows) =>
                toggle(changeRows, selected)
            }}
          />
        )}
        <ApplicationPager
          list={list}
          loading={apps.isFetching}
          hasMore={Boolean(apps.data?.has_more)}
        />
      </div>
    </Modal>
  );
}

export function RoleApplicationScopeSection(
  props: RoleApplicationScopeSectionProps
) {
  return <RoleApplicationScopeEditor key={props.roleCode} {...props} />;
}

function RoleApplicationScopeEditor({
  roleCode,
  canEdit
}: RoleApplicationScopeSectionProps) {
  const sharingId = useId();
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
  const list = useApplicationListControls();
  const { page, appliedQuery } = list;
  const [isAddModalOpen, setAddModalOpen] = useState(false);
  const [addedItemsById, setAddedItemsById] = useState<ItemsById>({});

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
      if (draftRule.include_shared !== serverRule.include_shared) return true;
      return !sameIdSet(draftRule.application_ids, serverRule.application_ids);
    });
  }, [activeDraft, leafEntries, serverRulesByKind, serverScope]);

  const activeKindRule = activeKind ? getRuleForKind(activeKind) : DEFAULT_RULE;
  const isRestrictedMode = activeKindRule.mode !== 'unrestricted';

  const persistedRule = activeKind && serverRulesByKind[activeKind];
  const includeShared = isRestrictedMode && activeKindRule.include_shared;
  const savedIds = new Set(persistedRule?.application_ids);
  const loadSelected = isRestrictedMode && (includeShared || savedIds.size > 0);
  const applicationsQuery = useApplicationList(
    roleCode,
    activeKind,
    true,
    list,
    loadSelected,
    includeShared
  );
  const activeSelectedIdSet = new Set(activeKindRule.application_ids);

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
            include_shared: rule.mode !== 'unrestricted' && rule.include_shared,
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
      setAddedItemsById({});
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
    list.search('');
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
      ...current,
      mode: nextMode
    }));
    list.setPage(1);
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

  const tableColumns: ColumnsType<ScopeItem> = [
    ...applicationColumns(activeSelectedIdSet, includeShared ? 'combined' : 'manual'),
    {
      title: i18nText('settings', 'application_allowlist.column_action'),
      key: 'action',
      render: (_, record) =>
        activeSelectedIdSet.has(record.id) ? (
          <Button
            type="link"
            danger
            disabled={!canEdit}
            onClick={() => handleToggleApplications([record.id], false)}
          >
            {i18nText('settings', 'auto.extension_upload_remove')}
          </Button>
        ) : null
    }
  ];

  const modeHintKey =
    activeKindRule.mode === 'own_plus_allowlist'
      ? 'application_allowlist.own_plus_allowlist_hint'
      : 'application_allowlist.allowlist_hint';

  const serverItems = loadSelected ? (applicationsQuery.data?.items ?? []) : [];
  const serverPageIds = new Set(serverItems.map((item) => item.id));
  const needle = appliedQuery.toLowerCase();
  const localItems =
    page === 1
      ? Object.values(addedItemsById).filter(
          (item) =>
            item.kind === activeKind &&
            activeSelectedIdSet.has(item.id) &&
            // Saved and shared entries belong to the server, possibly on another page.
            !savedIds.has(item.id) &&
            !(includeShared && item.shared) &&
            !serverPageIds.has(item.id) &&
            (!needle ||
              [item.name, item.description, item.extension_slug].some((text) =>
                text?.toLowerCase().includes(needle)
              ))
        )
      : [];
  const pageItems = [
    ...localItems,
    ...serverItems.filter(
      (item) =>
        activeSelectedIdSet.has(item.id) || (includeShared && item.shared)
    )
  ];
  const hasMore = loadSelected && Boolean(applicationsQuery.data?.has_more);
  const emptyTableDescription = appliedQuery
    ? i18nText('settings', 'application_allowlist.empty_search')
    : i18nText('settings', 'application_allowlist.empty_selected');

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
        <div className="role-application-scope__kinds">
          <Tree<TreeMetaNode>
            aria-label={i18nText(
              'settings',
              'application_allowlist.kinds_aria_label'
            )}
            blockNode
            showIcon={false}
            treeData={treeData}
            expandedKeys={expandedKeys}
            selectedKeys={activeLeaf ? [activeLeaf.key] : []}
            onExpand={handleTreeExpand}
            onClick={(event, treeNode) => {
              if (
                !treeNode.node.kind &&
                event.target instanceof Element &&
                event.target.closest('.role-application-scope__tree-row--group')
              ) {
                handleToggleGroup(treeNode.node.key);
              }
            }}
            onSelect={(_keys, { node: { node } }) => {
              if (node.kind) handleSelectLeaf(node.kind);
            }}
            titleRender={(treeNode) => {
              const { node } = treeNode;
              if (!node.kind) {
                const restrictedCount = collectDescendantKinds(node).filter(
                  (childKind) =>
                    getRuleForKind(childKind).mode !== 'unrestricted'
                ).length;
                return (
                  <div className="role-application-scope__tree-row role-application-scope__tree-row--group">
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
                {i18nText(
                  'settings',
                  'application_allowlist.unrestricted_hint'
                )}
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
                  <ApplicationSearch list={list} />
                  <div className="role-application-scope__toolbar-right">
                    <label htmlFor={sharingId}>
                      {i18nText('settings', 'application_allowlist.include_shared')}
                    </label>
                    <Switch
                      id={sharingId}
                      checked={activeKindRule.include_shared}
                      disabled={!canEdit}
                      onChange={(checked) => {
                        if (!canEdit || !activeKind) return;
                        updateKindRule(activeKind, (current) => ({
                          ...current,
                          include_shared: checked
                        }));
                        list.setPage(1);
                      }}
                    />
                    <Button
                      icon={<PlusOutlined />}
                      disabled={!canEdit}
                      onClick={() => setAddModalOpen(true)}
                    >
                      {i18nText(
                        'settings',
                        'application_allowlist.add_applications'
                      )}
                    </Button>
                  </div>
                </div>

                {loadSelected && applicationsQuery.isError ? (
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
                      locale={{
                        emptyText: (
                          <Empty
                            image={Empty.PRESENTED_IMAGE_SIMPLE}
                            description={emptyTableDescription}
                          />
                        )
                      }}
                    />

                    {(page > 1 || hasMore) && (
                      <ApplicationPager
                        list={list}
                        hasMore={hasMore}
                        loading={applicationsQuery.isFetching}
                      />
                    )}
                  </>
                )}
                {isAddModalOpen && activeKind && canEdit && (
                  <AddApplicationsModal
                    roleCode={roleCode}
                    kind={activeKind}
                    label={activeLeaf.label}
                    addedIds={activeSelectedIdSet}
                    onCancel={() => setAddModalOpen(false)}
                    onAdd={(items) => {
                      handleToggleApplications(Object.keys(items), true);
                      setAddedItemsById((prev) => ({ ...prev, ...items }));
                      list.setPage(1);
                      setAddModalOpen(false);
                    }}
                  />
                )}
              </>
            )}
          </div>
        ) : null}
      </div>
    </div>
  );
}
