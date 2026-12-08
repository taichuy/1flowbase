import type { PluginFormValue } from '../contracts/plugin-form-schema';

export function resolveSchemaFieldValueTemplate(
  template: string,
  values: Record<string, PluginFormValue | undefined> | undefined,
  context?: Record<string, string>
): string {
  let missing = false;
  const rendered = template.replace(
    /\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}(\/?)/gu,
    (_match, key: string, trailingSlash: string) => {
      const rawFromForm = values?.[key];
      const raw =
        typeof rawFromForm === 'string' ||
        typeof rawFromForm === 'number' ||
        typeof rawFromForm === 'boolean'
          ? String(rawFromForm).trim()
          : (context?.[key]?.trim() ?? '');
      if (!raw) {
        missing = true;
        return '';
      }
      return trailingSlash ? `${raw.replace(/\/+$/u, '')}/` : raw;
    }
  );
  return missing ? '' : rendered;
}
