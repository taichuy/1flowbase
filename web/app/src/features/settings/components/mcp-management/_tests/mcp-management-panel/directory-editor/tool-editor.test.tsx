import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, test } from 'vitest';
import {
  setupDirectoryEditorFixture,
  click,
  change,
  mouseDown,
  renderPanel,
  renderPanelWithMountedTool,
  selectAntdOption,
  clickSegmentedOption,
  mcpManagementApi
} from './fixture';

describe('McpManagementPanel', () => {
  setupDirectoryEditorFixture();

  test('falls back to interface id when a stale tool response misses operation', async () => {
    await renderPanelWithMountedTool({ operation: '' });

    await click(screen.getByRole('tab', { name: 'Tool 配置' }));
    const toolsPanel = screen.getByRole('tabpanel', { name: 'Tool 配置' });

    expect(
      (await within(toolsPanel).findAllByText('create_app')).length
    ).toBeGreaterThan(0);
  });

  test('shows step navigation actions only when the adjacent step exists', async () => {
    await renderPanel();

    await click(screen.getByRole('tab', { name: 'Tool 配置' }));
    await click(screen.getByRole('button', { name: /新增/ }));

    const dialog = await screen.findByRole('dialog');

    expect(
      within(dialog).queryByRole('button', { name: /上一步/ })
    ).not.toBeInTheDocument();
    expect(
      within(dialog).getByRole('button', { name: /下一步/ })
    ).toBeInTheDocument();

    await click(within(dialog).getByRole('button', { name: /下一步/ }));
    expect(
      within(dialog).getByRole('button', { name: /上一步/ })
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole('button', { name: /下一步/ })
    ).toBeInTheDocument();
    expect(within(dialog).getByLabelText('接口操作')).toBeInTheDocument();

    await clickSegmentedOption(dialog, '调试');
    expect(
      within(dialog).getByRole('button', { name: /上一步/ })
    ).toBeInTheDocument();
    expect(
      within(dialog).queryByRole('button', { name: /下一步/ })
    ).not.toBeInTheDocument();
  }, 30000);

  test('places the status selector before description fields in the basic step', async () => {
    await renderPanel();

    await click(screen.getByRole('tab', { name: 'Tool 配置' }));
    await click(screen.getByRole('button', { name: /新增/ }));

    const dialog = await screen.findByRole('dialog');
    const desIdField = within(dialog).getByLabelText('说明 ID');
    const statusField = within(dialog).getByRole('combobox', {
      name: '状态'
    });
    const shortDescriptionField =
      within(dialog).getByLabelText('简短描述');
    const fullDescriptionField =
      within(dialog).getByLabelText('完整描述');

    expect(
      desIdField.compareDocumentPosition(statusField) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(
      statusField.compareDocumentPosition(shortDescriptionField) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(
      statusField.compareDocumentPosition(fullDescriptionField) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  test('AC-002 AC-009 AC-010 AC-011 AC-014 edits the local MCP proxy contract without HTTP mapping fields', async () => {
    mcpManagementApi.executeSettingsMcpProxyToolDebug.mockResolvedValue({
      local_arguments: { request: { query: 'status' } },
      remote_arguments: { query: { text: 'status' } },
      upstream_result: { structuredContent: { document: { title: 'Status' } } },
      mapped_result: { structuredContent: { result: { title: 'Status' } } }
    });
    await renderPanelWithMountedTool({ includeBinding: false, proxy: true });

    await click(screen.getByRole('tab', { name: 'Tool 配置' }));
    expect(
      screen.getByRole('columnheader', { name: 'Tool 类型' })
    ).toBeInTheDocument();
    const proxyRow = { name: /Search customer/ };
    expect(await screen.findByRole('row', proxyRow)).toBeVisible();
    const typeFilter = screen.getByRole('combobox', { name: 'Tool 类型' });
    await mouseDown(typeFilter);
    await selectAntdOption('接口封装');
    await click(screen.getByRole('button', { name: /查\s*询/ }));
    await waitFor(() => expect(mcpManagementApi.fetchSettingsMcpToolsPage).toHaveBeenLastCalledWith(
      expect.objectContaining({ execution_target_kind: 'interface_wrapper' })
    ));
    await waitFor(() => expect(screen.queryByRole('row', proxyRow)).not.toBeInTheDocument());
    await mouseDown(typeFilter);
    await selectAntdOption('MCP 代理');
    await click(screen.getByRole('button', { name: /查\s*询/ }));
    const toolRow = await screen.findByRole('row', proxyRow);
    expect(mcpManagementApi.fetchSettingsMcpToolsPage).toHaveBeenLastCalledWith(
      expect.objectContaining({ execution_target_kind: 'mcp_proxy' })
    );
    expect(within(toolRow).getByText('MCP 代理')).toBeInTheDocument();
    await click(within(toolRow).getAllByRole('button')[0]);

    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('已启用')).toBeVisible();
    await mouseDown(within(dialog).getByRole('combobox', { name: '状态' }));
    await selectAntdOption('草稿');
    await clickSegmentedOption(dialog, '接口');
    expect(within(dialog).getByText('019b-connection')).toBeInTheDocument();
    expect(within(dialog).getByText('search_documents')).toBeInTheDocument();
    expect(
      within(dialog).queryByRole('combobox', { name: '接口操作' })
    ).not.toBeInTheDocument();
    await mouseDown(
      within(dialog).getByRole('combobox', { name: '风险等级' })
    );
    await selectAntdOption('中');

    await clickSegmentedOption(dialog, '输入映射');
    expect(within(dialog).getByText('参数结构')).toBeInTheDocument();
    await click(await within(dialog).findByRole('tab', { name: 'JSON 解析' }));
    await change(
      await within(dialog).findByLabelText('JSON Schema 内容', undefined, {
        timeout: 10000
      }),
      {
        target: {
          value: JSON.stringify({
            type: 'object',
            properties: { local_query: { type: 'string' } },
            required: ['local_query']
          })
        }
      }
    );
    expect(within(dialog).getByLabelText('local_path 1')).toHaveValue(
      'request.query'
    );
    expect(within(dialog).getByLabelText('remote_path 1')).toHaveValue(
      'query.text'
    );
    expect(within(dialog).queryByText('URL')).not.toBeInTheDocument();
    expect(within(dialog).queryByText('JSON 请求体')).not.toBeInTheDocument();

    await clickSegmentedOption(dialog, '输出映射');
    expect(within(dialog).getByText('结果结构')).toBeInTheDocument();
    await click(within(dialog).getByRole('tab', { name: 'JSON 解析' }));
    await change(await within(dialog).findByLabelText('JSON Schema 内容'), {
      target: {
        value: JSON.stringify({
          type: 'object',
          properties: { local_title: { type: 'string' } }
        })
      }
    });

    await clickSegmentedOption(dialog, '调试');
    await change(within(dialog).getByLabelText('request.query'), {
      target: { value: 'status' }
    });
    await click(
      within(dialog).getByRole('button', { name: '运行代理调试' })
    );

    await waitFor(() => {
      expect(
        mcpManagementApi.executeSettingsMcpProxyToolDebug
      ).toHaveBeenCalledWith(
        'search_customer',
        { arguments: { request: { query: 'status' } } },
        expect.any(String)
      );
    });
    expect(
      await within(dialog).findByText('远端 arguments')
    ).toBeInTheDocument();
    expect(within(dialog).getByText('第三方原始结果')).toBeInTheDocument();
    expect(within(dialog).getByText('本地映射结果')).toBeInTheDocument();

    await click(within(dialog).getByRole('button', { name: '保存' }));
    await waitFor(() => {
      expect(mcpManagementApi.updateSettingsMcpTool).toHaveBeenCalledWith(
        'search_customer',
        expect.objectContaining({
          execution_target: {
            kind: 'mcp_proxy',
            upstream_connection_id: '019b-connection',
            remote_tool_name: 'search_documents',
            source_schema_hash: 'sha256:source'
          },
          input_mapping: {
            mappings: [
              {
                local_path: 'request.query',
                remote_path: 'query.text',
                required: true
              }
            ]
          },
          parameter_schema: {
            type: 'object',
            properties: { local_query: { type: 'string' } },
            required: ['local_query']
          },
          result_schema: {
            type: 'object',
            properties: { local_title: { type: 'string' } }
          },
          status: 'draft',
          risk_level: 'medium'
        }),
        expect.any(String)
      );
    });
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
  }, 30_000);
});
