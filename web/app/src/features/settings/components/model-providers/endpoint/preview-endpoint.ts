import type { ModelProviderConfigField } from '../model-provider-instance-config';

export type EndpointPreview = ModelProviderConfigField['endpoint_preview'];

// Display example only. The provider owns request routing, including model overrides.
export function previewEndpoint(
  raw: string,
  spec: EndpointPreview,
  full: boolean,
  apiProtocol?: string,
  apiVersion?: string
) {
  let url: URL;
  try {
    url = new URL(raw.trim());
  } catch {
    return null;
  }
  if (!['http:', 'https:'].includes(url.protocol) || raw.includes('#'))
    return null;
  if (!full) {
    if (!spec) return undefined;
    const route =
      apiProtocol &&
      spec.protocols &&
      Object.hasOwn(spec.protocols, apiProtocol)
        ? spec.protocols[apiProtocol]
        : spec;
    if (!route) return undefined;
    const { template, prefix } = route;
    // RFC 6570: reserved base/prefix expansion and a simple model variable.
    // Only these display variables exist; never expose the instance config.
    const start = prefix === undefined ? '{+base_url}' : '{+base_url}{+prefix}';
    const path = template.slice(start.length);
    const validPath = (text: string) =>
      /^\/[a-zA-Z0-9._~:/-]*$/.test(text) &&
      !text.includes('//') &&
      !text.split('/').some((part) => part === '.' || part === '..');
    if (
      !template.startsWith(start) ||
      !validPath(path.replaceAll('{model}', 'model')) ||
      (prefix !== undefined && !validPath(prefix))
    )
      return undefined;
    const base = new URL(url);
    base.search = '';
    base.pathname = base.pathname.replace(/\/+$/, '');
    if (
      spec.normalize_chat_path &&
      base.pathname.toLowerCase().endsWith(path.toLowerCase())
    ) {
      base.pathname = base.pathname.slice(0, -path.length).replace(/\/+$/, '');
    }
    const variables: Record<string, string> = {
      '+base_url': base.href.replace(/\/+$/, ''),
      '+prefix': prefix && !base.pathname.endsWith(prefix) ? prefix : '',
      model: encodeURIComponent('{model}')
    };
    const expanded = template.replace(
      /\{([^{}]+)\}/g,
      (_, key: string) => variables[key]
    );
    const example = new URL(expanded);
    if (example.origin !== url.origin) return undefined;
    example.search = url.search;
    url = example;
  }
  for (const [key, value] of Object.entries(spec?.query_defaults ?? {})) {
    if (!url.searchParams.has(key)) url.searchParams.append(key, value);
  }
  const versionKey = spec?.version_query;
  if (
    versionKey &&
    apiVersion?.trim() &&
    !Array.from(url.searchParams.keys()).some(
      (key) => key.toLowerCase() === versionKey.toLowerCase()
    )
  )
    url.searchParams.append(versionKey, apiVersion.trim());
  return full ? url.href : url.href.replace('%7Bmodel%7D', '{model}');
}
