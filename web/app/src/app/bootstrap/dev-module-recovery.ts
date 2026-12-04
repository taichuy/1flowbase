const DEV_GENERATION_META_NAME = '1flowbase-dev-generation';
const DEV_RELOAD_PREFIX = '1flowbase.dev-runtime.reload';

export function currentDevGeneration() {
  if (!import.meta.env.DEV) return 'unknown';
  return (
    document
      .querySelector(`meta[name="${DEV_GENERATION_META_NAME}"]`)
      ?.getAttribute('content') || 'unknown'
  );
}

function reloadKey() {
  return `${DEV_RELOAD_PREFIX}:${currentDevGeneration()}`;
}

export function resetDevModuleRecovery() {
  if (!import.meta.env.DEV) return;
  try {
    sessionStorage.removeItem(reloadKey());
  } catch {
    // Storage can be disabled; manual reload must still work.
  }
}

export function matchesModuleLoadError(error: unknown): boolean {
  return /dynamically imported module|importing a module script failed|chunkloaderror|loading (?:css )?chunk .+ failed/iu.test(
    String(error)
  );
}

export function matchesDevModuleGraphError(error: unknown): boolean {
  if (!import.meta.env.DEV) return false;
  const message = error instanceof Error ? error.message : String(error);
  return (
    matchesModuleLoadError(error) ||
    /does not provide an export|outdated optimize dep/iu.test(message)
  );
}

export function recoverDevModuleGraph(error: unknown): boolean {
  if (!import.meta.env.DEV || !matchesDevModuleGraphError(error)) return false;

  // Share the budget across bootstrap, React and router boundaries, including
  // across reloads. React.lazy caches rejected imports until the page reloads.
  try {
    const key = reloadKey();
    if (sessionStorage.getItem(key) === 'attempted') return false;
    sessionStorage.setItem(key, 'attempted');
  } catch {
    // Without a persistent budget an automatic reload could loop forever.
    return false;
  }
  window.location.reload();
  return true;
}
