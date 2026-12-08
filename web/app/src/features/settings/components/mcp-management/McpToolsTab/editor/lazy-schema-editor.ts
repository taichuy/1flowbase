import { lazy } from 'react';

import { ensureApplicationNamespaces } from '../../../../../../shared/i18n/app-i18n';

export const JsonSchemaInlineEditor = lazy(() =>
  Promise.all([
    import('../../../../../agent-flow/components/detail/fields/json-schema/JsonSchemaSettingsPanel'),
    ensureApplicationNamespaces(['agentFlow'])
  ]).then(([{ JsonSchemaInlineEditor }]) => ({
    default: JsonSchemaInlineEditor
  }))
);
