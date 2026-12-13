import {
  fetchRecordCapabilities,
  requestManagedService,
  openManagedServiceStream,
  type ManagedServiceStreamOptions,
  type ManagedServiceRequest
} from '@1flowbase/api-client';
import { notifySystemMetadataChanged } from '../../../../../shared/api/system-metadata-seed';
import { useAuthStore } from '../../../../../state/auth-store';

import { selectNavigationQueryScope } from '../../../../../state/navigation-query-scope';

const prefix = '1fb:ps:';
const serviceRoot = (path: string) => /^(?:\/api\/console\/managed-services\/[^/?]+)/.exec(path)?.[0] ?? path;
type Bucket = { entries: Map<string, { value: unknown; updatedAt: number }>; flights: Map<string, Promise<unknown>> };
const services = new Map<string, Bucket>();
function bucket(root: string): Bucket {
  let current = services.get(root);
  if (!current) {
    current = { entries: new Map(), flights: new Map() };
    services.set(root, current);
  }
  return current;
}
function purgeStorage(matches: (key: string) => boolean) {
  try {
    for (const key of Object.keys(sessionStorage)) if (matches(key)) sessionStorage.removeItem(key);
  } catch { /* Storage is optional. */ }
}
let scope = selectNavigationQueryScope(useAuthStore.getState());
useAuthStore.subscribe((state) => {
  const next = selectNavigationQueryScope(state);
  if (state.sessionStatus !== 'authenticated' || next !== scope) {
    services.clear();
    purgeStorage(key => key.startsWith(prefix));
  }
  scope = next;
});

export function peekCachedResponse<T = unknown>({ path }: Pick<ManagedServiceRequest, 'path'>): T | undefined {
  if (useAuthStore.getState().sessionStatus !== 'authenticated') return undefined;
  const { entries } = bucket(serviceRoot(path));
  if (!entries.has(path)) {
    try {
      const raw = sessionStorage.getItem(`${prefix}${scope}:${path}`);
      if (raw !== null) entries.set(path, { value: JSON.parse(raw), updatedAt: 0 });
    } catch { /* Ignore unavailable or malformed snapshot. */ }
  }
  return entries.get(path)?.value as T | undefined;
}
function write(current: Bucket, path: string, value: unknown) {
  current.entries.set(path, { value, updatedAt: Date.now() });
  try {
    if (value !== undefined) sessionStorage.setItem(`${prefix}${scope}:${path}`, JSON.stringify(value));
    else sessionStorage.removeItem(`${prefix}${scope}:${path}`);
  } catch { /* Memory remains usable. */ }
}

export async function request<T = unknown>(options: ManagedServiceRequest & { cache?: 'no-store' }): Promise<T> {
  const { path, method = 'GET', signal } = options;
  const { csrfToken, sessionStatus } = useAuthStore.getState();
  if (sessionStatus !== 'authenticated' || (method === 'GET' && (options.cache === 'no-store' || options.body !== undefined))) {
    return requestManagedService<T>(options, csrfToken);
  }
  const root = serviceRoot(path);
  const current = bucket(root);
  if (method === 'GET') {
    const entry = current.entries.get(path);
    if (entry && Date.now() - entry.updatedAt < 30_000) return entry.value as T;
    const pending = !signal && current.flights.get(path);
    if (pending) return pending as Promise<T>;
    const flight = requestManagedService<T>(options, csrfToken).then(result => {
      if (!signal?.aborted && services.get(root) === current) write(current, path, result);
      return result;
    });
    if (!signal) {
      current.flights.set(path, flight);
      return flight.finally(() => current.flights.delete(path));
    }
    return flight;
  }
  const owner = scope;
  const result = await requestManagedService<T>(options, csrfToken);
  if (owner !== scope || useAuthStore.getState().sessionStatus !== 'authenticated') return result;
  services.delete(root);
  const base = `${prefix}${scope}:`;
  purgeStorage(key => key.startsWith(base) && serviceRoot(key.slice(base.length)) === root);
  if (method === 'PUT' && !path.includes('?') && result != null) write(bucket(root), path, result);
  if (path.startsWith('/api/console/managed-services/commercial-license/')) notifySystemMetadataChanged();
  return result;
}
request.peek = peekCachedResponse;

export function openStream(options: ManagedServiceStreamOptions) {
  return openManagedServiceStream(options, useAuthStore.getState().csrfToken);
}

export { RecordPermissionEditor } from '../../../../settings/components/record-permissions/RecordPermissionEditor';
export type { RecordPermissionCapabilities } from '@1flowbase/api-client';
export type { RecordPermissionEditorProps } from '../../../../settings/components/record-permissions/RecordPermissionEditor';

/** Capabilities are always evaluated by the host for the current caller. */
export function getRecordCapabilities(
  pluginCode: string,
  resourceCode: string,
  recordIds: string[],
  signal?: AbortSignal
) {
  return fetchRecordCapabilities(
    {
      plugin_code: pluginCode,
      resource_code: resourceCode,
      record_ids: recordIds
    },
    useAuthStore.getState().csrfToken,
    undefined,
    signal
  );
}
