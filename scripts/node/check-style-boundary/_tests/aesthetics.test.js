const test = require('node:test');
const assert = require('node:assert/strict');
const { summarize, compare } = require('../aesthetics');

const sample = {
  heights: [40, 40],
  fonts: ['12', '16'],
  completeRows: 2,
  controls: ['open', 'edit'],
  overflow: 0,
  firstActionVisible: true
};
test('regularity and entropy are scale and repetition invariant; one row has no spread estimate', () => {
  const result = summarize(sample);
  assert.equal(result.heightCV, 0);
  assert.equal(result.fontEntropyBits, 1);
  assert.equal(summarize({ ...sample, heights: [40] }).heightCV, null);
  assert.equal(
    summarize({ ...sample, heights: [30, 60] }).heightCV,
    summarize({ ...sample, heights: [60, 120] }).heightCV
  );
  assert.equal(
    summarize({ ...sample, fonts: [...sample.fonts, ...sample.fonts] })
      .fontEntropyBits,
    1
  );
});
test('action obstruction and unexpected overflow block independently of visual changes', () => {
  const base = summarize(sample);
  const result = compare(
    base,
    summarize({
      ...sample,
      completeRows: 3,
      overflow: 8,
      firstActionVisible: false,
      controls: ['edit', 'open']
    })
  );
  assert.deepEqual(result.failures, [
    'unexpected horizontal overflow',
    'first row action obscured'
  ]);
  assert.equal(result.advisories.length, 1);
  assert.equal(result.delta.completeRows, 1);
  assert.deepEqual(compare(base, { ...base, completeRows: 1 }).failures, []);
});

test('appearance and control signature differences prompt review without blocking', () => {
  const base = summarize(sample);
  const result = compare(base, {
    ...base,
    controlSignature: 'merged-navigation',
    headerMatchesSurface: false,
    headingGaps: [10, 16]
  });
  assert.deepEqual(result.failures, []);
  assert.deepEqual(result.advisories, [
    'control sequence changed; verify data and permissions',
    'table header differs from surface',
    'heading gaps differ: 10px / 16px'
  ]);
});

test('missing or equal spacing and measurement deltas alone do not require review', () => {
  const base = summarize(sample);
  for (const headingGaps of [null, [0, 0], [16, 16]]) {
    const result = compare(base, {
      ...base, headerMatchesSurface: null, headingGaps, completeRows: 1
    });
    assert.deepEqual(result.advisories, []);
    assert.deepEqual(result.failures, []);
    assert.equal(result.delta.completeRows, -1);
  }
});
