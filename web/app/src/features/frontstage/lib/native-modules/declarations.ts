import type { BlockSourceExtraLib } from '../../../../shared/code-block/extra-lib';

const TOKEN_TREND_DECLARATIONS = `declare module '@1flowbase/token-trend' {
  import type { ReactElement } from 'react';
  export interface TokenTrendPoint {
    readonly bucket_start: string;
    readonly input_tokens: number | null;
    readonly output_tokens: number | null;
    readonly input_cache_hit_tokens: number | null;
    readonly cache_write_tokens?: number | null;
    readonly input_cache_hit_rate: number | null;
  }
  export interface TokenTrendChartProps {
    readonly points: readonly TokenTrendPoint[];
    readonly bucketLabels?: readonly string[];
    readonly labels?: Partial<Record<Exclude<keyof TokenTrendPoint, 'bucket_start'>, string>>;
    readonly ariaLabel?: string;
    readonly height?: number;
    readonly onDataClick?: (dataIndex: number) => void;
  }
  export function TokenTrendChart(props: TokenTrendChartProps): ReactElement;
}
`;

const ANTD_STYLE_DECLARATIONS = `declare module 'antd-style' {
  export type ResponsiveKey = 'xs' | 'sm' | 'md' | 'lg' | 'xl' | 'xxl';
  export function useResponsive(): Partial<Record<ResponsiveKey, boolean>>;
}
`;

const CLSX_DECLARATIONS = `declare module 'clsx' {
  export type ClassValue = ClassArray | ClassDictionary | string | number | bigint | null | boolean | undefined;
  export type ClassDictionary = Record<string, any>;
  export type ClassArray = ClassValue[];
  export function clsx(...inputs: ClassValue[]): string;
  export default clsx;
}
`;

const BLOCK_SDK_DECLARATIONS = `declare module '@1flowbase/block-sdk' {
  export type BlockContextRecord = Record<string, unknown>;
  export interface BlockContextIdentity { readonly id: string; readonly displayName?: string; readonly permissions?: readonly string[]; readonly isRoot?: boolean; }
  export interface BlockContextEntity { readonly id: string; readonly name?: string; }
  export interface BlockContextPage { readonly id: string; readonly route: string; readonly title?: string; }
  export interface BlockExternalAssetHandle { dispose(): void; }
  export interface BlockContextAssets {
    importModule<TModule = Record<string, unknown>>(url: string): Promise<TModule>;
    loadStyle(url: string): Promise<BlockExternalAssetHandle>;
    loadScript(url: string): Promise<BlockExternalAssetHandle>;
    loadSvgSprite(url: string): Promise<BlockExternalAssetHandle>;
  }
  export interface BlockTranslationOptions {
    defaultValue?: string;
    values?: Readonly<Record<string, string | number>>;
  }
  export interface BlockContextI18n {
    readonly locale: string;
    readonly status: 'loading' | 'ready' | 'error';
    t(key: string, options?: BlockTranslationOptions): string;
  }
  export interface BlockContext {
    readonly i18n: BlockContextI18n;
    readonly root: ShadowRoot;
    readonly assets: BlockContextAssets;
    readonly currentUser: BlockContextIdentity | null;
    readonly workspace: BlockContextEntity;
    readonly application: BlockContextEntity | null;
    readonly page: BlockContextPage;
    readonly inputs: Readonly<BlockContextRecord>;
    readonly outputs: { publish(values: BlockContextRecord): { ok: boolean; stale: boolean; error?: string } };
    readonly params: Readonly<BlockContextRecord>;
    readonly props: Readonly<BlockContextRecord>;
    readonly state: Readonly<BlockContextRecord>;
    patch(next: BlockContextRecord): void | Promise<void>;
    readonly api: {
      get<TResponse = unknown>(path: string, request?: BlockContextRecord): Promise<TResponse>;
      post<TResponse = unknown>(path: string, request?: BlockContextRecord): Promise<TResponse>;
      put<TResponse = unknown>(path: string, request?: BlockContextRecord): Promise<TResponse>;
      patch<TResponse = unknown>(path: string, request?: BlockContextRecord): Promise<TResponse>;
      delete<TResponse = unknown>(path: string, request?: BlockContextRecord): Promise<TResponse>;
    };
    readonly events: { emit(name: string, payload?: BlockContextRecord): void };
    readonly theme: { readonly mode: 'light' | 'dark'; readonly tokens: Readonly<BlockContextRecord> };
    readonly ui: {
      readonly locale?: string;
      readonly density?: 'compact' | 'comfortable';
      readonly sizing?: {
        readonly available: { readonly width: number; readonly height: number };
        reportIntrinsicSize(size: { readonly height: number }): void;
      };
      readonly surface?: {
        reveal(target: Element): boolean;
      };
    };
  }
  export interface BlockComponentProps { readonly ctx: BlockContext; }
  export const blockSdkVersion: string;
}
`;

