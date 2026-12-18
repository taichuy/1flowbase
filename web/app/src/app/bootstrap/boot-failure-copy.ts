import { getInitialAppLocale } from '../../shared/i18n/initial-locale';
import {
  matchesDevModuleGraphError,
  matchesModuleLoadError
} from './dev-module-recovery';

// Both startup fallbacks render before the app's translation provider is available.
export function bootFailureCopy(error: unknown) {
  const lang = document.documentElement.lang;
  const fallback = /^zh(?:-|$)/i.test(
    lang && lang !== 'en' ? lang : navigator.language
  )
    ? 'zh_Hans'
    : 'en_US';
  const locale = getInitialAppLocale([fallback]);
  const language = locale.replace('_', '-');
  const zh = locale === 'zh_Hans';
  const retry = zh ? '重新加载' : 'Reload';

  if (
    import.meta.env.DEV &&
    !matchesModuleLoadError(error) &&
    matchesDevModuleGraphError(error)
  ) {
    return {
      language,
      title: zh ? '应用模块加载失败' : 'Application module failed to load',
      detail: zh
        ? '开发依赖图已失效或模块导出不匹配，请重新加载页面。'
        : 'Development dependencies or exports may be out of date. Reload the page.',
      retry
    };
  }
  if (import.meta.env.DEV && matchesModuleLoadError(error)) {
    return {
      language,
      title: zh ? '页面资源加载失败' : 'Page resources failed to load',
      detail: zh
        ? '未能加载页面模块，请检查网络和开发服务。重新加载前请保存其他页面的修改。'
        : 'Check the network and development server. Save any other changes before reloading.',
      retry
    };
  }
  return {
    language,
    title: matchesModuleLoadError(error)
      ? zh
        ? '页面资源加载失败'
        : 'Page resources failed to load'
      : zh
        ? '页面加载异常'
        : 'Something went wrong',
    detail: zh ? '请重新加载页面。' : 'Please reload the page.',
    retry
  };
}
