import { existsSync, realpathSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, URL } from 'node:url';

import { oauthAwareApiProxy } from './vite/oauth-proxy.ts';

import react from '@vitejs/plugin-react';
import {
  defineConfig,
  loadEnv,
  searchForWorkspaceRoot,
  type Plugin
} from 'vite';

import { signInResourceHintsPlugin } from './build/sign-in-resource-hints.ts';
import { staticAssetCompressionPlugin } from './build/static-assets/compression.ts';
import { publicSignInPlugin } from './build/public-sign-in.ts';
import { nativeModuleDeclarationsPlugin } from './build/native-module-declarations.ts';
import {
  collectAntDesignEsModuleSources,
  nativeAntDesignEsModulesPlugin
} from './build/native-antd-es-modules.ts';
import {
  collectAntDesignIconModuleSources,
  nativeAntDesignIconsModulesPlugin
} from './build/native-ant-design-icons-modules.ts';
import {
  collectDndKitModuleSources,
  nativeDndKitModulesPlugin
} from './build/native-dnd-kit-modules.ts';
import { vditorAssetsPlugin } from './build/vditor-assets.ts';
import { pageTreeIconAssetsPlugin } from './build/page-tree-icon-assets.ts';
import {
  collectDayjsModuleSources,
  nativeDayjsModulesPlugin
} from './build/native-dayjs-modules.ts';
import { resolveProductionModulePreloadDependencies } from './build/production-module-preload.ts';
import {
  scenarioCodeSplitting,
  scenarioChunkManifestPlugin
} from './build/scenario-chunk-planner.ts';
import { FRONTSTAGE_NATIVE_REACT_RESOLVED_DECLARATION_SOURCES } from './src/features/frontstage/lib/native-modules/resolved-dependency-sources.ts';
import {
  DEV_CRITICAL_INTEROP_SPECIFIERS,
  devGenerationCacheDirectory,
  oneFlowbaseDevRuntimePlugin
} from './vite/dev-runtime.ts';

const reactDraggableBrowserDefines = {
  'process.env.DRAGGABLE_DEBUG': 'false'
};
const appRoot = fileURLToPath(new URL('.', import.meta.url));
const nativeAntDesignEsModuleSources = collectAntDesignEsModuleSources().map(
  ({ moduleSource }) => moduleSource
);
const devCriticalAntDesignModules = [
  'antd/es/alert',
  'antd/es/app',
  'antd/es/button',
  'antd/es/config-provider',
  'antd/es/input',
  'antd/es/skeleton',
  'antd/es/space',
  'antd/es/spin',
  'antd/es/theme',
  'antd/es/theme/themes/default',
  'antd/es/typography'
] as const;
const deferredNativeAntDesignEsModuleSources =
  nativeAntDesignEsModuleSources.filter(
    (moduleSource) =>
      !devCriticalAntDesignModules.includes(
        moduleSource as (typeof devCriticalAntDesignModules)[number]
      )
  );
const nativeAntDesignIconsModuleInventory = collectAntDesignIconModuleSources({
  projectRoot: appRoot
});
const nativeDndKitModuleInventory = collectDndKitModuleSources({
  projectRoot: appRoot
});
const nativeDndKitPackageRoots = [
  ...new Set(nativeDndKitModuleInventory.map(({ packageName }) => packageName))
];
const nativeDayjsModuleInventory = collectDayjsModuleSources({
  projectRoot: appRoot
});
const nativeDayjsDeclarationSources = nativeDayjsModuleInventory
  .filter(({ hasDeclaration }) => hasDeclaration)
  .map(({ moduleSource }) => moduleSource);

function parseAllowedHosts(value?: string) {
  const hosts = String(value || '')
    .split(',')
    .map((host) => host.trim())
    .filter(Boolean);

  return hosts.length > 0 ? hosts : undefined;
}

function parseAllowedOrigins(value?: string) {
  const origins = String(value || '')
    .split(',')
    .map((origin) => origin.trim())
    .filter(Boolean);

  if (origins.includes('*')) {
    return true;
  }

  return origins.length > 0 ? origins : undefined;
}

