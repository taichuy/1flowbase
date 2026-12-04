import { getInitialAppLocale } from '../../../../shared/i18n/initial-locale';

// Also used by the document before React or a translation provider mounts.
export function anonymousLoadingLabel(locale = getInitialAppLocale()) {
  return locale === 'zh_Hans' ? '正在加载' : 'thinking';
}

export function localizeDocumentLoader(root: ParentNode) {
  const status = root.querySelector('[data-document-loader]');
  if (!status) return;
  const label = anonymousLoadingLabel();
  status.setAttribute('aria-label', label);
  const caption = status.querySelector('[data-loading-caption]');
  if (caption) caption.textContent = label;
}
