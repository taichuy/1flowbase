import { notification as AntdNotification } from 'antd';
import { useNativeBlockNotification } from './use-native-block-notification';

function denyStaticNotification(method: string): never {
  throw new Error(
    `AntD static notification method '${method}' is unavailable in a native Block. Use App.useApp() or notification.useNotification().`
  );
}

export const NativeBlockNotification: typeof AntdNotification = {
  ...AntdNotification,
  config: () => denyStaticNotification('config'),
  destroy: () => denyStaticNotification('destroy'),
  error: () => denyStaticNotification('error'),
  info: () => denyStaticNotification('info'),
  open: () => denyStaticNotification('open'),
  success: () => denyStaticNotification('success'),
  useNotification: useNativeBlockNotification,
  warning: () => denyStaticNotification('warning')
};
