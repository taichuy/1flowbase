import { ThinkingSpin } from './thinking-spin';
import { App as AntdApp, ConfigProvider, type ConfigProviderProps } from 'antd';
import { useLayoutEffect, useMemo, type PropsWithChildren } from 'react';

import {
  applyThemeCssVars,
  deriveSystemTheme,
  type SystemThemeSeed
} from './theme-derivation';

export * from './theme-derivation';

const defaultSpin: ConfigProviderProps['spin'] = {
  indicator: <ThinkingSpin />,
  // The shared indicator owns its caption; a custom indicator still owns its own description.
  styles: ({ props }) => props.indicator ? {} : { description: { display: 'none' } }
};

export function AppThemeProvider({
  children,
  themeSeed
}: PropsWithChildren<{
  themeSeed?: SystemThemeSeed | null;
}>) {
  const { antdTheme, cssVars } = useMemo(
    () => deriveSystemTheme(themeSeed),
    [themeSeed]
  );
  useLayoutEffect(() => applyThemeCssVars(cssVars), [cssVars]);
  return (
    <ConfigProvider theme={antdTheme} spin={defaultSpin}>
      <AntdApp>{children}</AntdApp>
    </ConfigProvider>
  );
}