export function createFrontendModuleExtraLib(
  moduleSource: string,
  exports: readonly string[]
): BlockSourceExtraLib {
  if (moduleSource === '@1flowbase/mobile') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/mobile/index.d.ts',
      content: `declare module '@1flowbase/mobile' {
  export const mobile: {
    readonly supports: (method: 'share' | 'camera.capture' | 'settings.open') => boolean;
    readonly share: (params: { text: string }) => Promise<true>;
    readonly camera: { readonly capture: () => Promise<string> };
    readonly settings: { readonly open: () => Promise<true> };
  };
}`
    };
  }
  if (moduleSource === '@1flowbase/block-design') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/block-design/index.d.ts',
      content: `declare module '@1flowbase/block-design' {
  import type { ReactElement, ReactNode, HTMLAttributes, Ref } from 'react';
  import type { ThemeConfig, ButtonProps, DropdownProps } from 'antd';
  export const BLOCK_DESIGN_THEME: ThemeConfig;
  export interface BlockSettingsItem { id: string; label: string; disabled?: boolean; onSelect(): void; }
  export function useRegisterBlockSettings(items: readonly BlockSettingsItem[]): void;
  export type BlockDesignButtonProps = Omit<ButtonProps, 'variant'> & {
    variant?: 'settings' | 'initializer'; ref?: Ref<HTMLButtonElement | HTMLAnchorElement>;
  };
  export function BlockDesignButton(props: BlockDesignButtonProps): ReactElement;
  export function BlockDesignMenu(props: DropdownProps): ReactElement;
  export function BlockDesignToolbar(props: HTMLAttributes<HTMLSpanElement> & { children: ReactNode; tools: ReactNode; disabled?: boolean }): ReactElement;
}`
    };
  }
  if (moduleSource === '@1flowbase/data-blocks') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/data-blocks/index.d.ts',
      content: `declare module '@1flowbase/data-blocks' {
  import type { ReactElement } from 'react';
  import type { BlockContext } from '@1flowbase/block-sdk';
  export function TableBlock(props: { ctx: BlockContext }): ReactElement;
  export function FormBlock(props: { ctx: BlockContext }): ReactElement;
}`
    };
  }
  if (moduleSource === '@1flowbase/files') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/files/index.d.ts',
      content: `declare module '@1flowbase/files' {
  import type { ReactElement, ReactNode } from 'react';
  export interface FileTableViewProps { fileTableCode: string; toolbarExtra?: ReactNode; }
  export function FileTableView(props: FileTableViewProps): ReactElement;
}`
    };
  }
  if (moduleSource === '@1flowbase/resizable-drawer') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/resizable-drawer/index.d.ts',
      content: `declare module '@1flowbase/resizable-drawer' {
  import type { ReactElement, ReactNode } from 'react';
  export interface ResizableDrawerProps {
    open: boolean;
    title: ReactNode;
    ariaLabel?: string;
    children: ReactNode;
    onClose: () => void;
    defaultWidth?: number;
    minWidth?: number;
    maxWidth?: number;
    viewportGutter?: number;
    resizeLabel: string;
    extra?: ReactNode;
    footer?: ReactNode;
    destroyOnClose?: boolean;
    rootClassName?: string;
    bodyClassName?: string;
    zIndex?: number;
  }
  export function ResizableDrawer(props: ResizableDrawerProps): ReactElement;
}`
    };
  }
  if (moduleSource === '@1flowbase/shell-extension') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/shell-extension/index.d.ts',
      content: `declare module '@1flowbase/shell-extension' {
  export interface ShellSpotlightTargetQuery {
    targetId?: string;
    selector?: string;
    textIncludes?: string;
    textExact?: string;
    textAnyOf?: readonly string[];
    ariaLabel?: string;
    highlightAncestor?: string;
    within?: ShellSpotlightTargetQuery;
  }

  export interface ShellSpotlightSpec extends ShellSpotlightTargetQuery {
    backdrop?: boolean;
    padding?: number;
    radius?: number;
    interactive?: boolean;
  }
  export interface ShellSpotlightRect {
    top: number;
    left: number;
    width: number;
    height: number;
    right: number;
    bottom: number;
  }
  export interface ShellSpotlightState {
    active: boolean;
    found: boolean;
    backdrop: boolean;
    rect: ShellSpotlightRect | null;
    viewport: { width: number; height: number };
    targetClickSeq: number;
    backdropClickSeq: number;
  }
  export function useShellLocation(): { pathname: string; search: string };
  export function navigate(to: string): Promise<void>;
  export function resolveTemplateTarget(query: { template_id: string; source_page_id: string; source_block_id?: string }, signal?: AbortSignal): Promise<{ path: string; block_id: string | null }>;
  export function useShellTrigger(surfaceId: string, handler: () => void): void;
  export function useShellUiMode(): { isDesignMode: boolean; canUseDesignMode: boolean; setDesignMode(enabled: boolean): void };
  export function useShellPreferences<T extends Record<string, unknown>>(namespace: string): { ready: boolean; value: T | null; patch(partial: Partial<T>): Promise<void> };
  export function useShellAccess(): { userId: string | null; workspaceId: string | null; activeRole: string | null; isRoot: boolean; can(permission: string): boolean };
  export function useShellSpotlight(): ShellSpotlightState;
  export const spotlight: { readonly highlight: (targetId: string) => void; readonly focus: (spec: ShellSpotlightSpec) => void; readonly clear: () => void; readonly click: (query: ShellSpotlightTargetQuery) => boolean; readonly hover: (query: ShellSpotlightTargetQuery) => boolean; readonly exists: (query: ShellSpotlightTargetQuery) => boolean };
}`
    };
  }
  if (moduleSource === '@1flowbase/plugin-settings') {
    return {
      source: moduleSource,
      filePath: 'file:///node_modules/@1flowbase/plugin-settings/index.d.ts',
      content: `
declare module '@1flowbase/plugin-settings' {
  import type { ReactElement } from 'react';
  export interface RecordPermissionEditorProps {
    pluginCode: string; resourceCode: string; recordId: string; open: boolean;
    locale?: string; onCancel(): void; onSaved(): void;
  }
  export function RecordPermissionEditor(props: RecordPermissionEditorProps): ReactElement;
  export interface RecordPermissionCapabilities {
    record_id: string; allowed_actions: string[]; can_manage_permissions: boolean;
  }
  export function getRecordCapabilities(pluginCode: string, resourceCode: string, recordIds: string[], signal?: AbortSignal): Promise<{ items: RecordPermissionCapabilities[] }>;
  export interface StreamOptions {
    path: string; body?: unknown; signal?: AbortSignal;
    onEvent(event: unknown): void | Promise<void>;
    onClose?(output?: unknown): void; onError?(error: Error): void;
  }
  export interface Stream { send(input: unknown): Promise<void>; close(): void; }
  export function openStream(options: StreamOptions): Promise<Stream>;
  export function peekCachedResponse<T = unknown>(options: { path: string }): T | undefined;
  export namespace request { function peek<T = unknown>(options: { path: string }): T | undefined; }
  export function request<T = unknown>(options: { path: string; method?: 'GET'|'POST'|'PUT'|'PATCH'|'DELETE'; body?: unknown; cache?: 'no-store'; signal?: AbortSignal }): Promise<T>;
}`
    };
  }
  const dndKitInternalModule = isDndKitInternalModule(moduleSource);
  const dayjsRuntimeModule = moduleSource.startsWith('dayjs/');
  return {
    source: moduleSource,
    filePath: dndKitInternalModule
      ? `file:///node_modules/.1flowbase-native/dnd-kit/${encodeURIComponent(moduleSource)}.d.ts`
      : dayjsRuntimeModule
        ? `file:///node_modules/.1flowbase-native/dayjs/${encodeURIComponent(moduleSource)}.d.ts`
        : `file:///node_modules/${moduleSource}/index.d.ts`,
    content:
      moduleSource === '@1flowbase/token-trend'
        ? TOKEN_TREND_DECLARATIONS
        : dndKitInternalModule
          ? createDndKitInternalModuleDeclaration(moduleSource)
          : dayjsRuntimeModule
            ? createDayjsRuntimeModuleDeclaration(moduleSource)
            : moduleSource === '@1flowbase/block-sdk'
              ? BLOCK_SDK_DECLARATIONS
              : moduleSource === 'clsx'
                ? CLSX_DECLARATIONS
                : moduleSource === 'antd-style'
                  ? `${ANTD_STYLE_DECLARATIONS}${createGenericModuleDeclarations(
                      moduleSource,
                      exports.filter(
                        (exportName) => exportName !== 'useResponsive'
                      )
                    )}`
                  : createGenericModuleDeclarations(moduleSource, exports)
  };
}

function createDayjsRuntimeModuleDeclaration(moduleSource: string): string {
  return `declare module '${moduleSource}' {\n  const defaultExport: any;\n  export default defaultExport;\n}\n`;
}

function isDndKitInternalModule(moduleSource: string): boolean {
  return /^@dnd-kit\/[^/]+\/.+/u.test(moduleSource);
}

function createDndKitInternalModuleDeclaration(moduleSource: string): string {
  const packageRoot = moduleSource.split('/').slice(0, 2).join('/');
  return `declare module '${moduleSource}' {\n  export * from '${packageRoot}';\n}\n`;
}

function createGenericModuleDeclarations(
  moduleSource: string,
  exports: readonly string[]
): string {
  const namedExports = exports
    .flatMap((exportName) =>
      exportName !== 'default' ? [`  export const ${exportName}: any;`] : []
    )
    .join('\n');
  const defaultExport = exports.includes('default')
    ? '\n  const defaultExport: any;\n  export default defaultExport;'
    : '';
  return `declare module '${moduleSource}' {\n${namedExports}${defaultExport}\n}\n`;
}
