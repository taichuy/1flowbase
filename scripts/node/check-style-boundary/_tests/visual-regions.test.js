const test = require('node:test');
const assert = require('node:assert/strict');
const { analyze, compareRegions } = require('../visual-regions');

function fixture(color) {
  const data = [];
  for (let y = 0; y < 8; y++)
    for (let x = 0; x < 8; x++) data.push(...color(x, y), 255);
  return analyze(
    { width: 8, height: 8, data },
    { left: [-2, 0, 4, 8], hidden: [10, 0, 11, 1] }
  );
}
const white = [255, 255, 255],
  black = [0, 0, 0];
test('uniform surfaces: no invented center or competition, but a tint is measurable', () => {
  const a = fixture(() => white),
    b = fixture(() => black);
  assert.equal(a.viewport.center, null);
  assert.equal(a.viewport.edgeDensity, 0);
  assert.equal(a.viewport.effectiveZones, null);
  assert.equal(a.hidden, null);
  assert.deepEqual(a.left.bounds, [0, 0, 4, 8]);
  assert.ok(Math.abs(compareRegions(a, b).viewport.deltaEOK - 1) < 1e-6);
  assert.equal(compareRegions(a, a).viewport.deltaEOK, 0);
});
test('same amount of detail in opposite corners has different local centers', () => {
  const a = fixture((x, y) => (x === 1 && y === 1 ? black : white));
  const b = fixture((x, y) => (x === 6 && y === 6 ? black : white));
  assert.equal(a.viewport.edgeDensity, b.viewport.edgeDensity);
  assert.equal(a.viewport.effectiveZones, 1);
  assert.ok(a.viewport.center.every((n) => n < 0.5));
  assert.ok(b.viewport.center.every((n) => n > 0.5));
  assert.ok(compareRegions(a, b).viewport.zones[0] < 0);
  assert.ok(compareRegions(a, b).viewport.zones[3] > 0);
  assert.equal(b.left.edgeDensity, 0);
});
test('evenly distributed edges compete across four zones; absent regions are explicit', () => {
  const a = fixture((x, y) => ((x + y) % 2 ? black : white));
  assert.ok(Math.abs(a.viewport.effectiveZones - 4) < 1e-8);
  assert.equal(compareRegions({}, a).left.status, 'added');
  assert.equal(compareRegions(a, {}).left.status, 'removed');
});
test('independent color edges compete more than grayscale edges on the same grid', () => {
  const gray = fixture((x, y) => ((x + y) % 2 ? black : white));
  const color = fixture((x, y) => [(x % 2) * 255, (y % 2) * 255, 0]);
  assert.ok(gray.viewport.featureSpread < 1e-7);
  assert.ok(color.viewport.featureSpread > gray.viewport.featureSpread);
  assert.ok(compareRegions(gray, color).viewport.featureSpread > 0);
});

test('compressing whitespace increases local density even when viewport detail is unchanged', () => {
  const pixels = [];
  for (let y = 0; y < 8; y++)
    for (let x = 0; x < 8; x++) {
      pixels.push(...(x === 1 && (y === 1 || y === 4) ? black : white), 255);
    }
  const measure = (height) =>
    analyze(
      { width: 8, height: 8, data: pixels },
      { heading: [0, 0, 8, height] }
    );
  const delta = compareRegions(measure(8), measure(6));
  assert.equal(delta.viewport.edgeDensity, 0);
  assert.ok(delta.heading.edgeDensity > 0);
});
