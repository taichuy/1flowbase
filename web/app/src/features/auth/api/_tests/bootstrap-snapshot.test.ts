import { IDBFactory } from 'fake-indexeddb';
import { afterEach, expect, it, vi } from 'vitest';
import {
  readSnapshot,
  saveSnapshot,
  snapshotKey,
  clearSnapshot
} from '../bootstrap-snapshot';

afterEach(() => {
  vi.unstubAllGlobals();
});
it('only restores the last validated definition for the same server, scope, locale and route', async () => {
  vi.stubGlobal('indexedDB', new IDBFactory());
  const key = snapshotKey('server', 'scope', 'zh', '/a');
  const entry = { e: '"1"', p: { pages: [] } };
  await saveSnapshot(key, entry);
  expect(await readSnapshot(key)).toEqual(entry);
  for (const other of [
    snapshotKey('other', 'scope', 'zh', '/a'),
    snapshotKey('server', 'other', 'zh', '/a'),
    snapshotKey('server', 'scope', 'en', '/a'),
    snapshotKey('server', 'scope', 'zh', '/b')
  ])
    expect(await readSnapshot(other)).toBeUndefined();
  await clearSnapshot();
  expect(await readSnapshot(key)).toBeUndefined();
});
it('falls back to network if persistent storage is unavailable', async () => {
  vi.stubGlobal('indexedDB', undefined);
  expect(await readSnapshot('k')).toBeUndefined();
});
