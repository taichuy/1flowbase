const test = require('node:test');
const assert = require('node:assert/strict');
const { review } = require('../visual-semantics');

test('detect repeated breadcrumb destinations only in adjacent headings', () => {
  assert.deepEqual(
    review({
      pairs: [
        ['Project A', ' Project   A '],
        ['Admin', 'Admin settings']
      ],
      switches: []
    }),
    [{ code: 'repeated-destination', index: 0 }]
  );
});
test('an accessible name alone is not a visible switch label; hidden text is not reported', () => {
  const result = review({
    pairs: [],
    switches: [
      { hasName: true, hasLabel: false },
      { hasName: true, hasLabel: true },
      { hasName: false, hasLabel: false }
    ]
  });
  assert.deepEqual(result, [
    { code: 'switch-context-not-visible', index: 0 },
    { code: 'switch-context-not-visible', index: 2 }
  ]);
});
