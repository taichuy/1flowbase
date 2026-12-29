import { expect, test } from 'vitest';
import { buildReport, type ReportSource } from '../series';
const day = Date.parse('2026-12-28T00:00:00Z');
const hour = 3600000;
const base: ReportSource = {
  enabled: true,
  effective_from: '2026-01-01T00:00:00Z',
  effective_to: null,
  weekday_mask: 127,
  local_time_start: null,
  local_time_end: null,
  input_token_unit_price: '0.15',
  output_token_unit_price: '0.6',
  cache_hit_token_unit_price: '0.003',
  cache_write_token_unit_price: '0',
  input_token_unit_size: 1000000,
  output_token_unit_size: 1000000,
  cache_hit_token_unit_size: 1000000,
  cache_write_token_unit_size: 1000000,
  rules: []
};
const peak = {
  when: {
    timezone: 'UTC',
    weekday_mask: 31,
    local_time_start: '01:00:00',
    local_time_end: '04:00:00'
  },
  overrides: { input_token_unit_price: '0.3' }
};
test('splits at actual boundaries with ordered date exceptions and excludes weekends', () => {
  const report = buildReport(
    {
      ...base,
      rules: [
        peak,
        {
          when: {
            effective_from: '2027-01-01T00:00:00Z',
            effective_to: '2027-01-02T00:00:00Z'
          },
          overrides: { input_token_unit_price: '0.15' }
        }
      ]
    },
    day,
    day + 168 * hour
  );
  expect(
    report?.points
      .filter((p) => p.rates.input === '0.3')
      .map((p) => (p.start - day) / hour)
  ).toEqual([1, 25, 49, 73]);
  expect(report?.points[1]?.end).toBe(day + 4 * hour);
  expect(report?.meters).toEqual(['input']);
});
test('clips to effective period and rejects unknown time zones, mixed units and fixed rates', () => {
  expect(
    buildReport(
      { ...base, effective_from: '2026-12-28T02:00:00Z', rules: [peak] },
      day,
      day + 24 * hour
    )?.points[0]?.start
  ).toBe(day + 2 * hour);
  expect(buildReport(base, day, day + 24 * hour)).toBeNull();
  expect(
    buildReport(
      {
        ...base,
        rules: [{ ...peak, when: { ...peak.when, timezone: 'Asia/Tokyo' } }]
      },
      day,
      day + 24 * hour
    )
  ).toBeNull();
  expect(
    buildReport(
      {
        ...base,
        rules: [{ ...peak, overrides: { input_token_unit_size: 1000 } }]
      },
      day,
      day + 24 * hour
    )
  ).toBeNull();
});
test('discrete gt vs gte and compound TTL at a fixed context', () => {
  const row: ReportSource = {
    ...base,
    rules: [
      {
        when: { input_tokens: { operator: 'gt', value: 100 } },
        overrides: { input_token_unit_price: '1' }
      },
      {
        when: { input_tokens: { operator: 'gte', value: 200 } },
        overrides: { input_token_unit_price: '2' }
      },
      {
        when: { cache_write_ttl_seconds: 3600 },
        overrides: { cache_write_token_unit_price: '3' }
      },
      {
        when: {
          cache_write_ttl_seconds: 3600,
          input_tokens: { operator: 'gt', value: 100 }
        },
        overrides: { cache_write_token_unit_price: '5' }
      }
    ]
  };
  expect(
    buildReport(row, day, day + hour)?.points.map((p) => [
      p.start,
      p.rates.input
    ])
  ).toEqual([
    [0, '0.15'],
    [101, '1'],
    [200, '2']
  ]);
  expect(
    buildReport(row, day, day + hour, 'ttl', 101)?.points.map(
      (p) => p.rates.cache_write
    )
  ).toEqual(['0', '5']);
});
