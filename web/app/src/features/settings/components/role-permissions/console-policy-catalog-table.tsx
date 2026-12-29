import { memo, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { Button, Select, Switch, Table, Typography } from 'antd';
import type { SettingsConsolePolicyCatalog } from '../../api/identity-access/permissions';
import type { SettingsRole } from '../../api/identity-access/roles';
import { i18nText } from '../../../../shared/i18n/text';
import {
  PolicyDragHandle,
  SortablePolicyRow,
  SortablePolicyTable
} from './SortablePolicyTable';
import {
  isConsoleSettingsCatalogGroup,
  replaceConsolePolicyGroup,
  type ConsolePolicyCatalogGroup,
  type ConsolePolicyGroup
} from './console-policy-draft';

type ConsolePolicyCatalogTableContext = {
  catalogGroups: SettingsConsolePolicyCatalog['groups'];
  groupStrategyOptions: SettingsConsolePolicyCatalog['group_strategy_options'];
  policyGroupForCatalogGroup: (
    group: ConsolePolicyCatalogGroup
  ) => ConsolePolicyGroup;
  canManageRoles: boolean;
  selectedRole: SettingsRole | null | undefined;
  replaceConsolePolicyMutation: { isPending: boolean };
  consolePolicyGroups: ConsolePolicyGroup[];
  saveConsolePolicyGroups: (groups: ConsolePolicyGroup[]) => void;
  openConsolePolicyDetail: (
    group: ConsolePolicyCatalogGroup,
    forceCustom?: boolean
  ) => void;
  consoleSettingsOrder: {
    canReorder: boolean;
    isPending: boolean;
    reorder: (oldIndex: number, newIndex: number) => void;
  };
};

export function PolicyTable({
  kind,
  context
}: {
  kind: ConsolePolicyCatalogGroup['kind'];
  context: ConsolePolicyCatalogTableContext;
}) {
  // A reused cell must dispatch against the latest committed role, not the
  // role whose render created its handler. Patch only the field being edited.
  const committed = useRef(context);
  useLayoutEffect(() => {
    committed.current = context;
  }, [context]);
  const loading = !context.selectedRole;
  // Never mount an expensive grid with made-up values before the first response.
  // Once mounted, keep it in place across selections.
  const [mounted, setMounted] = useState(!loading);
  if (!mounted) {
    if (loading)
      return <div>{i18nText('settings', 'auto.loading_permission_data')}</div>;
    setMounted(true);
  }
  return (
    <fieldset
      className="role-policy-grid"
      disabled={loading}
      inert={loading}
      aria-busy={loading}
    >
      <PolicyGrid
        kind={kind}
        committed={committed}
        loading={loading}
        catalogGroups={context.catalogGroups}
        options={context.groupStrategyOptions}
        policyGroupForCatalogGroup={context.policyGroupForCatalogGroup}
        disabled={
          !context.canManageRoles ||
          (context.selectedRole != null && !context.selectedRole.is_editable) ||
          context.replaceConsolePolicyMutation.isPending
        }
        reorderDisabled={
          !context.consoleSettingsOrder.canReorder ||
          context.consoleSettingsOrder.isPending
        }
      />
    </fieldset>
  );
}

type GridProps = Pick<
  ConsolePolicyCatalogTableContext,
  'catalogGroups' | 'policyGroupForCatalogGroup'
> & {
  kind: ConsolePolicyCatalogGroup['kind'];
  committed: RefObject<ConsolePolicyCatalogTableContext>;
  options: ConsolePolicyCatalogTableContext['groupStrategyOptions'];
  loading: boolean;
  disabled: boolean;
  reorderDisabled: boolean;
};

const PolicyGrid = memo(
  function PolicyGrid({
    kind,
    committed,
    catalogGroups,
    options,
    policyGroupForCatalogGroup,
    disabled,
    reorderDisabled
  }: GridProps) {
    function inspect(group: ConsolePolicyCatalogGroup, custom = false) {
      const state = committed.current;
      if (state.selectedRole) state.openConsolePolicyDetail(group, custom);
    }
    function patch(
      group: ConsolePolicyCatalogGroup,
      change: Partial<Pick<ConsolePolicyGroup, 'enabled' | 'strategy'>>
    ) {
      const state = committed.current;
      if (
        !state.canManageRoles ||
        !state.selectedRole?.is_editable ||
        state.replaceConsolePolicyMutation.isPending
      )
        return;
      state.saveConsolePolicyGroups(
        replaceConsolePolicyGroup(state.consolePolicyGroups, {
          ...state.policyGroupForCatalogGroup(group),
          ...change
        })
      );
    }
    const rows: {
      display_key: string;
      catalogGroup: ConsolePolicyCatalogGroup;
      policyGroup: ConsolePolicyGroup;
      disabled: boolean;
      options: typeof options;
    }[] = [];
    catalogGroups.forEach((catalogGroup) => {
      const matchesKind =
        kind === 'settings_feature'
          ? isConsoleSettingsCatalogGroup(catalogGroup)
          : catalogGroup.kind === kind;
      if (matchesKind) {
        rows.push({
          display_key: String(rows.length),
          disabled,
          options,
          catalogGroup,
          policyGroup: policyGroupForCatalogGroup(catalogGroup)
        });
      }
    });

    const table = (
      <Table
        rowKey="display_key"
        pagination={false}
        className="role-permission-catalog"
        tableLayout="fixed"
        size="middle"
        dataSource={rows}
        components={
          kind === 'settings_feature'
            ? { body: { row: SortablePolicyRow } }
            : undefined
        }
        columns={[
          {
            title: i18nText('settings', 'auto.name'),
            shouldCellUpdate: (a, b) => a.catalogGroup !== b.catalogGroup,
            dataIndex: ['catalogGroup', 'label'],
            width: '23%',
            render: (label: string) => (
              <div className="role-permission-catalog__name">
                {kind === 'settings_feature' ? <PolicyDragHandle /> : null}
                <Typography.Text strong>{label}</Typography.Text>
              </div>
            )
          },
          {
            title: i18nText('settings', 'auto.policy_description'),
            shouldCellUpdate: (a, b) => a.catalogGroup !== b.catalogGroup,
            dataIndex: ['catalogGroup', 'description'],
            className: 'role-permission-catalog__description',
            render: (description?: string) => (
              <Typography.Text type="secondary">{description}</Typography.Text>
            )
          },
          {
            title: i18nText('settings', 'auto.enabled'),
            key: 'authorization-enabled',
            shouldCellUpdate: (a, b) =>
              a.catalogGroup !== b.catalogGroup ||
              a.disabled !== b.disabled ||
              a.policyGroup.enabled !== b.policyGroup.enabled,
            width: 64,
            render: (_: unknown, row: (typeof rows)[number]) => (
              <Switch
                aria-label={`${row.catalogGroup.label} ${i18nText('settings', 'auto.enabled')}`}
                checked={row.policyGroup.enabled}
                disabled={row.disabled}
                onChange={(enabled) => patch(row.catalogGroup, { enabled })}
              />
            )
          },
          {
            title: i18nText('settings', 'auto.authorization_policy'),
            key: 'authorization-policy',
            shouldCellUpdate: (a, b) =>
              a.catalogGroup !== b.catalogGroup ||
              a.disabled !== b.disabled ||
              a.policyGroup.strategy !== b.policyGroup.strategy ||
              a.options !== b.options,
            width: 'min(152px, 24cqi)',
            render: (_: unknown, row: (typeof rows)[number]) => (
              <Select
                aria-label={`${row.catalogGroup.label} ${i18nText(
                  'settings',
                  'auto.authorization_policy'
                )}`}
                value={row.policyGroup.strategy}
                disabled={row.disabled}
                options={row.options}
                style={{ width: '100%' }}
                onChange={(strategy: ConsolePolicyGroup['strategy']) => {
                  if (strategy === 'custom') {
                    inspect(row.catalogGroup, true);
                    return;
                  }

                  patch(row.catalogGroup, { strategy });
                }}
              />
            )
          },
          {
            title: i18nText('settings', 'auto.operation'),
            key: 'policy-detail',
            shouldCellUpdate: (a, b) => a.catalogGroup !== b.catalogGroup,
            width: 'min(88px, 15cqi)',
            render: (_: unknown, row: (typeof rows)[number]) => {
              return (
                <Button
                  type="link"
                  className="role-permission-catalog__details"
                  aria-label={i18nText(
                    'settings',
                    'auto.permission_policy_details',
                    { value1: row.catalogGroup.label }
                  )}
                  onClick={() => inspect(row.catalogGroup)}
                >
                  {i18nText('settings', 'auto.permission_policy_details_text')}
                </Button>
              );
            }
          }
        ]}
      />
    );
    if (kind !== 'settings_feature') return table;
    const ids = rows.map((row) => row.display_key);
    return (
      <SortablePolicyTable
        itemIds={ids}
        disabled={reorderDisabled}
        onReorder={(from, to) =>
          committed.current.consoleSettingsOrder.reorder(from, to)
        }
      >
        {table}
      </SortablePolicyTable>
    );
  },
  (prev, next) => {
    if (
      prev.kind !== next.kind ||
      prev.catalogGroups !== next.catalogGroups ||
      prev.options !== next.options ||
      prev.disabled !== next.disabled ||
      prev.reorderDisabled !== next.reorderDisabled
    )
      return false;
    // While inert the role-specific cells are hidden. Avoid rendering a fictitious
    // all-disabled policy between the previous role and the new response.
    if (
      next.loading ||
      prev.policyGroupForCatalogGroup === next.policyGroupForCatalogGroup
    )
      return true;
    return next.catalogGroups.every((group) => {
      const a = prev.policyGroupForCatalogGroup(group);
      const b = next.policyGroupForCatalogGroup(group);
      return a.enabled === b.enabled && a.strategy === b.strategy;
    });
  }
);
