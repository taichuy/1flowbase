import { useEffect, useReducer, useState } from 'react';
import { Segmented, Select } from 'antd';
import { i18nText } from '../../../../../shared/i18n/text';
import type { CatalogModel } from '../PricingCatalogCard';
import { formatTokenUnit, formatUsdAmount } from '../pricing-rate-display';
import {
  buildReport,
  dayMs,
  meters,
  type Axis,
  type Meter,
  type Point
} from './series';
import './trend.css';

const usd = (s: string) => `$${formatUsdAmount(s)}`;
function ttlName(seconds: number) {
  if (!seconds) return i18nText('settingsBilling', 'trend.default');
  if (seconds % 3600 === 0)
    return `${seconds / 3600} ${i18nText('settingsBilling', 'trend.hours')}`;
  if (seconds % 60 === 0)
    return `${seconds / 60} ${i18nText('settingsBilling', 'trend.minutes')}`;
  return `${seconds} ${i18nText('settingsBilling', 'trend.seconds')}`;
}
function contextName(x: number, next?: number) {
  return next != null
    ? `${x.toLocaleString()} – ${(next - 1).toLocaleString()}`
    : `≥ ${x.toLocaleString()}`;
}
function dateLabel(
  value: number,
  utc: boolean,
  style: 'date' | 'time' | 'both'
) {
  const d = new Date(value);
  const clock = (
    utc ? d.toISOString().slice(11, 19) : d.toTimeString().slice(0, 8)
  ).replace(/^(\d\d:\d\d):00$/, '$1');
  const date = utc
    ? `${d.getUTCMonth() + 1}/${d.getUTCDate()}`
    : `${d.getMonth() + 1}/${d.getDate()}`;
  return style === 'date'
    ? date
    : style === 'time'
      ? clock
      : `${date} ${clock}`;
}
function Plot({
  points,
  meter,
  now,
  utc,
  week,
  timed,
  names,
  row
}: {
  points: Point[];
  meter: Meter;
  now: number;
  utc: boolean;
  week: boolean;
  timed: boolean;
  names: Record<Meter, string>;
  row: CatalogModel;
}) {
  const [hover, setHover] = useState<number>();
  const first = points[0]!,
    last = points[points.length - 1]!;
  const { low, high, range } = bounds(points, meter);
  const unit = formatTokenUnit(row[`${meter}_token_unit_size`]);
  const x = (n: number) => ((n - first.start) / (last.end - first.start)) * 100;
  const left = (i: number) =>
    timed ? x(points[i]!.start) : (100 * i) / points.length;
  const right = (i: number) =>
    timed ? x(points[i]!.end) : (100 * (i + 1)) / points.length;
  const y = (p: Point) =>
    range ? 84 - (68 * (Number(p.rates[meter]) - Number(low))) / range : 50;
  const path = points
    .map((p, i) => `${i ? 'V' : 'M0 '}${y(p)} H${right(i)}`)
    .join(' ');
  const current = timed
    ? points.findIndex((p) => p.start <= now && now < p.end)
    : -1;
  const selected =
    hover != null && points[hover] ? hover : Math.max(0, current);
  const point = points[selected] ?? first;
  const next =
    current < 0
      ? undefined
      : points.find(
          (p, i) =>
            i > current && p.rates[meter] !== points[current]!.rates[meter]
        );
  const describe = (p: Point) =>
    timed
      ? `${dateLabel(p.start, utc, 'both')} – ${dateLabel(p.end, utc, 'both')}`
      : contextName(p.start, Number.isFinite(p.end) ? p.end : undefined);
  function inspect(e: React.PointerEvent<HTMLInputElement>) {
    const r = e.currentTarget.getBoundingClientRect();
    const pct = ((e.clientX - r.left) / r.width) * 100;
    setHover(
      points.findIndex((_, i) => pct < right(i) || i === points.length - 1)
    );
  }
  const ticks = timed
    ? Array.from({ length: week ? 8 : 5 }, (_, i) => {
        const ratio = i / (week ? 7 : 4);
        const start = first.start + (last.end - first.start) * ratio;
        return {
          start,
          pos: ratio * 100,
          label: dateLabel(start, utc, week ? 'date' : 'time')
        };
      })
    : points.map((p, i) => ({
        start: p.start,
        pos: (left(i) + right(i)) / 2,
        label: `≥${formatTokenUnit(p.start)}`
      }));
  return (
    <>
      <small>USD / {unit} Tokens</small>
      <div className="price-trend__frame">
        <div className="price-trend__axis">
          {range > 0 ? (
            <>
              <span>{usd(high)}</span>
              <span>{usd(low)}</span>
            </>
          ) : (
            <span>{usd(low)}</span>
          )}
        </div>
        <div className="price-trend__plot" data-week={timed && week}>
          <input
            type="range"
            aria-label={
              timed
                ? i18nText('settingsBilling', 'trend.time')
                : i18nText('settingsBilling', 'auto.tokens')
            }
            min={1}
            max={points.length}
            value={selected + 1}
            aria-valuetext={`${describe(point)} ${usd(point.rates[meter])}`}
            onChange={(e) => setHover(e.currentTarget.valueAsNumber - 1)}
            onPointerMove={inspect}
            onPointerDown={(e) => {
              // Keyboard steps are uniform; pointer hits follow actual interval widths.
              e.preventDefault();
              e.currentTarget.focus({ preventScroll: true });
              inspect(e);
            }}
            onPointerLeave={(e) => {
              if (e.pointerType === 'mouse') setHover(undefined);
            }}
            onBlur={() => setHover(undefined)}
          />
          <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
            {[16, 50, 84].map((v) => (
              <line
                key={v}
                x1={0}
                x2={100}
                y1={v}
                y2={v}
                stroke="var(--border-default)"
                strokeDasharray="3 4"
              />
            ))}
            <path d={`${path} V100 H0 Z`} fill="var(--color-primary-soft)" />
            {hover != null && (
              <rect
                x={left(selected)}
                y={0}
                width={right(selected) - left(selected)}
                height={100}
                fill="var(--color-primary)"
                opacity="0.11"
              />
            )}
            <path
              d={path}
              fill="none"
              stroke="var(--color-primary)"
              strokeWidth={2.5}
              strokeLinejoin="round"
            />
            {current >= 0 && (
              <line
                x1={x(now)}
                x2={x(now)}
                y1={0}
                y2={100}
                stroke="var(--color-primary-text)"
                strokeDasharray="4 3"
              />
            )}
          </svg>
          {current >= 0 && (
            <i style={{ left: `${x(now)}%`, top: `${y(points[current]!)}%` }} />
          )}
          {ticks.map(({ start, pos, label }) => (
            <small
              key={start}
              style={{
                left: `${pos}%`,
                transform: `translateX(-${timed ? pos : 50}%)`
              }}
            >
              {label}
            </small>
          ))}
        </div>
      </div>
      <div className="price-trend__readout">
        {hover != null || current < 0 ? (
          <>
            <b>{describe(point)}</b>
            {Object.entries(point.rates).map(([key, value]) => {
              const m = key as Meter;
              return (
                <span key={key}>
                  {names[m]} {usd(value)} /{' '}
                  {formatTokenUnit(row[`${m}_token_unit_size`])}
                </span>
              );
            })}
          </>
        ) : (
          <>
            <span>
              {i18nText('settingsBilling', 'trend.now')}{' '}
              <b>{usd(point.rates[meter])}</b>
            </span>
            {next ? (
              <span>
                {i18nText('settingsBilling', 'trend.next')}{' '}
                {dateLabel(next.start, utc, 'both')} →{' '}
                <b>{usd(next.rates[meter])}</b>
              </span>
            ) : (
              range === 0 && i18nText('settingsBilling', 'trend.flat')
            )}
          </>
        )}
      </div>
    </>
  );
}

