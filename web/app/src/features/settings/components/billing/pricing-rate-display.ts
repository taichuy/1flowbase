import {
  formatDate,
  getCurrentIntlLocale
} from '../../../../shared/i18n/format';
import { i18nText } from '../../../../shared/i18n/text';

export function formatTokenUnit(value: number) {
  const units = [
    { threshold: 1_000_000_000, suffix: 'B' },
    { threshold: 1_000_000, suffix: 'M' },
    { threshold: 1_000, suffix: 'K' }
  ];
  const unit = units.find(({ threshold }) => value >= threshold);
  if (!unit || value % (unit.threshold / 100) !== 0) return String(value);
  const scaled = (value / unit.threshold)
    .toFixed(2)
    .replace(/\.0+$/u, '')
    .replace(/(\.\d*[1-9])0+$/u, '$1');
  return `${scaled}${unit.suffix}`;
}

export function formatUsdAmount(value: string) {
  const [rawInteger = '0', rawFraction = ''] = value.split('.');
  const integer = rawInteger.replace(/^0+(?=\d)/u, '') || '0';
  const significantFraction = rawFraction.replace(/0+$/u, '');
  if (integer === '0' && significantFraction.length === 0) return '0';
  if (significantFraction.length === 0) return `${integer}.00`;
  if (significantFraction.length === 1)
    return `${integer}.${significantFraction}0`;
  return `${integer}.${significantFraction}`;
}

export function formatPricingRate(price: string, tokenUnit: number) {
  return `${formatTokenUnit(tokenUnit)} / ${formatUsdAmount(price)}$`;
}

const monday = Date.UTC(2024, 0, 1);
const weekdayNames = new Map<string, string[]>();

export function formatWeekdayMask(weekdayMask: number) {
  if (weekdayMask === 0b111_1111) {
    return i18nText('settings', 'auto.billing_every_day');
  }

  const locale = getCurrentIntlLocale();
  let names = weekdayNames.get(locale);
  if (!names) {
    names = Array.from({ length: 7 }, (_, index) =>
      formatDate(new Date(monday + index * 86_400_000), {
        weekday: 'short',
        timeZone: 'UTC'
      })
    );
    weekdayNames.set(locale, names);
  }
  return names.filter((_, index) => weekdayMask & (1 << index)).join(', ');
}
