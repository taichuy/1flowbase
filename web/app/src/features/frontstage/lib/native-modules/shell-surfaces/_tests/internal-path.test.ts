import { describe, expect, it } from 'vitest';

import { isInternalShellPath } from '../internal-path';

describe('shell navigation path boundary', () => {
  it.each(['/', '/settings', '/frontstage?a=1#tab', '/me?q=a%20b'])(
    'accepts root-relative application location %j',
    (path) => expect(isInternalShellPath(path)).toBe(true)
  );

  it.each([
    null,
    {},
    '',
    'relative',
    '//example.com',
    '/\\example.com',
    'https://example.com',
    'javascript:void(0)',
    '/\n/example.com',
    ' /settings',
    '/settings\u0000',
    '/a/..//example.com'
  ])('rejects ambiguous or external location %j', (path) => {
    expect(isInternalShellPath(path)).toBe(false);
  });
});