function bounds(points: Point[], meter: Meter) {
  const values = points.map((p) => p.rates[meter]);
  const low = values.reduce((a, b) => (Number(a) < Number(b) ? a : b));
  const high = values.reduce((a, b) => (Number(a) > Number(b) ? a : b));
  const range = Number(high) - Number(low);
  return { low, high, range };
}

function Comparison({
  row,
  names,
  points,
  scope
}: {
  row: CatalogModel;
  names: Record<Meter, string>;
  points?: Point[];
  scope?: string;
}) {
  const title = i18nText('settingsBilling', 'trend.compare');
  const columns = meters.map((meter) => {
    const base = row[`${meter}_token_unit_price`];
    const span = points && bounds(points, meter);
    const flat = span?.range === 0 && Number(span.low) === Number(base);
    return { meter, base, span, flat };
  });
  return (
    <section>
      <h3>
        {title}
        <small>{scope && `${scope} · `}USD / Tokens</small>
      </h3>
      <div className="price-comparison">
        <table aria-label={title}>
          <thead>
            <tr>
              <th scope="col">{i18nText('settingsBilling', 'trend.meter')}</th>
              {columns.map(({ meter }) => (
                <th key={meter} scope="col">
                  {names[meter]}
                  <small>
                    / {formatTokenUnit(row[`${meter}_token_unit_size`])}
                  </small>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            <tr>
              <th scope="row">
                {i18nText('settingsBilling', 'auto.base_rates')}
              </th>
              {columns.map(({ meter, base }) => (
                <td key={meter}>
                  <strong>{usd(base)}</strong>
                </td>
              ))}
            </tr>
            {points && (
              <>
                <tr>
                  <th scope="row">
                    {i18nText('settingsBilling', 'trend.low')}
                  </th>
                  {columns.map(({ meter, span, flat }) =>
                    flat ? (
                      <td key={meter} rowSpan={3}>
                        <small>
                          {i18nText('settingsBilling', 'trend.unchanged')}
                        </small>
                      </td>
                    ) : (
                      <td key={meter}>{usd(span!.low)}</td>
                    )
                  )}
                </tr>
                <tr>
                  <th scope="row">
                    {i18nText('settingsBilling', 'trend.high')}
                  </th>
                  {columns.map(
                    ({ meter, span, flat }) =>
                      !flat && <td key={meter}>{usd(span!.high)}</td>
                  )}
                </tr>
                <tr>
                  <th
                    scope="row"
                    title={i18nText('settingsBilling', 'trend.spread')}
                  >
                    {i18nText('settingsBilling', 'trend.increase')}
                  </th>
                  {columns.map(
                    ({ meter, span, flat }) =>
                      !flat &&
                      span && (
                        <td key={meter}>
                          {span.range === 0 ? (
                            '0%'
                          ) : Number(span.low) > 0 ? (
                            <strong>
                              +
                              {Number(
                                ((span.range / Number(span.low)) * 100).toFixed(
                                  2
                                )
                              )}
                              %
                            </strong>
                          ) : (
                            '—'
                          )}
                        </td>
                      )
                  )}
                </tr>
              </>
            )}
          </tbody>
        </table>
      </div>
      {!points && row.rules.length > 0 && (
        <small>{i18nText('settingsBilling', 'trend.unavailable')}</small>
      )}
    </section>
  );
}

type TrendControls = {
  week: boolean;
  utc: boolean;
  axis?: Axis;
  fixed: number;
  choice: Meter;
};

const initialControls: TrendControls = {
  week: false,
  utc: false,
  fixed: 0,
  choice: 'input'
};

function updateControls(state: TrendControls, change: Partial<TrendControls>) {
  // A fixed token count is not a TTL, and vice versa.
  if (change.axis) return { ...state, ...change, fixed: 0 };
  return { ...state, ...change };
}

export function PricingTrend({
  row,
  names
}: {
  row: CatalogModel;
  names: Record<Meter, string>;
}) {
  const [now, setNow] = useState(Date.now);
  const [{ week, utc, axis, fixed, choice }, dispatch] = useReducer(
    updateControls,
    initialControls
  );
  // Include the current hour and one preceding hour. Time zone only changes labels.
  const hour = dayMs / 24;
  const anchor = Math.floor(now / hour) * hour;
  const from = Math.max(
    anchor - hour,
    Math.min(anchor, Math.ceil(Date.parse(row.effective_from) / hour) * hour)
  );
  const to = from + (week ? 7 : 1) * dayMs;
  const report = buildReport(row, from, to, axis, fixed);
  const timed = report?.axis === 'time';
  const boundary = timed
    ? report?.points.find((p) => p.end > now)?.end
    : undefined;
  useEffect(() => {
    if (!timed) return;
    const tick = Math.min(
      boundary ?? Infinity,
      Math.floor(now / 60000) * 60000 + 60000
    );
    const id = window.setTimeout(
      () => setNow(Date.now()),
      Math.max(0, tick - Date.now())
    );
    return () => window.clearTimeout(id);
  }, [timed, boundary, now]);
  if (!report) return <Comparison row={row} names={names} />;
  const { points, meters, contexts, ttls } = report;
  const meter = meters.includes(choice) ? choice : meters[0]!;
  const ttl = report.axis === 'ttl';
  const max = Math.max(...points.map((p) => Number(p.rates.cache_write)));
  const context = i18nText('settingsBilling', 'auto.context');
  const duration = i18nText('settingsBilling', 'auto.cache_ttl');
  return (
    <>
      <Comparison
        row={row}
        names={names}
        points={points}
        scope={
          timed
            ? week
              ? i18nText('settingsBilling', 'trend.week')
              : i18nText('settingsBilling', 'trend.day')
            : ttl
              ? duration
              : context
        }
      />
      <section className="price-trend">
        <div className="price-trend__top">
          <h3>{i18nText('settingsBilling', 'trend.title')}</h3>
          {timed ? (
            <Segmented
              size="small"
              value={week ? 'week' : 'day'}
              onChange={(v) => dispatch({ week: v === 'week' })}
              options={[
                {
                  label: i18nText('settingsBilling', 'trend.day'),
                  value: 'day'
                },
                {
                  label: i18nText('settingsBilling', 'trend.week'),
                  value: 'week'
                }
              ]}
            />
          ) : report.axes.length > 1 ? (
            <Segmented
              size="small"
              value={report.axis}
              onChange={(v) =>
                dispatch({ axis: v === 'ttl' ? 'ttl' : 'context' })
              }
              options={[
                { label: context, value: 'context' },
                { label: duration, value: 'ttl' }
              ]}
            />
          ) : (
            <small>{ttl ? duration : context}</small>
          )}
        </div>
        <div className="price-trend__controls">
          <div>
            {meters.map((m) => (
              <button
                key={m}
                type="button"
                aria-pressed={m === meter}
                onClick={() => dispatch({ choice: m })}
              >
                {names[m]}
              </button>
            ))}
          </div>
          {timed ? (
            <Segmented
              size="small"
              aria-label={i18nText('settingsBilling', 'trend.zone')}
              value={utc ? 'utc' : 'local'}
              onChange={(v) => dispatch({ utc: v === 'utc' })}
              options={[
                {
                  label: i18nText('settingsBilling', 'trend.local'),
                  value: 'local'
                },
                { label: 'UTC', value: 'utc' }
              ]}
            />
          ) : (
            report.axes.length > 1 && (
              <Select
                size="small"
                value={fixed}
                aria-label={ttl ? context : duration}
                onChange={(value) => dispatch({ fixed: value })}
                options={
                  ttl
                    ? contexts.map((x, i) => ({
                        value: x,
                        label: `${context} · ${contextName(x, contexts[i + 1])}`
                      }))
                    : ttls.map((x) => ({
                        value: x,
                        label: `${duration} · ${ttlName(x)}`
                      }))
                }
              />
            )
          )}
        </div>
        {ttl ? (
          <div className="price-trend__bars">
            {points.map((p) => (
              <div key={p.start}>
                <span>{ttlName(p.start)}</span>
                <div>
                  <div
                    style={{
                      width: `${max ? (100 * Number(p.rates.cache_write)) / max : 0}%`
                    }}
                  />
                </div>
                <b>
                  {usd(p.rates.cache_write)} /{' '}
                  {formatTokenUnit(row.cache_write_token_unit_size)}
                </b>
              </div>
            ))}
          </div>
        ) : (
          <Plot
            key={`${report.axis}-${fixed}-${week}-${utc}-${from}`}
            {...{ points, now, utc, week, timed, meter, names, row }}
          />
        )}
        <small>
          {i18nText('settingsBilling', 'trend.source')} ·{' '}
          {timed
            ? `${utc ? 'UTC' : Intl.DateTimeFormat().resolvedOptions().timeZone} · ${dateLabel(points[0]!.start, utc, 'both')} – ${dateLabel(points.at(-1)!.end, utc, 'both')}${points[0]!.start !== from || points.at(-1)?.end !== to ? ' · ' + i18nText('settingsBilling', 'trend.valid') : ''}`
            : ttl
              ? duration
              : i18nText('settingsBilling', 'trend.steps')}
        </small>
      </section>
    </>
  );
}
