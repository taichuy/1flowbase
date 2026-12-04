import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  statSync,
  writeFileSync
} from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import type { Plugin, ResolvedConfig } from 'vite';

import {
  FRONTSTAGE_NATIVE_REACT_RESOLVED_DECLARATION_SOURCES,
  isFrontstageNativeReactResolvedDeclarationSource
} from '../src/features/frontstage/lib/native-modules/resolved-dependency-sources.ts';

import { collectNativeModuleDeclarationGraph } from './native-module-declarations/graph.ts';
import { serializeDeclarationIndex } from './native-module-declarations/index.ts';
import { createDeclarationResources } from './native-module-declarations/resources.ts';
export type { CollectedNativeModuleDeclaration } from './native-module-declarations/resources.ts';

export const NATIVE_MODULE_DECLARATIONS_VIRTUAL_ID =
  'virtual:1flowbase-native-module-declarations';
const RESOLVED_VIRTUAL_ID = `\0${NATIVE_MODULE_DECLARATIONS_VIRTUAL_ID}`;
const RESOURCE_PREFIX = 'assets/native-declarations/';
const CACHE_SCHEMA_VERSION = 'v1';

type Options = { moduleSources: readonly string[]; projectRoot: string };
type DeclarationResources = ReturnType<typeof createDeclarationResources>;

export function collectNativeModuleDeclarations(options: Options) {
  return collectNativeModuleDeclarationGraph(options).extraLibs;
}

function selectPrimarySources(moduleSources: readonly string[]) {
  return moduleSources.filter(
    (source) =>
      FRONTSTAGE_NATIVE_REACT_RESOLVED_DECLARATION_SOURCES.some(
        (primary) => primary === source
      ) ||
      (source.startsWith('@dnd-kit/') &&
        isFrontstageNativeReactResolvedDeclarationSource(source))
  );
}

function resolveLockfileCacheMeta(options: Options): {
  cacheFile: string;
  watchFiles: string[];
} | null {
  const lockfilePath = resolve(options.projectRoot, '..', 'pnpm-lock.yaml');
  const appManifestPath = resolve(options.projectRoot, 'package.json');
  const cacheRoot = resolve(
    options.projectRoot,
    'node_modules',
    '.cache',
    '1flowbase-native-declarations'
  );
  if (
    !existsSync(lockfilePath) ||
    !existsSync(appManifestPath) ||
    !existsSync(resolve(options.projectRoot, 'node_modules'))
  ) {
    return null;
  }
  const digest = createHash('sha256')
    .update(CACHE_SCHEMA_VERSION)
    .update('\0')
    .update(readFileSync(lockfilePath))
    .update('\0')
    .update(readFileSync(appManifestPath))
    .update('\0')
    .update(JSON.stringify(options.moduleSources))
    .update('\0')
    .update(JSON.stringify(selectPrimarySources(options.moduleSources)))
    .digest('hex');
  return {
    cacheFile: join(cacheRoot, `${digest}.json`),
    watchFiles: [lockfilePath, appManifestPath]
  };
}

export function nativeModuleDeclarationsPlugin(options: Options): Plugin {
  let resources: DeclarationResources | undefined;
  let watchedFiles: string[] | undefined;
  let config: ResolvedConfig;

  const collect = (): DeclarationResources => {
    if (resources) return resources;

    const cacheMeta = resolveLockfileCacheMeta(options);
    if (cacheMeta && existsSync(cacheMeta.cacheFile)) {
      try {
        const cached = JSON.parse(
          readFileSync(cacheMeta.cacheFile, 'utf8')
        ) as DeclarationResources;
        if (cached && cached.roots && cached.resources) {
          resources = cached;
          watchedFiles = cacheMeta.watchFiles;
          return resources;
        }
      } catch {
        // Recompute when a cached artifact is unreadable or truncated.
      }
    }

    const computedGraph = collectNativeModuleDeclarationGraph(options);
    const computedResources = createDeclarationResources(
      computedGraph,
      selectPrimarySources(options.moduleSources)
    );
    resources = computedResources;
    watchedFiles = cacheMeta
      ? cacheMeta.watchFiles
      : computedGraph.watchedFiles;

    if (cacheMeta) {
      try {
        mkdirSync(dirname(cacheMeta.cacheFile), { recursive: true });
        const staging = `${cacheMeta.cacheFile}.${process.pid}.${Date.now()}.tmp`;
        writeFileSync(staging, JSON.stringify(computedResources), 'utf8');
        renameSync(staging, cacheMeta.cacheFile);
      } catch {
        // Cache persistence is best-effort; build correctness never depends on it.
      }
    }
    return resources;
  };

  return {
    name: '1flowbase-native-module-declarations',
    enforce: 'pre',
    configResolved(resolved) {
      config = resolved;
    },
    resolveId: {
      filter: { id: /^virtual:1flowbase-native-module-declarations$/u },
      handler(id) {
        return id === NATIVE_MODULE_DECLARATIONS_VIRTUAL_ID
          ? RESOLVED_VIRTUAL_ID
          : undefined;
      }
    },
    load: {
      filter: { id: /^\x00virtual:1flowbase-native-module-declarations$/u },
      handler(id) {
        if (id !== RESOLVED_VIRTUAL_ID) return undefined;
        const index = collect();
        for (const file of watchedFiles ?? []) this.addWatchFile(file);
        return serializeDeclarationIndex(index, (hash) => {
          const source = index.resources[hash]!;
          const fileName = `${RESOURCE_PREFIX}${hash}.json`;
          return config.command === 'build'
            ? `import.meta.ROLLUP_FILE_URL_${this.emitFile({ type: 'asset', fileName, source })}`
            : JSON.stringify(`${config.base}${fileName}`);
        });
      }
    },
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        const name = request.url?.split('?')[0]?.split(RESOURCE_PREFIX)[1];
        if (!name || !/^[a-f0-9]{64}\.json$/.test(name)) return next();
        const content = collect().resources[name.slice(0, -5)];
        if (!content) return next();
        response.setHeader('Content-Type', 'application/json; charset=utf-8');
        response.setHeader(
          'Cache-Control',
          'public, max-age=31536000, immutable'
        );
        response.end(content);
      });
    },
    configurePreviewServer(server) {
      const distDir = resolve(server.config.root, server.config.build.outDir);
      const basePrefix = server.config.base.endsWith('/')
        ? server.config.base
        : `${server.config.base}/`;
      const urlPrefix = `${basePrefix}${RESOURCE_PREFIX}`;
      server.middlewares.use((request, response, next) => {
        const pathname = request.url?.split('?')[0] ?? '';
        if (!pathname.startsWith(urlPrefix)) return next();
        const name = pathname.slice(urlPrefix.length);
        if (!/^[a-f0-9]{64}\.json$/u.test(name)) return next();
        const emittedPath = join(distDir, RESOURCE_PREFIX, name);
        if (!existsSync(emittedPath) || !statSync(emittedPath).isFile()) {
          response.statusCode = 404;
          response.end();
          return;
        }
        response.setHeader(
          'Cache-Control',
          'public, max-age=31536000, immutable'
        );
        return next();
      });
    },
    watchChange(id) {
      if (!watchedFiles || watchedFiles.includes(id)) {
        resources = undefined;
        watchedFiles = undefined;
      }
    }
  };
}
