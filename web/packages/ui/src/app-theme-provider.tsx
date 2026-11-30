import { App as AntdApp, ConfigProvider } from 'antd';
import { useLayoutEffect, useMemo, type PropsWithChildren } from 'react';

import {
  applyThemeCssVars,
  deriveSystemTheme,
  type SystemThemeSeed
} from './theme-derivation';

export * from './theme-derivation';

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
    <ConfigProvider theme={antdTheme}>
      <AntdApp>{children}</AntdApp>
    </ConfigProvider>
  );
}
