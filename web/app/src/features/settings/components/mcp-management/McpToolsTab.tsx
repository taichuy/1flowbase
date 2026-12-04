import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useQueryClient } from '@tanstack/react-query';
import { useMcpToolEditor } from './McpToolsTab/use-mcp-tool-editor';
import { useMcpToolsCatalog } from './McpToolsTab/use-mcp-tools-catalog';
import UploadOutlined from '@ant-design/icons/es/icons/UploadOutlined';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import { Alert, Button, Flex } from 'antd';
import type { ConsoleMcpToolSummary } from '@1flowbase/api-client';
import {
  settingsMcpInterfaceCapabilitiesQueryKey,
  settingsMcpToolsQueryKey
} from '../../api/mcp-management';
import {
  DataTable,
  DataTableColumnSettings
} from '../../../../shared/ui/data-table/DataTable';
import { useUserPreferenceDataTableConfiguration } from '../../../../shared/ui/data-table/user-preference-data-table';
import { DataTableLayout } from '../../../../shared/ui/data-table/DataTableLayout';
import { i18nText } from '../../../../shared/i18n/text';
import { MCP_TOOLS_PAGE_SIZE } from './McpToolsTab/route-state';
import { McpToolFilters } from './McpToolsTab/catalog/McpToolFilters';
import { useMcpToolColumns } from './McpToolsTab/catalog/use-mcp-tool-columns';
import { McpToolEditorModal } from './McpToolsTab/editor/McpToolEditorModal';

export function McpToolsTab(_props: { canManage?: boolean } = {}) {
  const can = useConsoleOperationAccess();
  const queryClient = useQueryClient();
  const editor = useMcpToolEditor();
  const { exportingCatalog, openCreateTool, openEditTool } = editor;
  const catalog = useMcpToolsCatalog(editor);
  const {
    routeState,
    updateRouteState,
    handleExportCatalog,
    visibleTools,
    totalTools,
    isLoading,
    isError
  } = catalog;
  const tableColumns = useMcpToolColumns({ can, openEditTool, ...catalog });
  const configuration =
    useUserPreferenceDataTableConfiguration<ConsoleMcpToolSummary>({
      preferenceKey: 'settings.mcp-management.tools.v3',
      columns: tableColumns
    });

  if (isError) {
    return (
      <Alert
        type="error"
        title={i18nText('settings', 'auto.mcp_load_failed')}
      />
    );
  }

  return (
    <>
      <DataTableLayout filters={<McpToolFilters {...catalog} />}>
        <DataTable
          columns={tableColumns}
          configuration={configuration}
          dataSource={visibleTools}
          loading={isLoading}
          page={routeState.page}
          pageSize={MCP_TOOLS_PAGE_SIZE}
          total={totalTools}
          rowKey="id"
          toolbar={
            <Flex justify="flex-end" gap={8} wrap>
              <Button
                type="primary"
                icon={<PlusOutlined />}
                disabled={!can('mcp.tools.create')}
                onClick={openCreateTool}
              >
                {i18nText('settings', 'auto.new')}
              </Button>
              <Button
                icon={<UploadOutlined />}
                onClick={handleExportCatalog}
                loading={exportingCatalog}
              >
                {i18nText('settings', 'auto.export')}
              </Button>
              <Button
                onClick={() =>
                  Promise.all([
                    queryClient.invalidateQueries({
                      queryKey: settingsMcpToolsQueryKey
                    }),
                    queryClient.invalidateQueries({
                      queryKey: settingsMcpInterfaceCapabilitiesQueryKey
                    })
                  ])
                }
              >
                {i18nText('settings', 'auto.refresh')}
              </Button>
              <DataTableColumnSettings
                columns={tableColumns}
                configuration={configuration}
              />
            </Flex>
          }
          onPageChange={(page) => updateRouteState({ ...routeState, page })}
        />
      </DataTableLayout>
      <McpToolEditorModal
        editor={editor}
        canWrite={() =>
          can(editor.editingToolId ? 'mcp.tools.update' : 'mcp.tools.create')
        }
      />
    </>
  );
}
