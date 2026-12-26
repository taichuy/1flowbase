import { createContext, useContext, useEffect, useRef } from 'react';
import { useMutationState, useQuery } from '@tanstack/react-query';
import { Space } from 'antd';
import LoadingOutlined from '@ant-design/icons/es/icons/LoadingOutlined';
import { useTranslation } from 'react-i18next';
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

export function RecoveringOperations() {
  const tasks = useContext(ExtensionActivity);
  return (
    <Space orientation="vertical" size="small">
      {Array.from(tasks, ([id, kind]) => (
        <Space key={id} wrap>
          <span>{id.replace(/^[^:]+:/, '@')}</span>
          <ExtensionProgress kind={kind} />
        </Space>
      ))}
    </Space>
  );
}

export function ExtensionProgress({ kind }: { kind: string }) {
  const { t } = useTranslation('settings');
  const labels: Record<string, string> = {
    enable: t('extension_market.enabling'),
    disable: t('extension_market.disabling'),
    switch_version: t('extension_market.switching'),
    upgrade: t('extension_market.upgrading'),
    uninstall: t('extension_market.removing'),
    install: t('extension_market.installing')
  };
  return (
    <span role="status">
      <Space size={6}>
        <LoadingOutlined spin aria-hidden="true" />
        {labels[kind]}
      </Space>
    </span>
  );
}
