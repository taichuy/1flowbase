import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../../../shared/i18n/text';
import { McpProxyMappingEditor } from '../../proxy/McpProxyMappingEditor';
import { SelectedInterfaceOperationTitle } from '../SelectedInterfaceOperationTitle';
import { McpInputMappingEditor } from '../../McpInputMappingEditor';
import type { ConsoleMcpProxyInputMapping } from '@1flowbase/api-client';
import { Button, Flex, Form, Space, Spin, Typography } from 'antd';
import { Suspense } from 'react';
import { schemaRecord } from '../tool-editor-model';
import { JsonSchemaInlineEditor } from './lazy-schema-editor';
import type { McpToolEditorSession } from './McpToolEditorForm';

export function McpToolInputFields({
  editor
}: {
  editor: McpToolEditorSession;
}) {
  const { t } = useTranslation('settingsMcpManagement');
  const {
    editingTool,
    selectedInterface,
    selectedInterfaceId,
    schemaEditorRevision,
    applyInterfaceToMapping,
    callParametersVisible,
    setInputMappingValue,
    setInputMappingValidity,
    setParameterSchemaValidity,
    setParameterSchemaValue
  } = editor;
  return (
    <div>
      {editingTool?.execution_target.kind === 'mcp_proxy' ? (
        <Space
          orientation="vertical"
          size="middle"
          className="mcp-management__stack"
        >
          <Typography.Text strong>{t('auto.parameter_schema')}</Typography.Text>
          <Form.Item
            noStyle
            shouldUpdate={(previous, current) =>
              previous.parameter_schema !== current.parameter_schema
            }
          >
            {({ getFieldValue }) => (
              <Suspense fallback={<Spin />}>
                <JsonSchemaInlineEditor
                  fallbackRootType="object"
                  resetKey={`parameter:${schemaEditorRevision}`}
                  schema={schemaRecord(getFieldValue('parameter_schema'))}
                  structureMode="fields"
                  onChange={setParameterSchemaValue}
                  onValidityChange={setParameterSchemaValidity}
                />
              </Suspense>
            )}
          </Form.Item>
          <Typography.Text strong>{t('auto.input_mapping')}</Typography.Text>
          <Form.Item
            noStyle
            shouldUpdate={(previous, current) =>
              previous.input_mapping !== current.input_mapping
            }
          >
            {({ getFieldValue }) => (
              <McpProxyMappingEditor
                direction="input"
                value={
                  getFieldValue('input_mapping') as ConsoleMcpProxyInputMapping
                }
                onChange={setInputMappingValue}
                onValidityChange={setInputMappingValidity}
              />
            )}
          </Form.Item>
        </Space>
      ) : (
        <>
          <Flex justify="space-between" align="center" gap={12}>
            <SelectedInterfaceOperationTitle
              selectedInterface={selectedInterface}
            />
            <Button
              disabled={!selectedInterfaceId}
              onClick={() =>
                void applyInterfaceToMapping('input_mapping', selectedInterface)
              }
            >
              {i18nText('settings', 'auto.mcp_get_interface_parameters')}
            </Button>
          </Flex>
          <Form.Item
            noStyle
            shouldUpdate={(previous, current) =>
              previous.input_mapping !== current.input_mapping
            }
          >
            {({ getFieldValue }) => (
              <div className="mcp-management__input-mapping-editor">
                <McpInputMappingEditor
                  resetKey={`input:${schemaEditorRevision}`}
                  showCallParameters={callParametersVisible}
                  value={getFieldValue('input_mapping')}
                  onChange={setInputMappingValue}
                  onValidityChange={setInputMappingValidity}
                />
              </div>
            )}
          </Form.Item>
        </>
      )}
    </div>
  );
}