const PREVIEW_HASHED_VITE_ASSET_RE =
  /^\/assets\/[^/]+-[A-Za-z0-9_-]{8,}\.(?:js|css|html|svg|json|woff2?|ttf|wasm)$/u;

function previewStaticCacheHeadersPlugin(): Plugin {
  return {
    name: '1flowbase-preview-static-cache-headers',
    configurePreviewServer(server) {
      const distDir = resolve(server.config.root, server.config.build.outDir);
      const normalizedBase = server.config.base.endsWith('/')
        ? server.config.base
        : `${server.config.base}/`;
      const isExistingFile = (relativePath: string) => {
        const candidate = join(distDir, relativePath);
        return existsSync(candidate) && statSync(candidate).isFile();
      };
      server.middlewares.use((request, response, next) => {
        const rawPathname = request.url?.split('?')[0] ?? '/';
        if (!rawPathname.startsWith(normalizedBase)) return next();
        const relPath = `/${rawPathname.slice(normalizedBase.length)}`;
        if (relPath.startsWith('/assets/') && !isExistingFile(relPath.slice(1))) {
          response.statusCode = 404;
          response.end();
          return;
        }
        if (PREVIEW_HASHED_VITE_ASSET_RE.test(relPath)) {
          response.setHeader(
            'Cache-Control',
            'public, max-age=31536000, immutable'
          );
          return next();
        }
        if (relPath === '/icon.svg') {
          if (!isExistingFile('icon.svg')) {
            response.statusCode = 404;
            response.end();
            return;
          }
          response.setHeader('Cache-Control', 'public, max-age=86400');
          return next();
        }
        if (relPath === '/index.html') {
          response.setHeader('Cache-Control', 'no-cache');
          return next();
        }
        return next();
      });
    }
  };
}

