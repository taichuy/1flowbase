import { appendChartSample } from '../runtime/statistics/chart-samples';
import type {
  EventRuntimeQueueSnapshot,
  EventSourceRuntimeSnapshot
} from '@1flowbase/api-client';
import { describe, expect, test, vi } from 'vitest';
import { queueStatistics } from '../runtime/statistics/queue-statistics';
import {
  formatObservationBytes,
  observationStatistics
} from '../runtime/statistics/observation-statistics';

function view(
  overrides: Partial<EventSourceRuntimeSnapshot> = {}
): EventSourceRuntimeSnapshot {
  return {
    instance_id: 'host',
    configured: true,
    scope: { kind: 'workspace', workspace_id: 'workspace' },
    observation_max_bytes: 4194304,
    observation_ttl_ms: 300000,
    sources: [],
    workflow_queues: [],
    activity: [],
    observation_bytes: 1024,
    source_metadata_bytes: 128,
    observation_loss: {
      accounting_available: true,
      window_started_at_unix_ms: 1000,
      window_duration_ms: 600000,
      expired: 78,
      evicted: 2,
      oversize_dropped: 3
    },
    ...overrides
  };
}
function queue(
  overrides: Partial<EventRuntimeQueueSnapshot> = {}
): EventRuntimeQueueSnapshot {
  return {
    subscription_id: 'one',
    workspace_id: 'workspace',
    contract_id: 'event',
    trigger_phase: 'published',
    consumer_ids: ['consumer-a', 'consumer-b'],
    closed: false,
    buffered: 3,
    in_flight: 2,
    accepted: 10,
    consumed: 7,
    admission_rejected: 0,
    ...overrides
  };
}

function hostNumberLocale(initialLocale: string) {
  const NumberFormat = Intl.NumberFormat;
  let locale = initialLocale;
  const language = vi
    .spyOn(navigator, 'language', 'get')
    .mockImplementation(() => locale);
  const construction = vi
    .spyOn(Intl, 'NumberFormat')
    .mockImplementation(function (locales, options) {
      return new NumberFormat(locales ?? locale, options);
    });
  return {
    construction,
    change(nextLocale: string) {
      locale = nextLocale;
      window.dispatchEvent(new Event('languagechange'));
    },
    restore() {
      construction.mockRestore();
      language.mockRestore();
      vi.resetModules();
    }
  };
}

