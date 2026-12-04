// Compiler-owned edges are authoritative. Never infer imports from bundled
// strings: editor declarations contain valid-looking import statements too.
type Chunk = {
  type: 'chunk';
  fileName: string;
  name: string;
  modules: Record<string, unknown>;
  imports: readonly string[];
  dynamicImports: readonly string[];
  isEntry?: boolean;
  isDynamicEntry?: boolean;
  viteMetadata?: {
    importedCss: Set<string>;
    importedAssets: Set<string>;
  };
};
type Asset = { type: 'asset'; fileName: string };
type Bundle = Record<string, Chunk | Asset>;

const sceneOwners = {
  discovery: ['/src/bootstrap.ts'],
  signIn: ['/features/auth/pages/SignInPage.tsx'],
  authenticatedStartup: [
    '/app/bootstrap/AuthenticatedStartup.tsx',
    '/app/AuthenticatedAppRuntime.tsx'
  ],
  shell: ['/app-shell/AppShellFrame.tsx'],
  workspaceShell: ['/features/frontstage/pages/FrontstageWorkspacePage.tsx'],
  browse: ['/features/frontstage/pages/FrontStagePage.tsx'],
  studio: ['/features/frontstage/components/jsx-studio/FrontstageJsxStudioDrawer.tsx'],
  loginStudio: ['/features/settings/components/auth-center/LoginEntryUiBlockStudio.tsx'],
  settingsShell: ['/features/settings/pages/SettingsPage.tsx'],
  settingsMembers: ['/features/settings/pages/settings-page/MemberSettingsTabs.tsx'],
  settingsModelProviders: ['/features/settings/pages/settings-page/ModelProviderSettingsTabs.tsx'],
  settingsSystemRuntime: ['/features/settings/components/SystemRuntimePanel.tsx'],
  settingsApplications: ['/features/settings/components/application-management/ApplicationManagementPanel.tsx'],
  settingsAuthCenter: ['/features/settings/pages/settings-page/SettingsAuthCenterSection.tsx'],
  settingsUiManagement: ['/features/settings/components/ui-management/UiManagementPanel.tsx'],
  settingsMcp: ['/features/settings/pages/settings-page/SettingsMcpManagementSection.tsx']
} as const;

export function staticChunkClosure(
  chunks: ReadonlyMap<string, { imports: readonly string[] }>,
  roots: readonly string[]
): string[] {
  const pending = [...roots];
  const visited = new Set<string>();
  while (pending.length) {
    const file = pending.pop()!;
    if (visited.has(file) || !chunks.has(file)) continue;
    visited.add(file);
    pending.push(...chunks.get(file)!.imports);
  }
  return [...visited].sort();
}

