import { ConfigProvider } from 'antd';
import type { CanvasNodeSchema } from '../../../../../shared/schema-ui/v1/contracts/canvas-node-schema';
import type { SchemaAdapter } from '../../../../../shared/schema-ui/v1/registry/create-renderer-registry';

import { NodeInspector } from '../../inspector/NodeInspector';
import { useNodeSchemaRuntime } from '../../inspector/use-node-schema-runtime';

export function NodeConfigTab({
  schema,
  adapter,
  readOnly = false
}: {
  readOnly?: boolean;
  schema?: CanvasNodeSchema;
  adapter?: SchemaAdapter;
} = {}) {
  const runtime = useNodeSchemaRuntime(!schema || !adapter);
  const activeSchema = schema ?? runtime.schema;
  const activeAdapter = adapter ?? runtime.adapter;

  if (!activeSchema || !activeAdapter) {
    return null;
  }

  return (
    <div className="agent-flow-node-detail__config-tab">
      <ConfigProvider componentDisabled={readOnly}>
        <fieldset
          disabled={readOnly}
          style={{ minWidth: 0, border: 0, padding: 0, margin: 0 }}
        >
          <NodeInspector schema={activeSchema} adapter={activeAdapter} />
        </fieldset>
      </ConfigProvider>
    </div>
  );
}
