import { useState } from 'react';
import { Segmented, Typography } from 'antd';
import { useTranslation } from 'react-i18next';
import { i18nText } from '../../../../shared/i18n/text';
import { ResizableDrawer } from '../../../../shared/ui/resizable-drawer/ResizableDrawer';
import type { CatalogModel } from './PricingCatalogCard';
import { meterLabels, upstreamModelMetadata } from './pricing-catalog-display';
import {
  formatTokenUnit,
  formatUsdAmount,
  formatWeekdayMask
} from './pricing-rate-display';
import { PricingTrend } from './trend/PricingTrend';
import './pricing-catalog-detail.css';

type Condition = CatalogModel['rules'][number];
const meters = ['input', 'output', 'cache_hit', 'cache_write'] as const;
function timestamp(value?: string | null) {
  return value?.replace('T', ' ').replace(/(?:\.0+)?Z$/, ' UTC');
}
function ruleTitle(w: Condition['when']) {
  const parts = [
    w.input_tokens && i18nText('settingsBilling', 'auto.context'),
    w.cache_write_ttl_seconds && i18nText('settingsBilling', 'auto.cache_ttl'),
    (w.effective_from || w.effective_to) &&
      i18nText('settingsBilling', 'auto.date_range'),
    (w.weekday_mask || w.local_time_start) &&
      i18nText('settingsBilling', 'auto.time_window')
  ].filter(Boolean);
  return parts.length === 1
    ? parts[0]
    : i18nText('settingsBilling', 'auto.combined');
}
function conditionLabel(w: Condition['when']) {
  const time = (v?: string) => v?.replace(/^(\d\d:\d\d):00$/, '$1');
  return [
    w.input_tokens &&
      `${i18nText('settingsBilling', 'auto.tokens')} ${w.input_tokens.operator === 'gt' ? '>' : '≥'} ${w.input_tokens.value}`,
    w.cache_write_ttl_seconds &&
      i18nText('settingsBilling', 'auto.ttl', {
        seconds: w.cache_write_ttl_seconds
      }),
    w.effective_from && `≥ ${timestamp(w.effective_from)}`,
    w.effective_to && `< ${timestamp(w.effective_to)}`,
    w.weekday_mask === 31
      ? i18nText('settingsBilling', 'auto.weekdays')
      : w.weekday_mask && formatWeekdayMask(w.weekday_mask),
    w.local_time_start &&
      `${time(w.local_time_start)} – ${time(w.local_time_end)}`,
    w.timezone
  ]
    .filter(Boolean)
    .join(' · ');
}
function Prices({
  row,
  overrides
}: {
  row: CatalogModel;
  overrides: Condition['overrides'];
}) {
  const names = meterLabels();
  return (
    <dl className="price-detail__changes">
      {meters.map((m) => {
        const price = `${m}_token_unit_price` as const;
        const size = `${m}_token_unit_size` as const;
        if (overrides[price] == null && overrides[size] == null) return null;
        const unit = overrides[size] ?? row[size];
        return (
          <div key={m}>
            <dt>{names[m]}</dt>
            <dd>
              <strong>
                ${formatUsdAmount(overrides[price] ?? row[price])}
              </strong>{' '}
              <small>/ {formatTokenUnit(unit)}</small>
            </dd>
          </div>
        );
      })}
    </dl>
  );
}
function Rules({ row }: { row: CatalogModel }) {
  // Conditional rules have no ID and identical overrides can recur in order.
  const occurrences = new Map<string, number>();
  return (
    <section className="price-detail__rules">
      <p>{i18nText('settingsBilling', 'auto.overrides_hint')}</p>
      {row.rules.map((rule, index) => {
        const signature = JSON.stringify(rule);
        const occurrence = (occurrences.get(signature) ?? 0) + 1;
        occurrences.set(signature, occurrence);
        return (
          <div
            className="price-detail__rule"
            key={`${signature}:${occurrence}`}
          >
            <div className="price-detail__when">
              <b>
                {index + 1}. {ruleTitle(rule.when)}
              </b>
              {conditionLabel(rule.when)}
            </div>
            <Prices row={row} overrides={rule.overrides} />
          </div>
        );
      })}
    </section>
  );
}
function ModelInfo({ row }: { row: CatalogModel }) {
  const info = upstreamModelMetadata(row.extensions);
  return (
    <dl className="price-detail__info">
      {[
        [i18nText('settings', 'auto.billing_provider_code'), row.provider_code],
        [i18nText('settings', 'auto.billing_model_id'), row.upstream_model_id],
        [i18nText('settingsBilling', 'auto.version'), info.canonical_model_id],
        [i18nText('settingsBilling', 'auto.released'), info.release_date],
        [i18nText('settingsBilling', 'auto.updated'), info.last_updated],
        [
          i18nText('settingsBilling', 'auto.pricing_source'),
          row.source_kind === 'official'
            ? i18nText('settings', 'auto.billing_source_official')
            : i18nText('settings', 'auto.manual')
        ],
        [
          i18nText('settingsBilling', 'auto.catalog_version'),
          row.source_version
        ],
        [
          i18nText('settings', 'auto.billing_effective_from'),
          timestamp(row.effective_from)
        ],
        [
          i18nText('settings', 'auto.billing_effective_to'),
          timestamp(row.effective_to)
        ]
      ].map(
        ([label, value]) =>
          value && (
            <div key={label}>
              <dt>{label}</dt>
              <dd>
                {value === row.upstream_model_id ||
                value === info.canonical_model_id ? (
                  <Typography.Text copyable>{value}</Typography.Text>
                ) : (
                  value
                )}
              </dd>
            </div>
          )
      )}
    </dl>
  );
}
function Content({ row }: { row: CatalogModel }) {
  const [tab, setTab] = useState('overview');
  return (
    <div className="price-detail">
      <header>
        <span className="pricing-shelf__mark" aria-hidden>
          {row.provider_code.slice(0, 2).toUpperCase()}
        </span>
        <div>
          <h2>
            {upstreamModelMetadata(row.extensions).name ||
              row.upstream_model_id}
          </h2>
          <div className="price-detail__byline">
            {row.provider_code}
            <span>{i18nText('settingsBilling', 'auto.metered')}</span>
            <Typography.Text copyable>{row.upstream_model_id}</Typography.Text>
          </div>
        </div>
      </header>
      <Segmented
        size="large"
        block
        value={tab}
        onChange={setTab}
        options={[
          {
            label: i18nText('settingsBilling', 'auto.overview'),
            value: 'overview'
          },
          ...(row.rules.length
            ? [
                {
                  label: `${i18nText('settingsBilling', 'auto.rules_tab')} (${row.rules.length})`,
                  value: 'rules'
                }
              ]
            : []),
          {
            label: i18nText('settingsBilling', 'auto.model_info'),
            value: 'info'
          }
        ]}
      />
      {tab === 'info' ? (
        <ModelInfo row={row} />
      ) : tab === 'rules' ? (
        <Rules row={row} />
      ) : (
        <PricingTrend row={row} names={meterLabels()} />
      )}
    </div>
  );
}
export function PricingCatalogDetail({
  row,
  onClose
}: {
  row?: CatalogModel;
  onClose: () => void;
}) {
  useTranslation(['settings', 'settingsBilling']);
  return (
    <ResizableDrawer
      open={!!row}
      onClose={onClose}
      defaultWidth={880}
      destroyOnClose
      title={i18nText('settingsBilling', 'auto.pricing_details')}
      resizeLabel={i18nText('settingsBilling', 'auto.resize')}
      bodyClassName="price-detail-host"
    >
      {row && <Content key={row.id} row={row} />}
    </ResizableDrawer>
  );
}
