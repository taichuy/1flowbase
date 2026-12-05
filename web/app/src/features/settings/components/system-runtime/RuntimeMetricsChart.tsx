import { theme } from 'antd';
import { Suspense, lazy, useMemo } from 'react';

import type { EChartOption } from '@1flowbase/charts';

import { i18nText } from '../../../../shared/i18n/text';

type ChartSurfaceComponent =
  (typeof import('./RuntimeMetricsChartSurface'))['default'];

let chartSurfaceFlight:
  | Promise<typeof import('./RuntimeMetricsChartSurface')>
  | undefined;
let resolvedChartSurface: ChartSurfaceComponent | null = null;

function loadChartSurface() {
  chartSurfaceFlight ??= import('./RuntimeMetricsChartSurface');
  return chartSurfaceFlight;
}

void loadChartSurface()
  .then((module) => {
    resolvedChartSurface = module.default;
  })
  .catch(() => {
    chartSurfaceFlight = undefined;
  });

const LazyChartSurface = lazy(() =>
  loadChartSurface()
    .catch((error: unknown) => {
      chartSurfaceFlight = undefined;
      throw error;
    })
    .then((module) => {
      resolvedChartSurface = module.default;
      return module;
    })
);

export type RuntimeMetricKind =
  | 'network'
  | 'disk_io'
  | 'cpu'
  | 'environment_memory'
  | 'process_memory';

export interface RuntimeMetricPoint {
  capturedAt: number;
  cpuUsagePercent: number | null;
  environmentMemoryUsagePercent: number | null;
  targetRelatedProcessBytes: number;
  rootProcessBytes: number;
  networkReceivedBytesPerSecond: number | null;
  networkTransmittedBytesPerSecond: number | null;
  diskReadBytesPerSecond: number | null;
  diskWrittenBytesPerSecond: number | null;
}

function timeLabel(timestamp: number) {
  return new Date(timestamp).toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false
  });
}

function kilobytesPerSecond(value: number | null) {
  return value === null ? null : Number((value / 1024).toFixed(2));
}

function megabytes(value: number | null) {
  return value === null ? null : Number((value / 1024 / 1024).toFixed(2));
}

function seriesFor(
  kind: RuntimeMetricKind,
  points: RuntimeMetricPoint[],
  targetLabel: string
) {
  if (kind === 'cpu') {
    return [
      {
        name: i18nText('settings', 'auto.cpu_usage'),
        type: 'line' as const,
        smooth: true,
        showSymbol: false,
        connectNulls: false,
        data: points.map((point) => point.cpuUsagePercent)
      }
    ];
  }
  if (kind === 'environment_memory') {
    return [
      {
        name: i18nText('settings', 'auto.memory_usage'),
        type: 'line' as const,
        smooth: true,
        showSymbol: false,
        connectNulls: false,
        data: points.map((point) => point.environmentMemoryUsagePercent)
      }
    ];
  }
  if (kind === 'process_memory') {
    return [
      {
        name: i18nText('settings', 'auto.runtime_target_process_tree', {
          value1: targetLabel
        }),
        type: 'line' as const,
        smooth: true,
        showSymbol: false,
        connectNulls: false,
        data: points.map((point) => megabytes(point.targetRelatedProcessBytes))
      },
      {
        name: i18nText('settings', 'auto.runtime_target_root_process_rss', {
          value1: targetLabel
        }),
        type: 'line' as const,
        smooth: true,
        showSymbol: false,
        connectNulls: false,
        lineStyle: { type: 'dashed' as const },
        data: points.map((point) => megabytes(point.rootProcessBytes))
      }
    ];
  }
  if (kind === 'disk_io') {
    return [
      {
        name: i18nText('settings', 'auto.read_rate'),
        type: 'line' as const,
        smooth: true,
        showSymbol: false,
        connectNulls: false,
        data: points.map((point) =>
          kilobytesPerSecond(point.diskReadBytesPerSecond)
        )
      },
      {
        name: i18nText('settings', 'auto.written_rate'),
        type: 'line' as const,
        smooth: true,
        showSymbol: false,
        connectNulls: false,
        lineStyle: { type: 'dashed' as const },
        data: points.map((point) =>
          kilobytesPerSecond(point.diskWrittenBytesPerSecond)
        )
      }
    ];
  }
  return [
    {
      name: i18nText('settings', 'auto.received_rate'),
      type: 'line' as const,
      smooth: true,
      showSymbol: false,
      connectNulls: false,
      data: points.map((point) =>
        kilobytesPerSecond(point.networkReceivedBytesPerSecond)
      )
    },
    {
      name: i18nText('settings', 'auto.transmitted_rate'),
      type: 'line' as const,
      smooth: true,
      showSymbol: false,
      connectNulls: false,
      lineStyle: { type: 'dashed' as const },
      data: points.map((point) =>
        kilobytesPerSecond(point.networkTransmittedBytesPerSecond)
      )
    }
  ];
}

export function RuntimeMetricsChart({
  kind,
  points,
  targetLabel
}: {
  kind: RuntimeMetricKind;
  points: RuntimeMetricPoint[];
  targetLabel: string;
}) {
  const { token } = theme.useToken();
  const option = useMemo<EChartOption>(() => {
    const percentage = kind === 'cpu' || kind === 'environment_memory';
    return {
      animation: false,
      color: [token.colorPrimary, '#4f7cff', '#7b8982'],
      tooltip: { trigger: 'axis' },
      legend: {
        top: 0,
        left: 0,
        itemWidth: 18,
        itemHeight: 3,
        textStyle: { color: '#55645d', fontSize: 12 }
      },
      grid: { top: 44, right: 20, bottom: 28, left: 56 },
      xAxis: {
        type: 'category',
        boundaryGap: false,
        data: points.map((point) => timeLabel(point.capturedAt)),
        axisLine: { lineStyle: { color: '#d5ddd8' } },
        axisTick: { show: false },
        axisLabel: { color: '#7b8982', fontSize: 11 }
      },
      yAxis: {
        type: 'value',
        name: percentage ? '%' : kind === 'process_memory' ? 'MB' : 'KB/s',
        min: 0,
        ...(percentage ? { max: 100 } : {}),
        nameTextStyle: { color: '#7b8982', fontSize: 11 },
        axisLabel: { color: '#7b8982', fontSize: 11 },
        splitLine: { lineStyle: { color: '#e8edea' } }
      },
      series: seriesFor(kind, points, targetLabel)
    };
  }, [kind, points, targetLabel, token.colorPrimary]);

  const ariaLabel = i18nText('settings', 'auto.runtime_metrics_chart');
  const ResolvedSurface = resolvedChartSurface;
  if (ResolvedSurface) {
    return (
      <ResolvedSurface
        ariaLabel={ariaLabel}
        className="system-runtime-panel__chart"
        option={option}
        tooltipValueUnit={kind === 'process_memory' ? 'MB' : undefined}
        yAxisValueUnit={kind === 'process_memory' ? 'MB' : undefined}
      />
    );
  }

  return (
    <Suspense fallback={<div className="system-runtime-panel__chart" />}>
      <LazyChartSurface
        ariaLabel={ariaLabel}
        className="system-runtime-panel__chart"
        option={option}
        tooltipValueUnit={kind === 'process_memory' ? 'MB' : undefined}
        yAxisValueUnit={kind === 'process_memory' ? 'MB' : undefined}
      />
    </Suspense>
  );
}
