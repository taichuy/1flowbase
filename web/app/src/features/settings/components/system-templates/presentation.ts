import { ApiClientError, type PortableTemplatePackage } from '@1flowbase/api-client';
import type { TFunction } from 'i18next';

export interface TemplateResourceMeta {
  title: string;
  code: string | null;
}

export interface FormattedTemplateMessage {
  key: string;
  text: string;
}

type Translate = TFunction<'settingsSystemTemplates'>;

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function pickString(record: Record<string, unknown>, keys: readonly string[]): string | null {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === 'string' && value.trim()) return value.trim();
  }
  return null;
}

function indexCollection(
  index: Map<string, TemplateResourceMeta>,
  kind: string,
  entries: unknown,
  idKeys: readonly string[],
  titleKeys: readonly string[],
  codeKeys: readonly string[]
) {
  if (!Array.isArray(entries)) return;
  for (const entry of entries) {
    const record = asRecord(entry);
    if (!record) continue;
    const id = pickString(record, idKeys);
    if (!id) continue;
    const code = pickString(record, codeKeys);
    const title = pickString(record, titleKeys) ?? code ?? id;
    index.set(`${kind}:${id}`, { title, code });
  }
}

export function buildTemplateResourceIndex(
  pkg: PortableTemplatePackage
): Map<string, TemplateResourceMeta> {
  const index = new Map<string, TemplateResourceMeta>();
  const root = asRecord(pkg);
  if (!root) return index;
  const payload = asRecord(root.package) ?? root;

  indexCollection(index, 'page', payload.pages, ['id', 'source_id'], ['name', 'title', 'slug'], ['slug', 'path']);
  indexCollection(
    index,
    'application',
    payload.applications,
    ['id', 'source_id'],
    ['name', 'title', 'code'],
    ['code', 'slug']
  );
  indexCollection(
    index,
    'data_model',
    payload.data_models,
    ['id', 'source_id'],
    ['name', 'title', 'code'],
    ['code']
  );
  indexCollection(
    index,
    'theme_preset',
    payload.theme_presets,
    ['id', 'source_id'],
    ['name', 'title', 'code'],
    ['code']
  );
  indexCollection(
    index,
    'mcp_instance',
    payload.mcp_instances,
    ['id', 'source_id'],
    ['name', 'title', 'code'],
    ['code']
  );
  indexCollection(
    index,
    'i18n_entry',
    payload.i18n_entries,
    ['key', 'id', 'source_id'],
    ['key'],
    ['locale']
  );
  return index;
}

export function resourceKindLabel(kind: string, t: Translate): string {
  switch (kind) {
    case 'page':
      return t('kind_page');
    case 'application':
      return t('applications');
    case 'data_model':
      return t('data_models');
    case 'theme_preset':
      return t('theme_presets');
    case 'mcp_instance':
      return t('mcp_instances');
    case 'i18n_entry':
      return t('kind_translation_entry');
    default:
      return kind;
  }
}

function parsePortableCode(raw: string): { code: string; detail: string } | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('portable_template_')) return null;
  const sep = trimmed.indexOf(':');
  if (sep < 0) return { code: trimmed, detail: '' };
  return {
    code: trimmed.slice(0, sep),
    detail: trimmed.slice(sep + 1).trim()
  };
}

function translatePortableGroup(code: string, details: string[], t: Translate): string {
  const unique = [...new Set(details.filter(Boolean))];
  const items = unique.length ? unique.join(', ') : code;
  switch (code) {
    case 'portable_template_model_code_conflict':
      return t('failure_model_code_conflict', { items });
    case 'portable_template_model_code_duplicate':
      return t('failure_model_code_duplicate', { items });
    case 'portable_template_model_field_conflict':
      return t('failure_model_field_conflict', { items });
    case 'portable_template_page_slug_conflict':
      return t('failure_page_slug_conflict', { items });
    case 'portable_template_application_code_conflict':
      return t('failure_application_code_conflict', { items });
    case 'portable_template_theme_preset_code_conflict':
      return t('failure_theme_preset_code_conflict', { items });
    case 'portable_template_mcp_instance_conflict':
      return t('failure_mcp_instance_conflict', { items });
    case 'portable_template_plugin_dependency_missing':
      return t('failure_plugin_dependency_missing', { items });
    case 'portable_template_schema_version_unsupported':
      return t('failure_schema_version_unsupported', { items });
    case 'portable_template_invalid_package':
      return t('failure_invalid_package', { items });
    default:
      return t('failure_generic_code', { items: unique.length ? unique.join(', ') : code.replace(/^portable_template_/, '').replaceAll('_', ' ') });
  }
}

export function formatTemplateMessages(
  messages: readonly string[],
  t: Translate
): FormattedTemplateMessage[] {
  const grouped = new Map<string, string[]>();
  const output: FormattedTemplateMessage[] = [];
  const insertedGroups = new Set<string>();

  for (const raw of messages) {
    const parsed = parsePortableCode(raw);
    if (!parsed) continue;
    const bucket = grouped.get(parsed.code);
    if (bucket) {
      if (parsed.detail) bucket.push(parsed.detail);
    } else {
      grouped.set(parsed.code, parsed.detail ? [parsed.detail] : []);
    }
  }

  messages.forEach((raw, index) => {
    const parsed = parsePortableCode(raw);
    if (!parsed) {
      output.push({ key: `raw-${index}`, text: raw });
      return;
    }
    if (insertedGroups.has(parsed.code)) return;
    insertedGroups.add(parsed.code);
    output.push({
      key: `code-${parsed.code}`,
      text: translatePortableGroup(parsed.code, grouped.get(parsed.code) ?? [], t)
    });
  });

  return output;
}

export function extractConflictIdentifiers(failures: readonly string[]): Set<string> {
  const tokens = new Set<string>();
  for (const failure of failures) {
    const parsed = parsePortableCode(failure);
    if (!parsed || !parsed.detail) continue;
    for (const part of parsed.detail.split(/[:,\s]+/)) {
      const token = part.trim();
      if (token) tokens.add(token);
    }
  }
  return tokens;
}

export function formatDownloadError(error: unknown, t: Translate): string {
  if (error instanceof ApiClientError) {
    if (error.status === 403) return t('download_failed_forbidden');
    switch (error.code) {
      case 'extension_artifact_network_unavailable':
        return t('download_failed_network');
      case 'extension_artifact_not_published':
        return t('download_failed_not_published');
      case 'extension_artifact_signature_invalid':
      case 'extension_artifact_checksum_mismatch':
        return t('download_failed_integrity');
      default:
        break;
    }
  }
  return t('download_failed');
}