describe('report data contracts', () => {
  test('keeps the shared host limit single while summing disjoint visible scope charges', () => {
    const result = observationStatistics([
      view(),
      view({
        scope: { kind: 'system' },
        observation_bytes: 512,
        source_metadata_bytes: 64
      })
    ]);
    expect(result.observation_bytes).toBe(1536);
    expect(result.source_metadata_bytes).toBe(192);
    expect(result.observation_max_bytes).toBe(4194304);
  });
  test('preserves available loss counts without inventing totals for unavailable scopes', () => {
    const unavailable = view({
      scope: { kind: 'system' },
      observation_loss: {
        ...view().observation_loss,
        accounting_available: false,
        expired: 0,
        evicted: 0,
        oversize_dropped: 0
      }
    });
    const result = observationStatistics([view(), unavailable]);
    expect(result.accounting_scopes).toBe(1);
    expect(result.visible_scopes).toBe(2);
    expect(result.known_expired).toBe(78);
    expect(result.known_evicted).toBe(2);
    expect(result.known_oversize_dropped).toBe(3);
    expect(result.expired).toBeNull();
  });
  test('only exposes complete totals when every scope provides loss accounting', () => {
    const result = observationStatistics([
      view(),
      view({ scope: { kind: 'system' } })
    ]);
    expect(result.expired).toBe(156);
    expect(result.evicted).toBe(4);
    expect(result.oversize_dropped).toBe(6);
  });
  test('queue metrics use queue memberships and independent backend counters', () => {
    const result = queueStatistics([
      queue(),
      queue({
        subscription_id: 'two',
        closed: true,
        consumer_ids: ['consumer-a'],
        buffered: 5,
        in_flight: 1,
        accepted: 20,
        consumed: 15,
        admission_rejected: 2
      })
    ]);
    expect(result).toEqual({
      queue_count: 2,
      open: 1,
      closed: 1,
      buffered: 8,
      in_flight: 3,
      accepted: 30,
      consumed: 22,
      admission_rejected: 2,
      consumer_count: 3
    });
    expect(queueStatistics([]).queue_count).toBe(0);
  });
  test('formats raw byte charges as readable binary units', () => {
    expect(formatObservationBytes(0)).toBe('0 B');
    expect(formatObservationBytes(1024)).toBe('1 KiB');
    expect(formatObservationBytes(4194304)).toBe('4 MiB');
  });
  test('preserves host-default grouping, fractional precision and binary-unit boundaries', async () => {
    vi.resetModules();
    const host = hostNumberLocale('de-DE');
    try {
      const { formatObservationBytes: format } = await import(
        '../runtime/statistics/observation-statistics'
      );
      for (const [bytes, expected] of [
        [0, '0 B'],
        [1023, '1.023 B'],
        [1024, '1 KiB'],
        [1536, '1,5 KiB'],
        [1.25 * 1024 ** 2, '1,3 MiB'],
        [1.5 * 1024 ** 3, '1,5 GiB'],
        [1024 ** 4, '1.024 GiB']
      ] as const) {
        expect(format(bytes)).toBe(expected);
      }
    } finally {
      host.restore();
    }
  });
  test('lazily reuses integer and fractional formatters and refreshes after a host-language change', async () => {
    vi.resetModules();
    const host = hostNumberLocale('en-US');
    try {
      const { formatObservationBytes: format } = await import(
        '../runtime/statistics/observation-statistics'
      );
      expect(host.construction).not.toHaveBeenCalled();
      host.change('de-DE');
      expect(format(0)).toBe('0 B');
      expect(format(1023)).toBe('1.023 B');
      expect(host.construction).toHaveBeenCalledTimes(1);
      expect(format(1024)).toBe('1 KiB');
      expect(format(1536)).toBe('1,5 KiB');
      expect(host.construction).toHaveBeenCalledTimes(2);
      for (let render = 0; render < 4; render += 1) {
        format(1023);
        format(1536);
        format(4194304);
      }
      expect(host.construction).toHaveBeenCalledTimes(2);
      host.change('en-US');
      expect(format(1023)).toBe('1,023 B');
      expect(format(1536)).toBe('1.5 KiB');
      expect(host.construction).toHaveBeenCalledTimes(4);
      expect(format(4194304)).toBe('4 MiB');
      expect(host.construction).toHaveBeenCalledTimes(4);
    } finally {
      host.restore();
    }
  });
});

describe('bounded visit-local chart samples', () => {
  test('a successful fetch timestamp contributes at most one point', () => {
    const points = [{ captured_at: 5000, buffered: 2 }];
    expect(appendChartSample(points, { captured_at: 5000, buffered: 9 })).toBe(
      points
    );
    expect(
      appendChartSample(points, { captured_at: 10000, buffered: 9 })
    ).toEqual([...points, { captured_at: 10000, buffered: 9 }]);
  });
  test('prunes samples outside the last thirty minutes', () => {
    const result = appendChartSample(
      [
        { captured_at: 0, observation_bytes: 1000, source_metadata_bytes: 20 },
        {
          captured_at: 1,
          observation_bytes: 2000,
          source_metadata_bytes: 20
        }
      ],
      {
        captured_at: 1800001,
        observation_bytes: 3000,
        source_metadata_bytes: 20
      }
    );
    expect(result.map((point) => point.captured_at)).toEqual([
      1, 1800001
    ]);
  });
  test('caps point count even when manual refreshes are faster than polling', () => {
    const queuePoints = Array.from({ length: 400 }, (_, captured_at) => ({
      captured_at,
      buffered: 1
    }));
    const next = { captured_at: 400, buffered: 2 };
    expect(appendChartSample(queuePoints, next)).toEqual([
      ...queuePoints.slice(40),
      next
    ]);
    const recordPoints = queuePoints.map((point) => ({
      captured_at: point.captured_at,
      observation_bytes: 1,
      source_metadata_bytes: 0
    }));
    expect(
      appendChartSample(recordPoints, {
        captured_at: 400,
        observation_bytes: 2,
        source_metadata_bytes: 0
      })
    ).toHaveLength(361);
  });
});
