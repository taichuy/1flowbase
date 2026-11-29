export function appendChartSample<T extends { captured_at: number }>(
  samples: T[],
  sample: T
) {
  if (samples.at(-1)?.captured_at === sample.captured_at) return samples;
  return [
    ...samples.filter(
      (point) => point.captured_at >= sample.captured_at - 30 * 60 * 1000
    ),
    sample
  ].slice(-361);
}
