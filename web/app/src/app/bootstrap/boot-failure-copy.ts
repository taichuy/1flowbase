import { getInitialAppLocale } from '../../shared/i18n/initial-locale';
import {
  matchesDevModuleGraphError,
  matchesModuleLoadError
} from './dev-module-recovery';

// Both startup fallbacks render before the app's translation provider is available.
export function bootFailureCopy(error: unknown) {
  const lang = document.documentElement.lang;
  const fallback = /^zh(?:-|$)/i.test(lang && lang !== 'en' ? lang : navigator.language) ? 'zh_Hans' : 'en_US';
  const locale = getInitialAppLocale([fallback]);
  const language = locale.replace('_', '-');
  const zh = locale === 'zh_Hans';
  const retry = zh ? '重新加载' : 'Reload';

  if (import.meta.env.DEV && matchesDevModuleGraphError(error)) {
    return {
      language,
      title: zh ? '应用模块加载失败' : 'Application module failed to load',
      detail: zh
        ? '开发依赖图已失效，请重新加载当前 generation。'
        : 'The development module graph is out of date. Reload the current generation.',
      retry
    };
  }
  return {
    language,
    title: matchesModuleLoadError(error)
      ? zh ? '页面资源加载失败' : 'Page resources failed to load'
      : zh ? '页面加载异常' : 'Something went wrong',
    detail: zh ? '请重新加载页面。' : 'Please reload the page.',
    retry
  };
}
