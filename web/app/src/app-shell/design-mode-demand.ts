import { ensureApplicationNamespaces } from '../shared/i18n/app-i18n';

let topbarNavigationDesignerFlight:
  | Promise<typeof import('./TopbarNavigationDesigner')>
  | undefined;

function loadTopbarNavigationDesigner() {
  if (!topbarNavigationDesignerFlight) {
    const attempt = Promise.all([
      import('./TopbarNavigationDesigner'),
      ensureApplicationNamespaces(['frontstage'])
    ]).then(([module]) => module);
    topbarNavigationDesignerFlight = attempt;
    void attempt.catch(() => {
      if (topbarNavigationDesignerFlight === attempt) {
        topbarNavigationDesignerFlight = undefined;
      }
    });
  }
  return topbarNavigationDesignerFlight;
}

function preloadDesignModeDemand() {
  return loadTopbarNavigationDesigner().then(
    () => undefined,
    () => undefined
  );
}

export { loadTopbarNavigationDesigner, preloadDesignModeDemand };
