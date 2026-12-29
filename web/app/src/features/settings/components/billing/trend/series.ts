import type { CatalogModel } from '../PricingCatalogCard';

export const meters = ['input', 'output', 'cache_hit', 'cache_write'] as const;
export type Meter = (typeof meters)[number];
type Rule = CatalogModel['rules'][number];
export type ReportSource = Pick<
  CatalogModel,
  | 'rules'
  | 'enabled'
  | 'effective_from'
  | 'effective_to'
  | 'weekday_mask'
  | 'local_time_start'
  | 'local_time_end'
  | `${Meter}_token_unit_${'price' | 'size'}`
>;
export type Axis = 'time' | 'context' | 'ttl';
export type Point = {
  start: number;
  end: number;
  rates: Record<Meter, string>;
};
export const dayMs = 86400000;
const ordered = (values: number[]) =>
  [...new Set(values)].sort((a, b) => a - b);
const threshold = (v: NonNullable<Rule['when']['input_tokens']>) =>
  v.value + Number(v.operator === 'gt');

// Intervals are half-open. Cut at every boundary, including UTC midnight for weekday masks.
function timeCuts(rules: Rule[], start: number, end: number) {
  const cuts = [start, end];
  for (const { when: w } of rules) {
    if (w.effective_from) cuts.push(Date.parse(w.effective_from));
    if (w.effective_to) cuts.push(Date.parse(w.effective_to));
    for (let day = Math.floor(start / dayMs) * dayMs; day < end; day += dayMs) {
      cuts.push(day);
      for (const clock of [w.local_time_start, w.local_time_end]) {
        if (clock) cuts.push(day + Date.parse(`1970-01-01T${clock}Z`));
      }
    }
  }
  return ordered(cuts.filter((x) => x >= start && x <= end));
}
function matches(w: Rule['when'], at: number, tokens: number, ttl: number) {
  if (w.input_tokens && tokens < threshold(w.input_tokens)) return false;
  if (w.cache_write_ttl_seconds != null && ttl !== w.cache_write_ttl_seconds)
    return false;
  if (w.effective_from && at < Date.parse(w.effective_from)) return false;
  if (w.effective_to && at >= Date.parse(w.effective_to)) return false;
  if (
    w.weekday_mask != null &&
    !(w.weekday_mask & (1 << ((new Date(at).getUTCDay() + 6) % 7)))
  )
    return false;
  const { local_time_start: a, local_time_end: b } = w;
  if (!a || !b) return true;
  const clock = new Date(at).toISOString().slice(11, 19);
  return a < b ? clock >= a && clock < b : clock >= a || clock < b;
}

// A visualization of the supplied catalog, not a billing estimate. Unsupported
// combinations stay in the rule list rather than inferring a default scenario.
export function buildReport(
  row: ReportSource,
  from: number,
  to: number,
  requested?: Axis,
  fixed = 0
) {
  if (
    !row.enabled ||
    !row.rules.length ||
    row.weekday_mask !== 127 ||
    row.local_time_start ||
    row.local_time_end
  )
    return null;
  const start = Math.max(from, Date.parse(row.effective_from));
  const end = Math.min(
    to,
    row.effective_to ? Date.parse(row.effective_to) : to
  );
  if (!(start < end)) return null;
  const contexts = [0],
    ttls = [0];
  let timed = false;
  const changed = new Set<Meter>();
  for (const { when: w, overrides: o } of row.rules) {
    if (w.timezone && w.timezone !== 'UTC') return null;
    if (
      w.effective_from ||
      w.effective_to ||
      w.weekday_mask ||
      w.local_time_start
    )
      timed = true;
    if (w.input_tokens) contexts.push(threshold(w.input_tokens));
    if (w.cache_write_ttl_seconds) ttls.push(w.cache_write_ttl_seconds);
    for (const m of meters) {
      const unit = `${m}_token_unit_size` as const;
      if (o[unit] != null && o[unit] !== row[unit]) return null;
      const price = `${m}_token_unit_price` as const;
      if (o[price] != null && Number(o[price]) !== Number(row[price]))
        changed.add(m);
    }
  }
  if (!changed.size || (timed && (contexts.length > 1 || ttls.length > 1)))
    return null;
  const axes: Axis[] = [];
  if (timed) axes.push('time');
  if (contexts.length > 1) axes.push('context');
  if (ttls.length > 1) axes.push('ttl');
  const axis = requested && axes.includes(requested) ? requested : axes[0];
  if (!axis) return null;
  const cuts =
    axis === 'time'
      ? timeCuts(row.rules, start, end)
      : ordered(axis === 'context' ? contexts : ttls);
  const points: Point[] = [];
  for (const [i, x] of cuts.entries()) {
    if (axis === 'time' && x === end) break;
    const tokens = axis === 'context' ? x : fixed;
    const ttl = axis === 'ttl' ? x : fixed;
    const rates: Record<Meter, string> = {
      input: row.input_token_unit_price,
      output: row.output_token_unit_price,
      cache_hit: row.cache_hit_token_unit_price,
      cache_write: row.cache_write_token_unit_price
    };
    for (const { when, overrides } of row.rules) {
      if (!matches(when, axis === 'time' ? x : start, tokens, ttl)) continue;
      for (const m of meters)
        rates[m] = overrides[`${m}_token_unit_price`] ?? rates[m];
    }
    const next = cuts[i + 1] ?? Infinity;
    const prev = points.at(-1);
    if (
      axis === 'time' &&
      prev &&
      meters.every((m) => prev.rates[m] === rates[m])
    )
      prev.end = next;
    else points.push({ start: x, end: next, rates });
  }
  const varying = meters.filter((m) =>
    points.some((p) => Number(p.rates[m]) !== Number(points[0]!.rates[m]))
  );
  const visible = varying.length
    ? varying
    : meters.filter((m) => changed.has(m));
  return {
    axis,
    axes,
    points,
    meters: axis === 'ttl' ? ['cache_write' as const] : visible,
    contexts: ordered(contexts),
    ttls: ordered(ttls)
  };
}
