export function runtimeActivity() {
  return {
    meta: {
      application_id: 'app-1',
      scope: 'current_instance',
      storage: 'memory',
      instance_started_at: '2026-05-30T00:00:00Z',
      snapshot_at: '2026-05-30T00:01:00Z'
    },
    active: {
      total: 6,
      http_requests: 1,
      sse_connections: 2,
      websocket_connections: 0,
      application_executions: 1,
      tool_calls: 1,
      model_requests: 1,
      waiting: null
    },
    peaks: {
      process_peak_concurrency: 9,
      recent_peak_concurrency: 6
    },
    rolling_minute: {
      completed: 20,
      failed: 2,
      cancelled: 1,
      disconnected: 3
    },
    windows: {
      one_minute: {
        window_seconds: 60,
        completed: 20,
        failed: 2,
        cancelled: 1,
        disconnected: 3,
        peak_concurrency: 6,
        failure_rate: 0.087,
        disconnect_rate: 0.12,
        throughput_per_minute: 20
      },
      five_minutes: {
        window_seconds: 300,
        completed: 80,
        failed: 3,
        cancelled: 1,
        disconnected: 4,
        peak_concurrency: 6,
        failure_rate: 0.036,
        disconnect_rate: 0.046,
        throughput_per_minute: 16
      },
      fifteen_minutes: {
        window_seconds: 900,
        completed: 210,
        failed: 4,
        cancelled: 1,
        disconnected: 5,
        peak_concurrency: 9,
        failure_rate: 0.019,
        disconnect_rate: 0.023,
        throughput_per_minute: 14
      }
    },
    health: {
      state: 'slow',
      failure_rate_1m: 0.087,
      failure_rate_5m: 0.036,
      failure_rate_15m: 0.019,
      disconnect_rate_5m: 0.046,
      slow_ratio: 1,
      active_pressure: 1,
      throughput_5m_per_minute: 16,
      throughput_15m_per_minute: 14,
      throughput_trend: 'rising',
      failure_trend: 0.017
    },
    age_distribution: {
      under_5s: 3,
      from_5s_to_30s: 2,
      from_30s_to_120s: 1,
      over_120s: 0
    },
    long_connection_age_distribution: {
      under_5s: 1,
      from_5s_to_30s: 1,
      from_30s_to_120s: 0,
      over_120s: 0
    },
    pressure: {
      slow_active_executions: 1,
      execution_slots_used: null,
      execution_slots_limit: null
    },
    resources: {
      process_rss_bytes: null
    }
  };
}
