import { expect, test } from 'vitest';
import { ApiClientError } from '@1flowbase/api-client';
import { extensionOperationErrorText } from '../extension-operation-error';

test.each([
  ['permission_denied', 'auto.extension_operation_permission_denied'],
  [
    'console_operation_permission_denied',
    'auto.extension_operation_permission_denied'
  ],
  [
    'contribution_permission_not_delegable',
    'auto.extension_capability_not_supported'
  ],
  [
    'managed_activation_not_configured',
    'auto.extension_activation_unavailable'
  ],
  [
    'managed_contribution_authorization_required',
    'auto.extension_contribution_authorization_required'
  ],
  [
    'managed_archive_identity_conflict',
    'auto.extension_archive_identity_conflict'
  ]
])('explains the actionable failure %s', (code, key) => {
  expect(
    extensionOperationErrorText(
      new ApiClientError({ status: 409, code, message: 'conflict' }),
      (value) => value
    )
  ).toBe(key);
});

test('preserves the server reason for errors without a localized explanation', () => {
  expect(
    extensionOperationErrorText(
      new ApiClientError({
        status: 400,
        code: 'plugin_runtime_target_mismatch',
        message: 'linux-arm64 is incompatible with linux-amd64'
      }),
      (value) => value
    )
  ).toBe('linux-arm64 is incompatible with linux-amd64');
});

test.each([
  [409, 'extension_active_task', 'extension_market.busy'],
  [500, '500', 'auto.extension_operation_failed'],
  [504, '504', 'extension_market.checking_status']
] as const)(
  'handles %s without exposing proxy or host diagnostics',
  (status, code, key) => {
    const error = new ApiClientError({
      status,
      code,
      message: 'internal failure'
    });
    expect(extensionOperationErrorText(error, (value) => value)).toBe(key);
  }
);
