// React error boundaries do not catch callbacks invoked by a menu event. Drop a
// failing listener without interrupting other subscribers (or the account menu).
function deliver(handler: () => void, handlers: Set<() => void>) {
  try {
    void Promise.resolve(handler()).catch(() => handlers.delete(handler));
  } catch {
    handlers.delete(handler);
  }
}

/** The menu may be usable before a published document finishes compiling. */
export function createTriggerChannel() {
  const subscriptions = new Map<string, Set<() => void>>();
  const pending = new Set<string>();
  return {
    trigger(surfaceId: string) {
      const handlers = subscriptions.get(surfaceId);
      if (!handlers?.size) pending.add(surfaceId);
      else for (const handler of [...handlers]) deliver(handler, handlers);
    },
    subscribe(surfaceId: string, handler: () => void) {
      const handlers = subscriptions.get(surfaceId) ?? new Set();
      handlers.add(handler);
      subscriptions.set(surfaceId, handlers);
      if (pending.delete(surfaceId)) deliver(handler, handlers);
      return () => {
        handlers.delete(handler);
        if (!handlers.size) subscriptions.delete(surfaceId);
      };
    }
  };
}
