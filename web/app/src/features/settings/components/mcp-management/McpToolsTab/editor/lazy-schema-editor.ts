import { lazy } from 'react';

export const JsonSchemaInlineEditor = lazy(() =>
  import('../../../../../agent-flow/components/detail/fields/json-schema/JsonSchemaSettingsPanel').then(
    ({ JsonSchemaInlineEditor }) => ({ default: JsonSchemaInlineEditor })
  )
);
