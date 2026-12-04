import { mcpRiskLabel, mcpStatusLabel } from '../../i18n/enum-labels';
import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../../../shared/i18n/text';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import EditOutlined from '@ant-design/icons/es/icons/EditOutlined';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import { Button, Popconfirm, Space, Tag } from 'antd';
import { useMemo } from 'react';
import type { ConsoleMcpToolSummary } from '@1flowbase/api-client';
import type { DataTableColumn } from '../../../../../../shared/ui/data-table/DataTable';
import { riskColor, statusColor } from '../../mcp-management-utils';
import { toolSourceLabel, toolTypeLabel } from '../tool-editor-model';
import type { useMcpToolsCatalog } from '../use-mcp-tools-catalog';
import type { useConsoleOperationAccess } from '../../../../../../state/console-operation-access';

export function useMcpToolColumns({
  can,
  openEditTool,
  refreshMutation,
  deleteToolMutationRef,
  refreshMutationRef
}: Pick<
  ReturnType<typeof useMcpToolsCatalog>,
  'refreshMutation' | 'deleteToolMutationRef' | 'refreshMutationRef'
> & {
  can: ReturnType<typeof useConsoleOperationAccess>;
  openEditTool: (toolId: string) => void;
}) {
  const { t } = useTranslation('settingsMcpManagement');
  const columns = useMemo<Array<DataTableColumn<ConsoleMcpToolSummary>>>(
    () => [
      {
        key: 'name',
        title: i18nText('settings', 'auto.tool_name'),
        dataIndex: 'name',
        width: 220,
        ellipsis: true
      },
      {
        key: 'tool_id',
        title: t('auto.tool_id'),
        dataIndex: 'tool_id',
        width: 180,
        ellipsis: true
      },
      {
        key: 'operation',
        title: t('auto.operation'),
        dataIndex: 'operation',
        width: 240,
        ellipsis: true,
        render: (_, record) =>
          record.operation?.trim() ? record.operation : toolSourceLabel(record)
      },
      {
        key: 'execution_target_kind',
        title: i18nText('settingsMcpManagement', 'auto.tool_type'),
        width: 130,
        render: (_, record) => <Tag>{toolTypeLabel(record)}</Tag>
      },
      {
        key: 'execution_source',
        title: i18nText('settingsMcpManagement', 'auto.execution_source'),
        width: 260,
        ellipsis: true,
        render: (_, record) => toolSourceLabel(record)
      },
      {
        key: 'risk_level',
        title: t('auto.risk_level'),
        dataIndex: 'risk_level',
        width: 120,
        render: (value) => (
          <Tag color={riskColor(String(value))}>{mcpRiskLabel(String(value), t)}</Tag>
        )
      },
      {
        key: 'managed_by',
        title: i18nText('settingsMcpManagement', 'auto.bundle_source'),
        width: 240,
        render: (_, record) =>
          record.managed_by ? (
            <Tag color="blue">
              {record.managed_by.organization}/{record.managed_by.bundle_id}@
              {record.managed_by.bundle_version}
            </Tag>
          ) : (
            '-'
          )
      },
      {
        key: 'des_id',
        title: t('auto.des_id'),
        dataIndex: 'des_id',
        width: 140
      },
      {
        key: 'status',
        title: i18nText('settings', 'auto.status'),
        dataIndex: 'status',
        width: 120,
        render: (value) => (
          <Tag color={statusColor(String(value))}>{mcpStatusLabel(String(value), t)}</Tag>
        )
      }
    ],
    [t]
  );
  return useMemo<Array<DataTableColumn<ConsoleMcpToolSummary>>>(
    () => [
      ...columns,
      {
        key: 'actions',
        title: i18nText('settings', 'auto.operation'),
        width: 180,
        render: (_, record) => (
          <Space>
            <Button
              aria-label={i18nText(
                'settings',
                can('mcp.tools.update') ? 'auto.edit' : 'auto.view'
              )}
              icon={<EditOutlined />}
              size="small"
              onClick={() => openEditTool(record.tool_id)}
            />
            <Button
              icon={<ReloadOutlined />}
              size="small"
              disabled={!can('mcp.tools.description.refresh')}
              loading={refreshMutation.isPending}
              onClick={() => refreshMutationRef.current.mutate(record.tool_id)}
            />
            <Popconfirm
              title={i18nText('settings', 'auto.mcp_hard_delete_confirm')}
              disabled={!can('mcp.tools.delete')}
              onConfirm={() =>
                deleteToolMutationRef.current.mutate(record.tool_id)
              }
            >
              <Button
                danger
                icon={<DeleteOutlined />}
                size="small"
                disabled={!can('mcp.tools.delete')}
              />
            </Popconfirm>
          </Space>
        )
      }
    ],
    [
      can,
      columns,
      deleteToolMutationRef,
      openEditTool,
      refreshMutation.isPending,
      refreshMutationRef
    ]
  );
}
