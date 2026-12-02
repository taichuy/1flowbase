/** Only root-relative router locations, including optional query and fragment. */
export function isInternalShellPath(value: unknown): value is string {
  if (
    typeof value !== 'string' ||
    !value.startsWith('/') ||
    value.startsWith('//') ||
    value !== value.trim() ||
    value.includes('\\') ||
    Array.from(value).some(
      (char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127
    )
  )
    return false;

  // Dot-segment normalization must not produce a protocol-relative pathname.
  return !new URL(value, 'https://shell.invalid').pathname.startsWith('//');
}
