import { useAuthStore } from '../../../../../../state/auth-store';
import { McpToolDebugPanel } from '../../McpToolDebugPanel';
import { McpProxyToolDebugPanel } from '../../proxy/McpProxyToolDebugPanel';
import { Form } from 'antd';
import type { ConsoleMcpProxyInputMapping } from '@1flowbase/api-client';
import {
  executeSettingsMcpToolDebug,
  executeSettingsMcpProxyToolDebug
} from '../../../../api/mcp-management';
import { schemaRecord, interfaceOptionLabel } from '../tool-editor-model';
import type { McpToolEditorSession } from './McpToolEditorForm';

export function McpToolDebugStep({ editor }: { editor: McpToolEditorSession }) {
  const { editingTool, selectedInterface } = editor;
  const csrfToken = useAuthStore((state) => state.csrfToken ?? '');
  return editingTool?.execution_target.kind === 'mcp_proxy' ? (
    <Form.Item
      noStyle
      shouldUpdate={(previous, current) =>
        previous.input_mapping !== current.input_mapping
      }
    >
      {({ getFieldValue }) => (
        <McpProxyToolDebugPanel
          toolId={editingTool.tool_id}
          csrfToken={csrfToken}
          inputMapping={
            getFieldValue('input_mapping') as ConsoleMcpProxyInputMapping
          }
          executeDebug={executeSettingsMcpProxyToolDebug}
        />
      )}
    </Form.Item>
  ) : (
    <Form.Item
      noStyle
      shouldUpdate={(previous, current) =>
        previous.interface_id !== current.interface_id ||
        previous.input_mapping !== current.input_mapping ||
        previous.output_mapping !== current.output_mapping
      }
    >
      {({ getFieldValue }) => (
        <div>
          <McpToolDebugPanel
            csrfToken={csrfToken}
            executeDebug={executeSettingsMcpToolDebug}
            interfaceId={getFieldValue('interface_id')}
            inputMapping={getFieldValue('input_mapping')}
            operationLabel={
              selectedInterface ? interfaceOptionLabel(selectedInterface) : null
            }
            outputMapping={schemaRecord(getFieldValue('output_mapping'))}
          />
        </div>
      )}
    </Form.Item>
  );
}
