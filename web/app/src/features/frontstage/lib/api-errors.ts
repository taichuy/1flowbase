export function isForbiddenResponseError(error: unknown): boolean {
  return (
    error !== null &&
    typeof error === 'object' &&
    'status' in error &&
    error.status === 403
  );
}

export function isNotFoundResponseError(error: unknown): boolean {
  return (
    error !== null &&
    typeof error === 'object' &&
    'status' in error &&
    error.status === 404
  );
}

/** Keep snapshots only for transport/server failures, never an access denial. */
export function isTemporaryReadFailure(error: unknown) {
  if (
    error instanceof TypeError ||
    (error instanceof Error && error.name === 'TimeoutError')
  )
    return true;
  if (!error || typeof error !== 'object' || !('status' in error)) return false;
  return (
    error.status === 408 ||
    (typeof error.status === 'number' &&
      error.status >= 500 &&
      error.status < 600)
  );
}
