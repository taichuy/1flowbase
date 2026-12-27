import { createContext, useContext, useEffect, useRef } from 'react';
import { useMutationState, useQuery } from '@tanstack/react-query';
import { useAuthStore } from '../../../state/auth-store';
import { selectNavigationQueryScope } from '../../../state/navigation-query-scope';
import { fetchSettingsActiveTasks } from '../api/extensions/extensions';

type Activity = { catalog_id: string; task_kind: string };
export const ExtensionActivity = createContext<ReadonlyMap<string, string>>(
  new Map()
);
export function useFamilyActivity(catalogId: string) {
  return useContext(ExtensionActivity).get(catalogId);
}
export function usePluginMutationKey() {
  return [
    'extension-lifecycle',
    useAuthStore(selectNavigationQueryScope)
  ] as const;
}

// Pending requests provide immediate feedback, including before admission. Only the
// node knows whether an operation survived a reload or an interrupted HTTP request.
export function useExtensionActivity(
  refresh: () => Promise<void>,
  activeOperationKey: string | null
) {
  const mutationKey = usePluginMutationKey();
  const local = useMutationState({
    filters: { mutationKey, status: 'pending' },
    select: (mutation) => mutation.state.variables as Activity
  });
  const remote = useQuery({
    queryKey: ['settings', 'extension-center', 'active-tasks', mutationKey[1]],
    queryFn: fetchSettingsActiveTasks,
    refetchOnMount: 'always',
    refetchInterval: (query) =>
      Object.keys(query.state.data ?? {}).length ? 1500 : false,
    retry: 1
  });
  const previous = useRef(remote.data);
  useEffect(() => {
    if (!remote.data) return;
    const ended = Object.keys(previous.current ?? {}).some(
      (id) => !remote.data[id]
    );
    previous.current = remote.data;
    if (ended) void refresh();
  }, [remote.data, refresh]);
  const tasks = new Map(Object.entries(remote.data ?? {}));
  if (activeOperationKey) tasks.set(activeOperationKey, 'install');
  for (const { catalog_id, task_kind } of local)
    tasks.set(catalog_id, task_kind);
  return tasks;
}
