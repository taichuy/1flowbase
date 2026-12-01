import { Button, Select, Switch, Table, Typography } from 'antd';
import type { SettingsConsolePolicyCatalog } from '../../api/identity-access/permissions';
import type { SettingsRole } from '../../api/identity-access/roles';
import { i18nText } from '../../../../shared/i18n/text';
import { PolicyDragHandle, SortablePolicyRow, SortablePolicyTable } from './SortablePolicyTable';
import { isConsoleSettingsCatalogGroup, replaceConsolePolicyGroup, type ConsolePolicyCatalogGroup, type ConsolePolicyGroup } from './console-policy-draft';

type ConsolePolicyCatalogTableContext = {
  catalogGroups: SettingsConsolePolicyCatalog['groups'];
  groupStrategyOptions: SettingsConsolePolicyCatalog['group_strategy_options'];
  policyGroupForCatalogGroup: (group: ConsolePolicyCatalogGroup) => ConsolePolicyGroup;
  canManageRoles: boolean;
  selectedRole: SettingsRole | null | undefined;
  replaceConsolePolicyMutation: { isPending: boolean };
  consolePolicyGroups: ConsolePolicyGroup[];
  saveConsolePolicyGroups: (groups: ConsolePolicyGroup[]) => void;
  openConsolePolicyDetail: (group: ConsolePolicyCatalogGroup, forceCustom?: boolean) => void;
  consoleSettingsOrder: { canReorder: boolean; isPending: boolean; reorder: (oldIndex: number, newIndex: number) => void };
};

export function renderConsolePolicyCatalogTable(
  kind: ConsolePolicyCatalogGroup['kind'],
  {
    catalogGroups, groupStrategyOptions, policyGroupForCatalogGroup,
    canManageRoles, selectedRole, replaceConsolePolicyMutation,
    consolePolicyGroups, saveConsolePolicyGroups, openConsolePolicyDetail,
    consoleSettingsOrder
  }: ConsolePolicyCatalogTableContext
) {
  const policyTableRows = (kind: ConsolePolicyCatalogGroup['kind']) =>
    catalogGroups
      .filter((catalogGroup) => kind === 'settings_feature'
        ? isConsoleSettingsCatalogGroup(catalogGroup)
        : catalogGroup.kind === kind)
      .map((catalogGroup, displayKey) => ({
        display_key: displayKey,
        catalogGroup,
        policyGroup: policyGroupForCatalogGroup(catalogGroup)
      }));


  const rows = policyTableRows(kind);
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
          dataIndex: ['catalogGroup', 'description'],
          className: 'role-permission-catalog__description',
          render: (description?: string) => (
            <Typography.Text type="secondary">{description}</Typography.Text>
          )
        },
        {
          title: i18nText('settings', 'auto.enabled'),
          key: 'authorization-enabled',
          width: 64,
          render: (
            _: unknown,
            row: ReturnType<typeof policyTableRows>[number]
          ) => (
            <Switch
              aria-label={`${row.catalogGroup.label} ${i18nText('settings', 'auto.enabled')}`}
              checked={row.policyGroup.enabled}
              disabled={
                !canManageRoles ||
                !selectedRole?.is_editable ||
                replaceConsolePolicyMutation.isPending
              }
              onChange={(enabled) =>
                saveConsolePolicyGroups(
                  replaceConsolePolicyGroup(consolePolicyGroups, {
                    ...row.policyGroup,
                    enabled
                  })
                )
              }
            />
          )
        },
        {
          title: i18nText('settings', 'auto.authorization_policy'),
          key: 'authorization-policy',
          width: 'min(152px, 24cqi)',
          render: (
            _: unknown,
            row: ReturnType<typeof policyTableRows>[number]
          ) => (
            <Select
              aria-label={`${row.catalogGroup.label} ${i18nText(
                'settings',
                'auto.authorization_policy'
              )}`}
              value={row.policyGroup.strategy}
              disabled={
                !canManageRoles ||
                !selectedRole?.is_editable ||
                replaceConsolePolicyMutation.isPending
              }
              options={groupStrategyOptions.map((option) => ({
                value: option.value,
                label: option.label,
                title: option.label
              }))}
              style={{ width: '100%' }}
              onChange={(strategy: ConsolePolicyGroup['strategy']) => {
                if (strategy === 'custom') {
                  openConsolePolicyDetail(row.catalogGroup, true);
                  return;
                }

                saveConsolePolicyGroups(
                  replaceConsolePolicyGroup(consolePolicyGroups, {
                    ...row.policyGroup,
                    strategy
                  })
                );
              }}
            />
          )
        },
        {
          title: i18nText('settings', 'auto.operation'),
          key: 'policy-detail',
          width: 'min(88px, 15cqi)',
          render: (
            _: unknown,
            row: ReturnType<typeof policyTableRows>[number]
          ) => {
            return (
              <Button
                type="link"
                className="role-permission-catalog__details"
                aria-label={i18nText(
                  'settings',
                  'auto.permission_policy_details',
                  { value1: row.catalogGroup.label }
                )}
                disabled={!selectedRole}
                onClick={() => openConsolePolicyDetail(row.catalogGroup)}
              >
                {i18nText(
                  'settings',
                  'auto.permission_policy_details_text'
                )}
              </Button>
            );
          }
        }
      ]}
    />
  );
  if (kind !== 'settings_feature') return table;
  const ids = rows.map((row) => String(row.display_key));
  return (
    <SortablePolicyTable
      itemIds={ids}
      disabled={!consoleSettingsOrder.canReorder || consoleSettingsOrder.isPending}
      onReorder={consoleSettingsOrder.reorder}
    >
      {table}
    </SortablePolicyTable>
  );
}
