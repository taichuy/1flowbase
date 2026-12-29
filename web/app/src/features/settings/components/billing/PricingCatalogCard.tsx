import { memo } from 'react';
import { useTranslation } from 'react-i18next';
import RightOutlined from '@ant-design/icons/es/icons/RightOutlined';
import { i18nText } from '../../../../shared/i18n/text';
import type { SettingsPricingCatalog } from '../../api/billing';
import { meterLabels, upstreamModelMetadata } from './pricing-catalog-display';
import { formatPricingRate } from './pricing-rate-display';

export type CatalogModel = SettingsPricingCatalog['items'][number];

function Rates({ row }: { row: CatalogModel }) {
  const labels = meterLabels();
  return (
    <span className="pricing-shelf__rates">
      {(['input', 'output', 'cache_hit', 'cache_write'] as const).map(
        (meter) => {
          const price = `${meter}_token_unit_price` as const;
          const unit = `${meter}_token_unit_size` as const;
          return (
            <span key={meter}>
              <span>{labels[meter]}</span>
              <strong>{formatPricingRate(row[price], row[unit])}</strong>
            </span>
          );
        }
      )}
    </span>
  );
}

export const PricingCatalogCard = memo(function PricingCatalogCard({
  row,
  onOpen
}: {
  row: CatalogModel;
  onOpen: (model: CatalogModel) => void;
}) {
  useTranslation(['settings', 'settingsBilling']);
  const info = upstreamModelMetadata(row.extensions);
  return (
    <button
      type="button"
      className="pricing-shelf__card"
      onClick={() => onOpen(row)}
      aria-haspopup="dialog"
    >
      <span className="pricing-shelf__provider">
        <span className="pricing-shelf__mark" aria-hidden>
          {row.provider_code.slice(0, 2).toUpperCase()}
        </span>
        {row.provider_code}
        <span className="pricing-shelf__date">{info.last_updated}</span>
      </span>
      <span className="pricing-shelf__identity">
        <strong>{info.name || row.upstream_model_id}</strong>
        {info.name && info.name !== row.upstream_model_id && (
          <code>{row.upstream_model_id}</code>
        )}
      </span>
      <Rates row={row} />
      <span className="pricing-shelf__footer">
        <span>
          {row.rules.length
            ? `${i18nText('settings', 'auto.billing_rules')} · ${row.rules.length}`
            : i18nText('settings', 'auto.billing_no_rules')}
        </span>
        <span>
          {i18nText('settingsBilling', 'auto.details')} <RightOutlined />
        </span>
      </span>
    </button>
  );
});
