import { mcpRiskOptions, mcpStatusOptions } from '../../i18n/enum-labels';
import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../../../shared/i18n/text';
import { Input, Select } from 'antd';
import {
  DataTableFilterField,
  DataTableFilterForm
} from '../../../../../../shared/ui/data-table/DataTableLayout';
import { useMcpInterfaceOptions } from '../use-mcp-interface-options';
import type { McpToolsRouteState } from '../route-state';
import type { useMcpToolsCatalog } from '../use-mcp-tools-catalog';

export function McpToolFilters({
  filterDraft,
  setFilterDraft,
  resetFilters,
  applyFilters
}: Pick<
  ReturnType<typeof useMcpToolsCatalog>,
  'filterDraft' | 'setFilterDraft' | 'resetFilters' | 'applyFilters'
>) {
  const { t } = useTranslation('settingsMcpManagement');
  const filterInterfaceOptions = useMcpInterfaceOptions({
    selectedInterfaceId: filterDraft.interface_id
  });
  return (
    <DataTableFilterForm
      ariaLabel={i18nText('settingsMcpManagement', 'auto.tool_filters')}
      collapseLabel={i18nText('settingsMcpManagement', 'auto.collapse_filters')}
      expandLabel={i18nText('settingsMcpManagement', 'auto.expand_filters')}
      expandedFields={
        <>
          <DataTableFilterField label={t('auto.risk_level')}>
            <Select<McpToolsRouteState['risk_level']>
              allowClear
              aria-label={t('auto.risk_level')}
              placeholder={t('auto.risk_level')}
              value={filterDraft.risk_level}
              options={mcpRiskOptions(t)}
              onChange={(risk_level) =>
                setFilterDraft((current) => ({
                  ...current,
                  risk_level
                }))
              }
            />
          </DataTableFilterField>
          <DataTableFilterField label={t('auto.des_id_required')}>
            <Select<'true' | 'false'>
              allowClear
              placeholder={t('auto.des_id_required')}
              value={
                filterDraft.des_id_required === undefined
                  ? undefined
                  : (String(filterDraft.des_id_required) as 'true' | 'false')
              }
              options={[
                { label: i18nText('settings', 'auto.yes'), value: 'true' },
                { label: i18nText('settings', 'auto.no'), value: 'false' }
              ]}
              onChange={(value) =>
                setFilterDraft((current) => ({
                  ...current,
                  des_id_required:
                    value === undefined ? undefined : value === 'true'
                }))
              }
            />
          </DataTableFilterField>
          <DataTableFilterField label={i18nText('settings', 'auto.status')}>
            <Select<McpToolsRouteState['status']>
              allowClear
              aria-label={i18nText('settings', 'auto.status')}
              placeholder={i18nText('settings', 'auto.status')}
              value={filterDraft.status}
              options={mcpStatusOptions(t)}
              onChange={(status) =>
                setFilterDraft((current) => ({ ...current, status }))
              }
            />
          </DataTableFilterField>
        </>
      }
      resetLabel={i18nText('settings', 'auto.reset')}
      submitLabel={i18nText('settingsMcpManagement', 'auto.apply_filters')}
      onReset={resetFilters}
      onSubmit={applyFilters}
    >
      <DataTableFilterField
        label={i18nText('settingsMcpManagement', 'auto.tool_keyword')}
      >
        <Input
          allowClear
          placeholder={i18nText(
            'settingsMcpManagement',
            'auto.tool_keyword_placeholder'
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
        label={i18nText('settingsMcpManagement', 'auto.tool_type')}
      >
        <Select<McpToolsRouteState['execution_target_kind']>
          allowClear
          aria-label={i18nText('settingsMcpManagement', 'auto.tool_type')}
          placeholder={i18nText('settingsMcpManagement', 'auto.tool_type')}
          value={filterDraft.execution_target_kind}
          options={[
            {
              label: i18nText(
                'settingsMcpManagement',
                'auto.tool_type_interface_wrapper'
              ),
              value: 'interface_wrapper'
            },
            {
              label: i18nText(
                'settingsMcpManagement',
                'auto.tool_type_mcp_proxy'
              ),
              value: 'mcp_proxy'
            }
          ]}
          onChange={(execution_target_kind) =>
            setFilterDraft((current) => ({
              ...current,
              execution_target_kind
            }))
          }
        />
      </DataTableFilterField>
      <DataTableFilterField label={t('auto.operation')}>
        <Select<string>
          allowClear
          showSearch
          filterOption={false}
          loading={filterInterfaceOptions.loading}
          placeholder={t('auto.operation')}
          value={filterDraft.interface_id}
          options={filterInterfaceOptions.options}
          onOpenChange={filterInterfaceOptions.onOpenChange}
          onSearch={filterInterfaceOptions.onSearch}
          onPopupScroll={filterInterfaceOptions.onPopupScroll}
          onChange={(interface_id) =>
            setFilterDraft((current) => ({
              ...current,
              interface_id
            }))
          }
        />
      </DataTableFilterField>
    </DataTableFilterForm>
  );
}
