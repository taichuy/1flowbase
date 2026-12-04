import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../../../shared/i18n/text';
import { useMcpInterfaceOptions } from '../use-mcp-interface-options';
import { Descriptions, Form, Select, Space } from 'antd';
import { interfaceOptionLabel } from '../tool-editor-model';
import type { McpToolEditorSession } from './McpToolEditorForm';

export function McpToolOperationFields({
  editor
}: {
  editor: McpToolEditorSession;
}) {
  const { t } = useTranslation('settingsMcpManagement');
  const { step, editingTool, selectedInterfaceId, selectedInterface } = editor;
  const editorInterfaceOptions = useMcpInterfaceOptions({
    selectedInterfaceId,
    includeDisabledSuffix: true
  });
  return (
    <div hidden={step !== 'interface'}>
      {editingTool?.execution_target.kind === 'assistant_client' ? (
        <Space
          orientation="vertical"
          size="middle"
          className="mcp-management__stack"
        >
          <Descriptions bordered size="small" column={1}>
            <Descriptions.Item label={t('auto.capability_code')}>
              {editingTool.execution_target.capability_code}
            </Descriptions.Item>
          </Descriptions>
          <Form.Item
            name="risk_level"
            label={t('auto.risk_level')}
            rules={[{ required: true }]}
          >
            <Select
              options={['low', 'medium', 'high', 'critical'].map((value) => ({
                label: value,
                value
              }))}
            />
          </Form.Item>
        </Space>
      ) : editingTool?.execution_target.kind === 'mcp_proxy' ? (
        <Space
          orientation="vertical"
          size="middle"
          className="mcp-management__stack"
        >
          <Descriptions bordered size="small" column={1}>
            <Descriptions.Item
              label={i18nText(
                'settingsMcpManagement',
                'auto.upstream_connection_id'
              )}
            >
              {editingTool.execution_target.upstream_connection_id}
            </Descriptions.Item>
            <Descriptions.Item
              label={i18nText(
                'settingsMcpManagement',
                'auto.upstream_remote_tool_name'
              )}
            >
              {editingTool.execution_target.remote_tool_name}
            </Descriptions.Item>
            <Descriptions.Item label={t('auto.source_schema_hash')}>
              {editingTool.execution_target.source_schema_hash}
            </Descriptions.Item>
          </Descriptions>
          <Form.Item
            name="risk_level"
            label={t('auto.risk_level')}
            rules={[{ required: true }]}
          >
            <Select
              options={['low', 'medium', 'high', 'critical'].map((value) => ({
                label: value,
                value
              }))}
            />
          </Form.Item>
        </Space>
      ) : (
        <>
          <Form.Item
            name="interface_id"
            label={t('auto.operation')}
            rules={[{ required: true }]}
          >
            <Select
              showSearch
              filterOption={false}
              loading={editorInterfaceOptions.loading}
              options={editorInterfaceOptions.options}
              onOpenChange={editorInterfaceOptions.onOpenChange}
              onSearch={editorInterfaceOptions.onSearch}
              onPopupScroll={editorInterfaceOptions.onPopupScroll}
            />
          </Form.Item>
          {selectedInterface ? (
            <Descriptions bordered size="small" column={1}>
              <Descriptions.Item label={t('auto.operation')}>
                {interfaceOptionLabel(selectedInterface)}
              </Descriptions.Item>
              <Descriptions.Item label={t('auto.operation_id')}>
                {selectedInterface.interface_id}
              </Descriptions.Item>
              <Descriptions.Item label={t('auto.risk_level')}>
                {selectedInterface.risk_level}
              </Descriptions.Item>
              <Descriptions.Item label={t('auto.permission_code')}>
                {selectedInterface.permission_code ?? '-'}
              </Descriptions.Item>
            </Descriptions>
          ) : null}
        </>
      )}
    </div>
  );
}
