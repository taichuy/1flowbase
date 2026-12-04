import { useLayoutEffect } from 'react';
import { useAuthLocale } from '../features/auth/lib/auth-i18n';
import { PublicRouterProvider } from './public-router';

export function AnonymousAppRuntime() {
  const locale = useAuthLocale();
  useLayoutEffect(() => {
    document.documentElement.lang = locale.replace('_', '-');
  }, [locale]);
  return <PublicRouterProvider />;
}
