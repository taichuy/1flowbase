import { i18nText } from '../../../../shared/i18n/text';

export function upstreamModelMetadata(extensions: Record<string, unknown>) {
  const value = extensions.upstream_model;
  const fields =
    value && typeof value === 'object'
      ? (value as Record<string, unknown>)
      : {};
  const text = (key: string) =>
    typeof fields[key] === 'string' ? fields[key] : undefined;
  return {
    name: text('name'),
    canonical_model_id: text('canonical_model_id'),
    release_date: text('release_date'),
    last_updated: text('last_updated')
  };
}

export function meterLabels() {
  return {
    input: i18nText('settings', 'auto.billing_input_price'),
    output: i18nText('settings', 'auto.billing_output_price'),
    cache_hit: i18nText('settings', 'auto.billing_cache_price'),
    cache_write: i18nText('settings', 'auto.billing_cache_write_price')
  };
}
