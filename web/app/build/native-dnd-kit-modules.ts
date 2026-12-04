import { readFileSync, readdirSync, statSync } from 'node:fs';
import path from 'node:path';

import type { Plugin } from 'vite';

import {
  createDemandResolvedModuleDomain,
  generateDemandResolvedLoaderRuntime,
  generateDemandResolvedLoadersModule
} from './native-demand-resolved-modules.ts';

export const NATIVE_DND_KIT_MODULES_VIRTUAL_ID =
  'virtual:1flowbase-native-dnd-kit-modules';
export const NATIVE_DND_KIT_LOADERS_VIRTUAL_ID =
  'virtual:1flowbase-native-dnd-kit-loaders';
export const NATIVE_DND_KIT_LEAF_VIRTUAL_PREFIX =
  'virtual:1flowbase-native-dnd-kit-leaf/';

const RESOLVED_VIRTUAL_ID = `\0${NATIVE_DND_KIT_MODULES_VIRTUAL_ID}`;
const RESOLVED_LOADERS_VIRTUAL_ID = `\0${NATIVE_DND_KIT_LOADERS_VIRTUAL_ID}`;
const DND_KIT_SCOPE = '@dnd-kit';
const JAVASCRIPT_EXTENSIONS = ['.js', '.mjs', '.cjs'] as const;

export interface DndKitModuleSource {
  devLoaderSource: string;
  loaderSource: string;
  moduleSource: string;
  packageName: string;
  packageVersion: string;
}

export function nativeDndKitModulesPlugin({
  inventory
}: {
  inventory: readonly DndKitModuleSource[];
}): Plugin {
  let command: 'build' | 'serve' = 'build';
  const demandDomain = createDemandResolvedModuleDomain({
    errorLabel: '@dnd-kit module',
    modules: inventory,
    virtualPrefix: NATIVE_DND_KIT_LEAF_VIRTUAL_PREFIX
  });
  return {
    name: '1flowbase-native-dnd-kit-modules',
    enforce: 'pre',
    configResolved(config) {
      command = config.command;
    },
    resolveId: {
      filter: {
        id: [
          /^virtual:1flowbase-native-dnd-kit-(?:modules|loaders)$/u,
          /^virtual:1flowbase-native-dnd-kit-leaf\//u
        ]
      },
      handler(id) {
        if (id === NATIVE_DND_KIT_MODULES_VIRTUAL_ID) return RESOLVED_VIRTUAL_ID;
        if (id === NATIVE_DND_KIT_LOADERS_VIRTUAL_ID)
          return RESOLVED_LOADERS_VIRTUAL_ID;
        return demandDomain.resolveId(id);
      }
    },
    load: {
      filter: {
        id: [
          /virtual:1flowbase-native-dnd-kit-(?:modules|loaders)$/u,
          /virtual:1flowbase-native-dnd-kit-leaf\//u
        ]
      },
      handler(id) {
        if (id === RESOLVED_VIRTUAL_ID) {
          return command === 'serve'
            ? generateNativeDndKitDevModules(inventory)
            : renderNativeDndKitModules(inventory);
        }
        if (id === RESOLVED_LOADERS_VIRTUAL_ID) {
          return generateDemandResolvedLoadersModule({
            errorLabel: '@dnd-kit module',
            modules: inventory,
            virtualPrefix: NATIVE_DND_KIT_LEAF_VIRTUAL_PREFIX
          });
        }
        return demandDomain.load(id, command);
      }
    }
  };
}

export function collectDndKitModuleSources({
  projectRoot
}: {
  projectRoot: string;
}): DndKitModuleSource[] {
  const scopeRoot = path.join(projectRoot, 'node_modules', DND_KIT_SCOPE);
  const inventory = new Map<string, DndKitModuleSource>();

  for (const entry of readdirSync(scopeRoot, { withFileTypes: true }).sort(
    (left, right) => left.name.localeCompare(right.name)
  )) {
    const packageRoot = path.join(scopeRoot, entry.name);
    if (!statSync(packageRoot).isDirectory()) continue;
    const manifest = readPackageManifest(packageRoot);
    const expectedPackageName = `${DND_KIT_SCOPE}/${entry.name}`;
    if (manifest.name !== expectedPackageName) {
      throw new Error(
        `[native-dnd-kit-modules] Expected '${expectedPackageName}', received '${manifest.name}'.`
      );
    }

    const packageEntry = {
      devLoaderSource: `${manifest.name}/${manifest.moduleEntry}`,
      loaderSource: manifest.name,
      moduleSource: manifest.name,
      packageName: manifest.name,
      packageVersion: manifest.version
    };
    inventory.set(packageEntry.moduleSource, packageEntry);

    for (const relativeFile of listJavaScriptFiles(packageRoot)) {
      const loaderSource = `${manifest.name}/${relativeFile}`;
      const aliases = new Set([
        loaderSource,
        withoutJavaScriptExtension(loaderSource)
      ]);
      if (relativeFile.endsWith('/index.js')) {
        aliases.add(loaderSource.slice(0, -'/index.js'.length));
      }
      for (const moduleSource of aliases) {
        inventory.set(moduleSource, {
          devLoaderSource: `${manifest.name}/${manifest.moduleEntry}`,
          loaderSource,
          moduleSource,
          packageName: manifest.name,
          packageVersion: manifest.version
        });
      }
    }
  }

  return [...inventory.values()].sort((left, right) =>
    left.moduleSource.localeCompare(right.moduleSource)
  );
}

