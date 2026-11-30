import { discardDocumentScene } from './features/auth/components/hero/document-motion';
import { startLoginEntryDiscovery } from './features/auth/api/login-entry-discovery';
import { startAuthSessionDiscovery } from './features/auth/api/auth-session-discovery';
import {
  currentDevGeneration,
  recoverDevModuleGraph,
  resetDevModuleRecovery
} from './app/bootstrap/dev-module-recovery';

void import('./shared/theme/theme-cache')
  .then(({ hydrateThemeFromCache }) => hydrateThemeFromCache())
  .catch(() => undefined);

// A later source edit gets a new recovery attempt, but a reload alone does not.
if (import.meta.hot) {
  import.meta.hot.on('vite:beforeUpdate', resetDevModuleRecovery);
}

function rootElement() {
  const root = document.getElementById('root');
  if (!root) throw new Error('application root is missing');
  return root;
}

function renderBootFailure(error: unknown) {
  console.error('[1flowbase-bootstrap] application module graph failed', error);
  if (recoverDevModuleGraph(error)) return;
  discardDocumentScene();
  const generation = currentDevGeneration();

  const root = rootElement();
  const alert = document.createElement('div');
  alert.className = 'application-bootstrap-failure';
  alert.setAttribute('role', 'alert');

  const title = document.createElement('strong');
  title.textContent = '开发应用启动失败';
  const detail = document.createElement('span');
  detail.textContent = `模块 generation ${generation.slice(0, 12)} 无法完成加载。`;
  const retry = document.createElement('button');
  retry.type = 'button';
  retry.textContent = '重新加载';
  retry.addEventListener('click', () => {
    resetDevModuleRecovery();
    window.location.reload();
  });
  alert.append(title, detail, retry);
  root.replaceChildren(alert);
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
        discovery.status === 'anonymous' &&
        !/^\/mcp\/authorize\/?$/.test(location.pathname)
      ) {
        void import('./app/AnonymousAppRuntime').catch(() => undefined);
        startLoginEntryDiscovery();
      }
    })
    .catch(() => undefined);
}

void import('./main').catch(renderBootFailure);
