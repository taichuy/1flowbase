import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../../../shared/i18n/text';
import { McpProxyMappingEditor } from '../../proxy/McpProxyMappingEditor';
import { SelectedInterfaceOperationTitle } from '../SelectedInterfaceOperationTitle';
import type { ConsoleMcpProxyOutputMapping } from '@1flowbase/api-client';
import { Button, Flex, Form, Space, Spin, Typography } from 'antd';
import { Suspense } from 'react';
import { schemaRecord } from '../tool-editor-model';
import { JsonSchemaInlineEditor } from './lazy-schema-editor';
import type { McpToolEditorSession } from './McpToolEditorForm';

export function McpToolOutputFields({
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
    setOutputMappingValue,
    setOutputMappingValidity,
    setResultSchemaValidity,
    setResultSchemaValue
  } = editor;
  return (
    <div>
      {editingTool?.execution_target.kind === 'mcp_proxy' ? (
        <Space
          orientation="vertical"
          size="middle"
          className="mcp-management__stack"
        >
          <Typography.Text strong>{t('auto.result_schema')}</Typography.Text>
          <Form.Item
            noStyle
            shouldUpdate={(previous, current) =>
              previous.result_schema !== current.result_schema
            }
          >
            {({ getFieldValue }) => (
              <Suspense fallback={<Spin />}>
                <JsonSchemaInlineEditor
                  fallbackRootType="object"
                  resetKey={`result:${schemaEditorRevision}`}
                  schema={schemaRecord(getFieldValue('result_schema'))}
                  structureMode="fields"
                  onChange={setResultSchemaValue}
                  onValidityChange={setResultSchemaValidity}
                />
              </Suspense>
            )}
          </Form.Item>
          <Typography.Text strong>{t('auto.output_mapping')}</Typography.Text>
          <Form.Item
            noStyle
            shouldUpdate={(previous, current) =>
              previous.output_mapping !== current.output_mapping
            }
          >
            {({ getFieldValue }) => (
              <McpProxyMappingEditor
                direction="output"
                value={
                  getFieldValue(
                    'output_mapping'
                  ) as ConsoleMcpProxyOutputMapping
                }
                onChange={setOutputMappingValue}
                onValidityChange={setOutputMappingValidity}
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
                void applyInterfaceToMapping(
                  'output_mapping',
                  selectedInterface
                )
              }
            >
              {i18nText('settings', 'auto.mcp_get_interface_result')}
            </Button>
          </Flex>
          <Form.Item
            noStyle
            shouldUpdate={(previous, current) =>
              previous.output_mapping !== current.output_mapping
            }
          >
            {({ getFieldValue }) => (
              <div className="mcp-management__schema-editor">
                <Suspense fallback={<Spin />}>
                  <JsonSchemaInlineEditor
                    fallbackRootType="object"
                    resetKey={`output:${schemaEditorRevision}`}
                    schema={schemaRecord(getFieldValue('output_mapping'))}
                    structureMode="fields"
                    onChange={setOutputMappingValue}
                    onValidityChange={setOutputMappingValidity}
                  />
                </Suspense>
              </div>
            )}
          </Form.Item>
        </>
      )}
    </div>
  );
}
