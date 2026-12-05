import { notification as AntdNotification } from 'antd';
import { useLayoutEffect } from 'react';

import { useNativeBlockSurface } from '../native-block-surface-context';

type NotificationHookConfig = Parameters<
  typeof AntdNotification.useNotification
>[0];
type NotificationHookResult = ReturnType<
  typeof AntdNotification.useNotification
>;

export function useNativeBlockNotification(
  config?: NotificationHookConfig
): NotificationHookResult {
  const surface = useNativeBlockSurface();
  const [api, holder] = AntdNotification.useNotification(config);

  useLayoutEffect(() => {
    if (!surface) return;
    const unregister = surface.registerEffectResource({
      invalidate: () => api.destroy(),
      dispose: () => api.destroy()
    });
    return () => {
      unregister();
      api.destroy();
    };
  }, [api, surface]);

  return [api, holder];
}