function readPackageManifest(packageRoot: string): {
  moduleEntry: string;
  name: string;
  version: string;
} {
  const value = JSON.parse(
    readFileSync(path.join(packageRoot, 'package.json'), 'utf8')
  ) as Record<string, unknown>;
  if (
    typeof value.name !== 'string' ||
    !value.name.startsWith(`${DND_KIT_SCOPE}/`) ||
    typeof value.module !== 'string' ||
    value.module.length === 0 ||
    typeof value.version !== 'string' ||
    value.version.length === 0
  ) {
    throw new Error(
      `[native-dnd-kit-modules] Invalid package manifest at '${packageRoot}'.`
    );
  }
  return {
    moduleEntry: value.module.replace(/^\.\//u, ''),
    name: value.name,
    version: value.version
  };
}

function listJavaScriptFiles(directory: string, prefix = ''): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    if (entry.name === 'node_modules') return [];
    const relativePath = `${prefix}${entry.name}`;
    if (entry.isDirectory()) {
      return listJavaScriptFiles(
        path.join(directory, entry.name),
        `${relativePath}/`
      );
    }
    return entry.isFile() &&
      !entry.name.endsWith('.development.js') &&
      JAVASCRIPT_EXTENSIONS.some((extension) => entry.name.endsWith(extension))
      ? [relativePath]
      : [];
  });
}

function withoutJavaScriptExtension(moduleSource: string): string {
  const extension = JAVASCRIPT_EXTENSIONS.find((candidate) =>
    moduleSource.endsWith(candidate)
  );
  return extension ? moduleSource.slice(0, -extension.length) : moduleSource;
}

function renderNativeDndKitModules(
  inventory: readonly DndKitModuleSource[]
): string {
  return generateNativeDndKitModules(inventory, 'build');
}

export function generateNativeDndKitDevModules(
  inventory: readonly DndKitModuleSource[]
): string {
  return generateNativeDndKitModules(inventory, 'serve');
}

function generateNativeDndKitModules(
  inventory: readonly DndKitModuleSource[],
  command: 'build' | 'serve'
): string {
  const packages = [
    ...new Map(
      inventory.map(({ packageName, packageVersion }) => [
        packageName,
        { package_name: packageName, package_version: packageVersion }
      ])
    ).values()
  ];
  if (command === 'build') {
    const moduleSources = inventory.map(({ moduleSource }) => moduleSource);
    return `
let loaderDomainPromise;
async function loadLoaderDomain() {
  loaderDomainPromise ??= import(${JSON.stringify(NATIVE_DND_KIT_LOADERS_VIRTUAL_ID)}).catch((error) => {
    loaderDomainPromise = undefined;
    throw error;
  });
  return loaderDomainPromise;
}

export const DND_KIT_MODULE_DEFINITIONS = Object.freeze(
  ${JSON.stringify(moduleSources)}.map((module_source) => ({ module_source, exports: ['*'] }))
);

export const DND_KIT_PACKAGES = Object.freeze(${JSON.stringify(packages)});

export async function loadDndKitModule(moduleSource) {
  const domain = await loadLoaderDomain();
  return domain.loadDemandResolvedModule(moduleSource);
}
`;
  }
  const loaderRuntime = generateDemandResolvedLoaderRuntime({
    command,
    errorLabel: '@dnd-kit module',
    modules: inventory,
    virtualPrefix: NATIVE_DND_KIT_LEAF_VIRTUAL_PREFIX
  });

  return `
${loaderRuntime.preamble}

export const DND_KIT_MODULE_DEFINITIONS = Object.freeze(
  ${JSON.stringify(loaderRuntime.moduleSources)}.map((module_source) => ({ module_source, exports: ['*'] }))
);

export const DND_KIT_PACKAGES = Object.freeze(${JSON.stringify(packages)});

export async function loadDndKitModule(moduleSource) {
  ${loaderRuntime.loadBody}
}
`;
}
