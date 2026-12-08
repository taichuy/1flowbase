import { lazy } from 'react';
import { ensureApplicationNamespaces } from '../../../../../shared/i18n/app-i18n';

export const UiCodeTemplateStudio = lazy(() =>
  Promise.all([
    import('../UiCodeTemplateStudio'),
    ensureApplicationNamespaces(['frontstage'])
  ]).then(([module]) => ({ default: module.UiCodeTemplateStudio }))
);
