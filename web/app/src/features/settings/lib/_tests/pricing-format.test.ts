import { expect, test } from 'vitest';
import { formatPricingRate, formatUsdAmount } from '../pricing-format';

test('request-log amounts keep significant decimal digits beyond Number precision', () => {
  expect(formatUsdAmount('009007199254740993.00000100')).toBe('9007199254740993.000001');
  expect(formatUsdAmount('0.0000')).toBe('0');
});

test('catalog rates combine a fractional token unit with the exact USD display', () => {
  expect(formatPricingRate('0012.5000', 1250)).toBe('1.25K / 12.50$');
  expect(formatPricingRate('0.000000001', 500)).toBe('500 / 0.000000001$');
});