export function collectScenarioDemandManifest(bundle: Bundle) {
  const chunks: Chunk[] = [];
  // Worker outputs and hashed declaration resources are emitted assets rather
  // than ordinary static imports. Runtime network capture resolves their demand.
  const assets: string[] = [];
  for (const item of Object.values(bundle)) {
    if (item.type === 'chunk') chunks.push(item);
    else assets.push(item.fileName);
  }
  const byFile = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
  const owners = new Map(chunks.map((chunk) => [
    chunk.fileName,
    Object.keys(chunk.modules).map((id) => id.replaceAll('\\', '/'))
  ]));
  const scenes = Object.fromEntries(Object.entries(sceneOwners).map(([scene, suffixes]) => {
    const roots: string[] = [];
    for (const chunk of chunks) {
      if (owners.get(chunk.fileName)!.some((id) => suffixes.some((suffix) => id.endsWith(suffix)))) {
        roots.push(chunk.fileName);
      }
    }
    roots.sort();
    return [scene, { roots, staticClosure: staticChunkClosure(byFile, roots) }];
  }));

  // Genuine runtime compiler Workers remain legal. Only authoring modules are
  // excluded; a published/custom Block must retain its actual runtime demand.
  for (const scene of ['signIn', 'shell', 'workspaceShell', 'browse']) {
    for (const file of scenes[scene]!.staticClosure) {
      for (const id of owners.get(file)!) {
        if (
          /\/components\/jsx-studio\//u.test(id) ||
          /\/lib\/jsx-studio\/editor-projection\.ts$/u.test(id) ||
          id.includes('virtual:1flowbase-native-module-declarations') ||
          /\/node_modules\/monaco-editor\//u.test(id)
        ) {
          throw new Error(`[scenario-demand] ${scene} eagerly includes authoring module ${id} in ${file}`);
        }
        if (
          /\/node_modules\/(?:acorn|sucrase)\//u.test(id) ||
          /\/native-trusted-block\/source-scanner\.ts$/u.test(id) ||
          /\/native-react-compiler\/component-compiler\.ts$/u.test(id)
        ) {
          throw new Error(`[scenario-demand] ${scene} eagerly includes main-thread compiler ${id} in ${file}`);
        }
      }
    }
  }

  // Progressive concentric boundary: workspaceShell (left page-tree sidebar) must
  // never eagerly pull in FrontStagePage, PageCanvas, react-grid-layout, or page-runtime.
  for (const file of scenes.workspaceShell!.staticClosure) {
    for (const id of owners.get(file)!) {
      if (
        /\/features\/frontstage\/(?:pages\/FrontStagePage\.tsx$|components\/PageCanvas\.tsx$)/u.test(id) ||
        /\/node_modules\/react-grid-layout\//u.test(id) ||
        /\/packages\/page-runtime\/src\/(?!sha256\.ts$)/u.test(id)
      ) {
        throw new Error(
          `[scenario-demand] workspaceShell eagerly includes canvas/runtime module ${id} in ${file}`
        );
      }
    }
  }

  const noHeavyEditor = /\/(?:node_modules\/(?:monaco-editor|@monaco-editor\/react|vditor)\/|shared\/code-block\/monaco-runtime\.ts$)|virtual:1flowbase-native-module-declarations/u;
  const noFrontstageRuntime = /^(?:frontstage-shell|native-host)(?:~|$)/u;
  const noFrontstageOrEditor = /^(?:frontstage-shell|native-host|frontstage-canvas|editor-declarations)(?:~|$)/u;
  const rules = {
    settingsShell: {
      modules: /\/FrontstageNativeTrustedBlockPortalHost\.tsx$|\/settings\/components\/ui-management\//u,
      chunks: noFrontstageRuntime
    },
    settingsMembers: {
      modules: /\/(?:features\/settings\/api\/billing\.ts|packages\/api-client\/src\/console\/administration\/billing\.ts|CreditManagementPanel\.tsx|DepartmentManagementPanel\.tsx)$/u,
      chunks: noFrontstageRuntime
    },
    settingsModelProviders: {
      modules: /\/(?:features\/settings\/api\/billing\.ts|packages\/api-client\/src\/console\/administration\/billing\.ts|PricingRulesPanel\.tsx|ModelProviderRequestLogsPanel\.tsx)$/u,
      chunks: noFrontstageRuntime
    },
    settingsSystemRuntime: {
      chunks: noFrontstageRuntime
    },
    settingsApplications: {
      chunks: noFrontstageRuntime
    },
    settingsAuthCenter: {
      modules: /\/LoginEntryUiBlockStudio\.tsx$/u,
      chunks: noFrontstageOrEditor
    },
    settingsUiManagement: {
      modules: /\/UiCodeTemplateStudio\.tsx$/u,
      chunks: noFrontstageOrEditor
    },
    settingsMcp: {
      chunks: noFrontstageRuntime
    }
  } satisfies Partial<Record<keyof typeof sceneOwners, { modules?: RegExp; chunks?: RegExp }>>;

  for (const [scene, rule] of Object.entries<{ modules?: RegExp; chunks?: RegExp }>(rules)) {
    for (const file of scenes[scene]!.staticClosure) {
      const name = byFile.get(file)!.name;
      if (rule.chunks?.test(name)) {
        throw new Error(`[scenario-demand] ${scene} eagerly includes ${name} in ${file}`);
      }
      const leak = owners.get(file)!.find((id) =>
        noHeavyEditor.test(id) || rule.modules?.test(id)
      );
      if (leak) {
        throw new Error(`[scenario-demand] ${scene} eagerly includes ${leak} in ${file}`);
      }
    }
  }

  for (const scene of ['signIn', 'authenticatedStartup', 'shell', 'workspaceShell', 'browse']) {
    for (const file of scenes[scene]!.staticClosure) {
      const name = byFile.get(file)!.name;
      const splitter = owners.get(file)!.find((id) => /\/node_modules\/antd\/(?:es|lib)\/splitter\//u.test(id));
      const echartsLeak = owners.get(file)!.find((id) => /\/node_modules\/(?:echarts|zrender)\//u.test(id));
      if (/^(?:settings-shared|charts-runtime)(?:~|$)/u.test(name) || splitter || echartsLeak) {
        throw new Error(`[scenario-demand] ${scene} eagerly includes ${splitter ?? echartsLeak ?? name} in ${file}`);
      }
    }
  }

  return {
    version: 2,
    scenes,
    chunks: chunks.map((chunk) => ({
      file: chunk.fileName,
      name: chunk.name,
      imports: [...chunk.imports].sort(),
      dynamicImports: [...chunk.dynamicImports].sort(),
      css: [...(chunk.viteMetadata?.importedCss ?? [])].sort(),
      assets: [...(chunk.viteMetadata?.importedAssets ?? [])].sort(),
      moduleCount: Object.keys(chunk.modules).length,
      isEntry: Boolean(chunk.isEntry),
      isDynamicEntry: Boolean(chunk.isDynamicEntry)
    })).sort((a, b) => a.file.localeCompare(b.file)),
    assets: assets.sort()
  };
}
