// One replaceable startup document per origin, never business query results.
// A disk hit is only a candidate for If-None-Match, not authorization to render.
export type SnapshotEntry<T = unknown> = { e: string; p: T };
type Stored = { keys: string[]; entry: SnapshotEntry };
export function snapshotKey(
  server: string,
  scope: string,
  locale: string,
  path: string
) {
  return `1fb:bs:${JSON.stringify([server, scope, locale])}:${path}`;
}

async function access(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore) => IDBRequest
): Promise<Stored | undefined> {
  try {
    if (!globalThis.indexedDB) return;
    return await new Promise<Stored | undefined>((resolve) => {
      const open = indexedDB.open('1flowbase-frontstage-startup', 1);
      const miss = () => resolve(undefined);
      open.onupgradeneeded = () => open.result.createObjectStore('bootstrap');
      open.onerror = open.onblocked = miss;
      open.onsuccess = () => {
        const db = open.result;
        try {
          const tx = db.transaction('bootstrap', mode);
          const request = run(tx.objectStore('bootstrap'));
          tx.oncomplete = () => resolve(request.result);
          tx.onabort = miss;
        } catch {
          miss();
        } finally {
          db.close();
        }
      };
    });
  } catch {
    return undefined;
  }
}
export async function readSnapshot(key: string) {
  const value = await access('readonly', (s) => s.get('landing'));
  if (
    Array.isArray(value?.keys) &&
    value.keys.includes(key) &&
    typeof value.entry?.e === 'string' &&
    value.entry.e &&
    !/[\r\n]/.test(value.entry.e) &&
    Array.isArray((value.entry.p as { pages?: unknown })?.pages)
  )
    return value.entry;
  return undefined;
}
export async function saveSnapshot(
  key: string,
  entry: SnapshotEntry,
  aliases: string[] = []
) {
  await access('readwrite', (s) =>
    s.put({ keys: [key, ...aliases], entry }, 'landing')
  );
}
export async function clearSnapshot() {
  await access('readwrite', (s) => s.clear());
}