export default defineConfig(({ command, mode }) => {
  const env = { ...loadEnv(mode, process.cwd(), ''), ...process.env };
  const isRemoteDebug = mode === 'remote-debug';
  const devServerPort = Number.parseInt(env.VITE_DEV_SERVER_PORT || '3100', 10);
  const devAllowedHosts = parseAllowedHosts(env.VITE_DEV_ALLOWED_HOSTS);
  const devCorsAllowedOrigins = parseAllowedOrigins(
    env.VITE_DEV_CORS_ALLOWED_ORIGINS
  );
  const apiProxyTarget = (
    env.VITE_API_PROXY_TARGET ||
    env.VITE_API_BASE_URL ||
    'http://127.0.0.1:7800'
  ).replace(/\/$/, '');
  const externalNpmProxyTarget = (
    env.VITE_EXTERNAL_NPM_PROXY_TARGET || 'http://127.0.0.1:4174'
  ).replace(/\/$/, '');
  const devCacheDirectory =
    env.VITE_DEV_CACHE_DIR || devGenerationCacheDirectory(appRoot, mode);

  return {
    cacheDir: devCacheDirectory,
    plugins: [
      publicSignInPlugin(appRoot),
      signInResourceHintsPlugin(),
      vditorAssetsPlugin(),
      oneFlowbaseDevRuntimePlugin({ root: process.cwd(), mode, command }),
      pageTreeIconAssetsPlugin({ projectRoot: appRoot }),
      scenarioChunkManifestPlugin(),
      staticAssetCompressionPlugin(),
      previewStaticCacheHeadersPlugin(),
      nativeAntDesignEsModulesPlugin(command),
      nativeAntDesignIconsModulesPlugin({
        inventory: nativeAntDesignIconsModuleInventory
      }),
      nativeDndKitModulesPlugin({ inventory: nativeDndKitModuleInventory }),
      nativeDayjsModulesPlugin({ inventory: nativeDayjsModuleInventory }),
      nativeModuleDeclarationsPlugin({
        moduleSources: [
          ...FRONTSTAGE_NATIVE_REACT_RESOLVED_DECLARATION_SOURCES,
          ...nativeAntDesignEsModuleSources,
          ...nativeDndKitPackageRoots,
          ...nativeDayjsDeclarationSources
        ],
        projectRoot: appRoot
      }),
      react()
    ],
    define: reactDraggableBrowserDefines,
    optimizeDeps: {
      entries: [
        'index.html',
        'src/**/*.{ts,tsx}',
        '!src/**/_tests/**',
        '!src/test/**',
        '!src/style-boundary/**',
        '!src/**/*.test.{ts,tsx}',
        '!src/**/*.spec.{ts,tsx}',
        '../packages/*/src/**/*.{ts,tsx}',
        '!../packages/*/src/**/_tests/**',
        '!../packages/*/src/**/*.test.{ts,tsx}',
        '!../packages/*/src/**/*.spec.{ts,tsx}'
      ],
      rolldownOptions: {
        output: {
          minify: true
        }
      },
      exclude: [
        '@ant-design/icons-svg',
        'dayjs',
        '@dnd-kit/core',
        '@dnd-kit/modifiers',
        '@dnd-kit/sortable',
        '@dnd-kit/utilities',
        ...nativeDndKitPackageRoots,
        ...deferredNativeAntDesignEsModuleSources
      ],
      include: [
        ...DEV_CRITICAL_INTEROP_SPECIFIERS,
        '@ant-design/icons',
        // Native & dev icon helpers share IconContext without per-icon runtime re-optimization.
        '@ant-design/icons/es/components/AntdIcon',
        '@ant-design/icons/es/components/AntdIconLight',
        '@ant-design/icons/es/components/Context',
        '@ant-design/icons/es/components/Icon',
        '@ant-design/icons/es/components/IconFont',
        '@ant-design/icons/es/components/twoTonePrimaryColor',
        '@ant-design/colors',
        '@ant-design/cssinjs',
        '@ant-design/happy-work-theme',
        '@ant-design/happy-work-theme/es/DotEffect',
        '@rc-component/virtual-list',
        '@ant-design/x',
        '@ant-design/x/es/bubble',
        '@ant-design/x/es/conversations',
        '@ant-design/x/es/sender',
        '@ant-design/x/es/think',
        '@ant-design/x/es/thought-chain',
        ...devCriticalAntDesignModules,
        '@ant-design/x-markdown',
        '@lexical/react/LexicalComposer',
        '@lexical/react/LexicalComposerContext',
        '@lexical/react/LexicalContentEditable',
        '@lexical/react/LexicalErrorBoundary',
        '@lexical/react/LexicalHistoryPlugin',
        '@lexical/react/LexicalOnChangePlugin',
        '@lexical/react/LexicalRichTextPlugin',
        '@lexical/react/useLexicalNodeSelection',
        '@lexical/utils',
        '@monaco-editor/react',
        '@monaco-editor/loader',
        '@scalar/api-reference-react',
        '@tanstack/react-query',
        '@tanstack/react-router',
        '@xyflow/react',
        'antd',
        'antd-img-crop',
        'antd-style',
        'clsx',
        'copy-to-clipboard',
        'echarts',
        'echarts/charts',
        'echarts/components',
        'echarts/core',
        'echarts/renderers',
        'i18next',
        'lexical',
        'lodash',
        'lodash/debounce',
        'lodash/difference',
        'lodash/isEqual',
        'lru-cache',
        'monaco-editor',
        'react-countup',
        'react-draggable',
        'react-infinite-scroll-component',
        'react-easy-crop',
        'react-grid-layout',
        'react-grid-layout/react',
        'react-i18next',
        'vditor',
        'vditor/dist/js/i18n/en_US.js',
        'vditor/dist/js/i18n/zh_CN.js',
        'zustand',
        'zustand/middleware',
        'zustand/vanilla'
      ],
      needsInterop: [...DEV_CRITICAL_INTEROP_SPECIFIERS]
    },
    build: {
      // The whole-app import map exceeds the anonymous HTML transfer budget.
      chunkImportMap: false,
      chunkSizeWarningLimit: 3500,
      rolldownOptions: {
        output: {
          codeSplitting: scenarioCodeSplitting
        }
      },
      modulePreload: {
        resolveDependencies: resolveProductionModulePreloadDependencies
      },
      sourcemap: isRemoteDebug
    },
    server: {
      host: '0.0.0.0',
      ...(devAllowedHosts ? { allowedHosts: devAllowedHosts } : {}),
      ...(devCorsAllowedOrigins
        ? {
            cors: {
              origin: devCorsAllowedOrigins,
              credentials: true
            }
          }
        : {}),
      port:
        Number.isInteger(devServerPort) && devServerPort > 0
          ? devServerPort
          : 3100,
      strictPort: true,
      watch: {
        ignored: [
          '**/node_modules/**',
          '**/dist/**',
          '**/tmp/**',
          '**/.vite-generations/**'
        ]
      },
      warmup: {
        clientFiles: [
          './src/bootstrap.ts',
          './src/main.tsx',
          './src/features/auth/pages/SignInPage.tsx',
          './src/features/auth/components/PublicAuthBlock.tsx',
          './src/shared/code-block/native-react-compiler.worker.ts',
          './src/app/router.tsx',
          './src/features/frontstage/pages/FrontStagePage.tsx',
          './src/features/settings/pages/SettingsPage.tsx'
        ]
      },
      fs: {
        allow: [
          searchForWorkspaceRoot(process.cwd()),
          // Worktrees may reuse installed dependencies through a node_modules symlink.
          realpathSync(
            fileURLToPath(new URL('../node_modules', import.meta.url))
          ),
          fileURLToPath(new URL('../../scripts', import.meta.url)),
          // Vite 8 checks both the file path and the full raw-import ID.
          // Permit only this backend-owned public login block and its raw ID.
          ...['', '?raw'].map(
            (query) =>
              fileURLToPath(
                new URL(
                  '../../api/crates/control-plane/src/auth/public_ui_blocks/password_local.tsx',
                  import.meta.url
                )
              ) + query
          )
        ]
      },
      proxy: {
        '/.well-known/oauth-': oauthAwareApiProxy(apiProxyTarget),
        '/.well-known/openid-configuration': oauthAwareApiProxy(apiProxyTarget),
        '/external-npm': {
          target: externalNpmProxyTarget,
          changeOrigin: true
        },
        '/api': {
          ...oauthAwareApiProxy(apiProxyTarget),
          ws: true
        },
        '/v1': {
          target: apiProxyTarget,
          changeOrigin: true,
          ws: true
        },
        '/health': {
          target: apiProxyTarget,
          changeOrigin: true
        },
        '/openapi.json': {
          target: apiProxyTarget,
          changeOrigin: true
        }
      }
    },
    resolve: {
      alias: {
        ...(command === 'serve'
          ? {
              '@ant-design/icons-svg/lib/asn': '@ant-design/icons-svg/es/asn'
            }
          : {}),
        '@1flowbase/charts/lifecycle': fileURLToPath(
          new URL('../packages/charts/src/lifecycle.tsx', import.meta.url)
        ),
        '@1flowbase/charts': fileURLToPath(
          new URL('../packages/charts/src/index.tsx', import.meta.url)
        ),
        '@1flowbase/shared-types': fileURLToPath(
          new URL('../packages/shared-types/src/index.ts', import.meta.url)
        ),
        '@1flowbase/api-client/auth': fileURLToPath(
          new URL('../packages/api-client/src/auth/index.ts', import.meta.url)
        ),
        '@1flowbase/api-client': fileURLToPath(
          new URL('../packages/api-client/src/index.ts', import.meta.url)
        ),
        '@1flowbase/block-renderer/loading-shell': fileURLToPath(
          new URL(
            '../packages/block-renderer/src/BlockUiLoadingShell.tsx',
            import.meta.url
          )
        ),
        '@1flowbase/block-renderer': fileURLToPath(
          new URL('../packages/block-renderer/src/index.tsx', import.meta.url)
        ),
        '@1flowbase/model-provider-contracts': fileURLToPath(
          new URL(
            '../../scripts/node/testing/contracts/model-providers',
            import.meta.url
          )
        ),
        '@1flowbase/ui/theme-derivation': fileURLToPath(
          new URL('../packages/ui/src/theme-derivation.ts', import.meta.url)
        ),
        '@1flowbase/ui/thinking-spin': fileURLToPath(
          new URL('../packages/ui/src/thinking-spin.tsx', import.meta.url)
        ),
        '@1flowbase/ui/app-theme-provider': fileURLToPath(
          new URL('../packages/ui/src/theme-provider-api.ts', import.meta.url)
        ),
        '@1flowbase/ui': fileURLToPath(
          new URL('../packages/ui/src/public-api.ts', import.meta.url)
        ),
        '@1flowbase/flow-schema': fileURLToPath(
          new URL('../packages/flow-schema/src/index.ts', import.meta.url)
        ),
        '@1flowbase/page-protocol': fileURLToPath(
          new URL('../packages/page-protocol/src/index.ts', import.meta.url)
        ),
        '@1flowbase/page-runtime/module-registry': fileURLToPath(
          new URL(
            '../packages/page-runtime/src/native-react-compiler/module-registry/contracts.ts',
            import.meta.url
          )
        ),
        '@1flowbase/page-runtime/source-contract': fileURLToPath(
          new URL(
            '../packages/page-runtime/src/native-react-compiler/source-contract.ts',
            import.meta.url
          )
        ),
        '@1flowbase/page-runtime/browser': fileURLToPath(
          new URL(
            '../packages/page-runtime/src/entrypoints/browser.ts',
            import.meta.url
          )
        ),
        '@1flowbase/page-runtime/compiler-worker': fileURLToPath(
          new URL(
            '../packages/page-runtime/src/entrypoints/compiler-worker.ts',
            import.meta.url
          )
        ),
        '@1flowbase/page-runtime': fileURLToPath(
          new URL('../packages/page-runtime/src/index.ts', import.meta.url)
        ),
        '@1flowbase/embed-sdk': fileURLToPath(
          new URL('../packages/embed-sdk/src/index.ts', import.meta.url)
        )
      }
    },
    test: {
      // Native-template tests verify the actual registered ShadowRoot style assets.
      // Vitest otherwise stubs even CSS ?inline exports with an empty string.
      css: {
        include: [
          /\/features\/frontstage\/components\/data-blocks\/(?:table\/table-block|form\/form-block)\.css(?:\?|$)/,
          /\/features\/frontstage\/lib\/native-modules\/block-design\/block-design\.css\?inline(?:&|$)/,
          /\/features\/frontstage\/components\/frontstage-node-action-button\.css\?inline(?:&|$)/
        ]
      },
      // Match browser ESM resolution so leaf providers and barrel consumers share context.
      alias: [
        {
          find: /^antd$/,
          replacement: fileURLToPath(
            new URL('./node_modules/antd/es/index.js', import.meta.url)
          )
        },
        {
          find: /^dayjs\/esm\/index\.js$/,
          replacement: fileURLToPath(
            new URL('./node_modules/dayjs/dayjs.min.js', import.meta.url)
          )
        },
        {
          find: /^dayjs\/esm\/(locale|plugin)\/(.+?)(?:\/index)?\.js$/,
          replacement: fileURLToPath(
            new URL('./node_modules/dayjs/$1/$2.js', import.meta.url)
          )
        }
      ],
      environment: 'jsdom',
      globals: true,
      testTimeout: 15_000,
      setupFiles: './src/test/setup.ts',
      coverage: {
        provider: 'v8',
        reporter: ['text-summary', 'json-summary', 'html'],
        reportsDirectory: '../../tmp/test-governance/coverage/frontend'
      }
    }
  };
});
