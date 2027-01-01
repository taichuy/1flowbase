import { installHostControl } from './shared/surface/host-control';
import { installMobileBridge } from './shared/surface/mobile-bridge';
import { discardDocumentScene } from './features/auth/components/hero/document-motion';
import { startLoginEntryDiscovery } from './features/auth/api/login-entry-discovery';
import { startAuthSessionDiscovery } from './features/auth/api/auth-session-discovery';
import { bootFailureCopy } from './app/bootstrap/boot-failure-copy';
import {
  recoverDevModuleGraph,
  resetDevModuleRecovery
} from './app/bootstrap/dev-module-recovery';

const disposeControl = installHostControl(window);
import.meta.hot?.dispose(disposeControl);
const disposeMobileBridge = installMobileBridge(window);
import.meta.hot?.dispose(disposeMobileBridge);

void import('./shared/theme/theme-cache')
  .then(({ hydrateThemeFromCache }) => hydrateThemeFromCache())
  .catch(() => undefined);

// A later source edit gets a new recovery attempt, but a reload alone does not.
if (import.meta.hot) {
  import.meta.hot.on('vite:beforeUpdate', resetDevModuleRecovery);
}

function renderBootFailure(error: unknown) {
  console.error('[1flowbase-bootstrap] application startup failed', error);
  if (import.meta.env.DEV && recoverDevModuleGraph(error)) return;
  discardDocumentScene();
  const { language, title, detail, retry } = bootFailureCopy(error);
  const root = document.getElementById('root');
  if (!root) throw new Error('application root is missing');
  document.documentElement.lang = language;
  root.innerHTML =
    '<div class="application-bootstrap-failure" role="alert"><strong></strong><span></span><button type="button"></button></div>';
  const [heading, description, button] = root.firstElementChild!.children;
  heading.textContent = title;
  description.textContent = detail;
  button.textContent = retry;
  (button as HTMLButtonElement).onclick = () => {
    if (import.meta.env.DEV) resetDevModuleRecovery();
    location.reload();
  };
}

const sessionFlight = startAuthSessionDiscovery();
const hasFastStartScene =
  typeof document !== 'undefined' &&
  document.getElementById('sign-in-document-scene') !== null;

if (/^\/sign-in\/?$/.test(location.pathname) || hasFastStartScene) {
  // Prepare the route in parallel. Session discovery alone decides whether it mounts.
  void import('./app/AnonymousAppRuntime').catch(() => undefined);
  startLoginEntryDiscovery();
} else {
  void sessionFlight
    .then((discovery) => {
      if (
        discovery.status !== 'authenticated' &&
        !/^\/mcp\/authorize\/?$/.test(location.pathname)
      ) {
        void import('./app/AnonymousAppRuntime').catch(() => undefined);
        startLoginEntryDiscovery();
      }
    })
    .catch(() => undefined);
}

void import('./main').catch(renderBootFailure);
