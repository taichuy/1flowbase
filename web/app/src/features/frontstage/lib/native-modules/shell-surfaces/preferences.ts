import { useCallback } from 'react';

import { patchUserPreferences } from '../../../../../shared/user-preferences/user-preferences';
import { useAuthStore } from '../../../../../state/auth-store';

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function readNamespace(
  meta: Record<string, unknown> | undefined,
  namespace: string
) {
  const extensions = meta?.shell_extensions;
  if (!isRecord(extensions) || !Object.hasOwn(extensions, namespace))
    return null;
  const value = extensions[namespace];
  return isRecord(value) ? value : null;
}

// PATCH returns a complete me snapshot. Serialize shell writes so overlapping edits
// read the last confirmed namespace, not the snapshot from the render that queued them.
let pending = Promise.resolve();
export function useShellPreferences<T extends Record<string, unknown>>(
  namespace: string
) {
  const actor = useAuthStore((state) => state.actor);
  const me = useAuthStore((state) => state.me);
  const authenticated = useAuthStore(
    (state) => state.sessionStatus === 'authenticated'
  );
  const ready =
    authenticated && actor !== null && me !== null && actor.id === me.id;
  const patch = useCallback(
    async (partial: Partial<T>): Promise<void> => {
      if (!ready || !namespace.trim() || !isRecord(partial))
        throw new Error('Shell preferences unavailable');
      const write = pending.then(async () => {
        const state = useAuthStore.getState();
        if (
          state.actor !== actor ||
          state.sessionStatus !== 'authenticated' ||
          !state.csrfToken ||
          state.me?.id !== actor.id
        ) {
          throw new Error('Shell preferences session changed');
        }
        const next = { ...readNamespace(state.me.meta, namespace), ...partial };
        const saved = await patchUserPreferences(
          { shell_extensions: { [namespace]: next } },
          state.csrfToken
        );
        const current = useAuthStore.getState();
        if (
          current.actor !== actor ||
          current.csrfToken !== state.csrfToken ||
          saved.id !== actor.id
        ) {
          throw new Error('Shell preferences session changed');
        }
        current.setMe(saved);
      });
      pending = write.catch(() => {});
      return write;
    },
    [actor, namespace, ready]
  );
  return {
    ready,
    value: (ready ? readNamespace(me.meta, namespace) : null) as T | null,
    patch
  };
}
