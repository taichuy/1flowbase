import { needsAntdStyleSurface } from './native-style-demand';
import { BlockUiLoadingShell } from '@1flowbase/block-renderer/loading-shell';
import { EChartResourceBoundary } from '@1flowbase/charts/lifecycle';
import { StyleProvider, createCache } from '@ant-design/cssinjs';
import {
  App as AntdApp,
  ConfigProvider,
  type ConfigProviderProps
} from 'antd';
import {
  Activity,
  Component,
  Suspense,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
  type ErrorInfo,
  type ReactNode
} from 'react';
import { createPortal } from 'react-dom';

import type {
  BlockContext,
  BlockContextSeed,
  BlockProtocolError
} from '@1flowbase/page-protocol';
import {
  attachNativeTrustedBlockPortalSurface,
  createNativeBlockExternalAssetScope,
  createNativeTrustedBlockPortalContainment,
  isNativeTrustedBlockRuntimeError,
  type NativeBlockExternalAssetScope,
  type NativeTrustedBlockPortalContainment,
  type NativeTrustedBlockPortalSurface,
  type NativeTrustedBlockPreparePlan,
  type NativeReactResolvedModuleAsset
} from '@1flowbase/page-runtime/browser';

import { i18nText } from '../../../../shared/i18n/text';
import { createBlockI18n } from '../runtime-i18n/translator';
import { FrontstageRuntimeActivityContext } from '../page-canvas/runtime-activity';

import type {
  PreparedTrustedFrontendContribution,
  TrustedFrontendContributionHandle
} from './native-trusted-block-contribution-lifecycle';
import {
  loadAntdStyleModule,
  type AntdStyleShadowProvider
} from '../native-modules/antd-style-runtime';
import {
  NativeBlockSurfaceProvider,
  resolveNativeBlockScrollOwner
} from '../native-modules/native-block-surface-context';
import { useNativeBlockMotionTheme } from '../native-modules/native-motion-runtime';
import { createNativeOverlayHost } from '../native-modules/native-overlay-host';
import { NativeBlockAntdEffectScope } from '../native-modules/notification/NativeBlockAntdEffectScope';
import {
  createNativeBlockSurfaceRuntime,
  type NativeBlockSurfaceRuntime
} from '../native-modules/surface/native-block-surface-runtime';

export interface FrontstageNativeTrustedBlockReactComponentProps {
  plan: NativeTrustedBlockPreparePlan;
  props: NativeTrustedBlockPreparePlan['props'];
  ctx: BlockContext;
  portalContainment: NativeTrustedBlockPortalContainment;
}

export type FrontstageNativeTrustedBlockReactComponent =
  ComponentType<FrontstageNativeTrustedBlockReactComponentProps>;

function NativeBlockModuleLoadingShell() {
  return (
    <div
      aria-busy="true"
      data-testid="native-block-module-loading-shell"
      style={{ width: '100%' }}
    >
      <BlockUiLoadingShell />
    </div>
  );
}

export interface FrontstageNativeTrustedBlockProviderScope {
  theme?: ConfigProviderProps['theme'];
  locale?: ConfigProviderProps['locale'];
}

export interface FrontstageNativeTrustedBlockProviderContext {
  plan: NativeTrustedBlockPreparePlan;
  root: Element;
  shadowRoot: ShadowRoot;
  mountElement: HTMLElement;
  scrollOwner: HTMLElement | Window;
  portalContainment: NativeTrustedBlockPortalContainment;
}

export type FrontstageNativeTrustedBlockProviderWrapper = (
  children: ReactNode,
  context: FrontstageNativeTrustedBlockProviderContext
) => ReactNode;

export interface FrontstageNativeTrustedBlockRuntimeErrorContext extends FrontstageNativeTrustedBlockProviderContext {
  blockId: string;
  componentStack?: string;
}

export type FrontstageNativeTrustedBlockRuntimeErrorHandler = (
  error: BlockProtocolError,
  context: FrontstageNativeTrustedBlockRuntimeErrorContext
) => void;

const sharedModuleStyleSheets = new WeakMap<
  Document,
  Map<string, CSSStyleSheet>
>();

const EMPTY_MODULE_ASSETS: readonly NativeReactResolvedModuleAsset[] = [];

export interface FrontstageNativeTrustedBlockPortalHostProps {
  root: Element;
  renderEpoch: string;
  plan: NativeTrustedBlockPreparePlan;
  component: FrontstageNativeTrustedBlockReactComponent;
  ctx: BlockContextSeed;
  moduleAssets?: readonly NativeReactResolvedModuleAsset[];
  moduleSources?: readonly string[];
  providerScope?: FrontstageNativeTrustedBlockProviderScope;
  providerWrapper?: FrontstageNativeTrustedBlockProviderWrapper;
  onRuntimeError?: FrontstageNativeTrustedBlockRuntimeErrorHandler;
  /** While supplied, the caller owns the initial loading indicator. */
  onInitialContentCommit?: (renderEpoch: string) => void;
  contribution?: PreparedTrustedFrontendContribution;
  surfaceLayoutEpoch?: string;
}

/**
 * A declarative child of the owning surface React tree. The effect owns only
 * the Shadow DOM resource; React owns portal mount, update, and unmount.
 */
export function FrontstageNativeTrustedBlockPortalHost({
  root,
  renderEpoch,
  plan,
  component: BlockComponent,
  ctx,
  moduleAssets = EMPTY_MODULE_ASSETS,
  moduleSources,
  providerScope,
  providerWrapper,
  onRuntimeError,
  onInitialContentCommit,
  contribution,
  surfaceLayoutEpoch = 'stable'
}: FrontstageNativeTrustedBlockPortalHostProps): ReactNode {
  const active = useContext(FrontstageRuntimeActivityContext);
  const [surface, setSurface] =
    useState<NativeTrustedBlockPortalSurface | null>(null);
  const [, setSurfaceGeneration] = useState(0);
  const [surfaceRuntimeState, setSurfaceRuntimeState] = useState<{
    surface: NativeTrustedBlockPortalSurface;
    runtime: NativeBlockSurfaceRuntime;
  } | null>(null);
  const lifecycleRef = useRef<TrustedFrontendContributionHandle | null>(null);
  const renderInput = useMemo(
    () => ({ plan, BlockComponent, ctx, moduleAssets, providerScope }),
    [BlockComponent, ctx, moduleAssets, plan, providerScope]
  );
  const mountedRenderInput = useRef<typeof renderInput | null>(null);
  const runtimeMotionTheme = useNativeBlockMotionTheme(providerScope?.theme);

  useEffect(() => {
    const lifecycle = contribution?.createHandle() ?? null;
    lifecycleRef.current = lifecycle;
    let nextSurface: NativeTrustedBlockPortalSurface | null = null;
    const attachSurface = () => {
      nextSurface = attachNativeTrustedBlockPortalSurface({
        root,
        blockId: plan.blockId
      });
    };
    if (lifecycle) {
      lifecycle.mount({
        mount: attachSurface,
        dispose: () => nextSurface?.dispose()
      });
    } else {
      attachSurface();
    }
    const mountedSurface =
      nextSurface as NativeTrustedBlockPortalSurface | null;
    if (!mountedSurface) {
      throw new Error(
        i18nText('frontstage', 'auto.runtime_preview_unavailable')
      );
    }
    mountedRenderInput.current = renderInput;
    setSurface(mountedSurface);

    return () => {
      mountedRenderInput.current = null;
      lifecycleRef.current = null;
      if (lifecycle) {
        lifecycle.dispose();
      } else {
        mountedSurface.dispose();
      }
    };
    // Surface disposal stays in the passive phase so React removes every
    // portal-owned ShadowRoot child before the surface clears host-owned DOM.
    // renderEpoch remains the React portal key and does not recreate the DOM.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [root, contribution]);

  useEffect(() => {
    const lifecycle = lifecycleRef.current;
    if (!lifecycle || mountedRenderInput.current === renderInput) return;
    lifecycle.update();
    mountedRenderInput.current = renderInput;
  }, [renderInput]);

  const styleCache = useMemo(() => (surface ? createCache() : null), [surface]);
  const antdStylePrefix = useMemo(
    () => (surface ? createAntdStyleSurfacePrefix(plan.blockId) : null),
    [plan.blockId, surface]
  );
  const portalContainment = useMemo(
    () => (surface ? createPortalContainment(surface.shadowRoot) : null),
    [surface]
  );
  const externalAssetScope = useMemo<NativeBlockExternalAssetScope | null>(
    () =>
      surface
        ? createNativeBlockExternalAssetScope({ root: surface.shadowRoot })
        : null,
    [surface]
  );
  const blockContext = useMemo<BlockContext | null>(
    () =>
      surface && externalAssetScope && surfaceRuntimeState?.surface === surface
        ? {
            ...ctx,
            i18n:
              ctx.i18n ??
              createBlockI18n({
                locale: ctx.ui.locale ?? 'en_US',
                status: 'error'
              }),
            root: surface.shadowRoot,
            assets: externalAssetScope.assets,
            ui: {
              ...ctx.ui,
              surface: surfaceRuntimeState.runtime.blockContextSurface
            }
          }
        : null,
    [ctx, externalAssetScope, surface, surfaceRuntimeState]
  );
  const overlayHost =
    surfaceRuntimeState?.surface === surface
      ? surfaceRuntimeState.runtime.overlayHost
      : null;
  const surfaceRuntime =
    surfaceRuntimeState?.surface === surface
      ? surfaceRuntimeState.runtime
      : null;

  useLayoutEffect(() => {
    if (!surface) return;
    const host = createNativeOverlayHost({
      blockId: plan.blockId,
      targetRoot: surface.shadowRoot
    });
    const runtime = createNativeBlockSurfaceRuntime({
      layoutEpoch: surfaceLayoutEpoch,
      overlayHost: host,
      scrollOwner: resolveNativeBlockScrollOwner(root),
      targetRoot: surface.shadowRoot
    });
    setSurfaceRuntimeState({ surface, runtime });
    return () => {
      runtime.dispose();
      host.dispose();
    };
    // The runtime survives layout modes; its monotonic generation fences ABA.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plan.blockId, surface]);

  useLayoutEffect(() => {
    if (!surfaceRuntime) return;
    const generation = surfaceRuntime.advanceLayoutEpoch(surfaceLayoutEpoch);
    setSurfaceGeneration((current) =>
      current === generation ? current : generation
    );
  }, [surfaceLayoutEpoch, surfaceRuntime]);

  useLayoutEffect(
    () => () => externalAssetScope?.dispose(),
    [externalAssetScope]
  );

  useLayoutEffect(() => {
    if (!surface) return;
    return attachModuleStyleAssets(surface, moduleAssets);
  }, [moduleAssets, surface]);

  if (
    !surface ||
    !styleCache ||
    !antdStylePrefix ||
    !portalContainment ||
    !blockContext ||
    !overlayHost ||
    !surfaceRuntime
  ) {
    return null;
  }

  const providerContext: FrontstageNativeTrustedBlockProviderContext = {
    plan,
    root,
    shadowRoot: surface.shadowRoot,
    mountElement: surface.mountElement,
    scrollOwner: surfaceRuntime.scrollOwner,
    portalContainment
  };
  const content = (
    <Suspense
      fallback={
        onInitialContentCommit ? null : <NativeBlockModuleLoadingShell />
      }
    >
      <BlockComponent
        plan={plan}
        props={plan.props}
        ctx={blockContext}
        portalContainment={portalContainment}
      />
      {onInitialContentCommit ? (
        <ContentCommitted epoch={renderEpoch} notify={onInitialContentCommit} />
      ) : null}
    </Suspense>
  );

  return createPortal(
    <EChartResourceBoundary>
      <Activity mode={active ? 'visible' : 'hidden'}>
        <FrontstageNativeTrustedBlockErrorBoundary
          context={{ ...providerContext, blockId: plan.blockId }}
          onRuntimeError={onRuntimeError}
        >
          {wrapWithHostProviders(
            content,
            providerContext,
            styleCache,
            antdStylePrefix,
            surfaceRuntime,
            needsAntdStyleSurface(moduleSources, moduleAssets),
            { ...providerScope, theme: runtimeMotionTheme },
            providerWrapper
          )}
        </FrontstageNativeTrustedBlockErrorBoundary>
      </Activity>
    </EChartResourceBoundary>,
    surface.mountElement,
    renderEpoch
  );
}

// Inside both the async providers and the content's Suspense boundary: an
// empty provider or a suspended form must not acknowledge the first commit.
function ContentCommitted({
  epoch,
  notify
}: {
  epoch: string;
  notify: (epoch: string) => void;
}) {
  useLayoutEffect(() => notify(epoch), [epoch, notify]);
  return null;
}

function attachModuleStyleAssets(
  surface: NativeTrustedBlockPortalSurface,
  moduleAssets: readonly NativeReactResolvedModuleAsset[]
): () => void {
  const styleAssets = moduleAssets.filter(
    (asset) => asset.role === 'shadow_style'
  );
  const ownerDocument = surface.mountElement.ownerDocument;
  const StyleSheet = ownerDocument.defaultView?.CSSStyleSheet;
  if (
    StyleSheet &&
    typeof StyleSheet.prototype.replaceSync === 'function' &&
    'adoptedStyleSheets' in surface.shadowRoot
  ) {
    let documentSheets = sharedModuleStyleSheets.get(ownerDocument);
    if (!documentSheets) {
      documentSheets = new Map();
      sharedModuleStyleSheets.set(ownerDocument, documentSheets);
    }
    const adopted = styleAssets.map((asset) => {
      let sheet = documentSheets.get(asset.sha256);
      if (!sheet) {
        sheet = new StyleSheet();
        sheet.replaceSync(decodeModuleStyle(asset));
        documentSheets.set(asset.sha256, sheet);
      }
      return sheet;
    });
    surface.shadowRoot.adoptedStyleSheets = [
      ...surface.shadowRoot.adoptedStyleSheets,
      ...adopted
    ];
    return () => {
      surface.shadowRoot.adoptedStyleSheets =
        surface.shadowRoot.adoptedStyleSheets.filter(
          (sheet) => !adopted.includes(sheet)
        );
    };
  }

  const styles = styleAssets.map((asset) => {
    const element = ownerDocument.createElement('style');
    element.dataset.moduleSource = asset.module_source;
    element.dataset.assetSha256 = asset.sha256;
    element.textContent = decodeModuleStyle(asset);
    surface.shadowRoot.prepend(element);
    return element;
  });
  return () => styles.forEach((style) => style.remove());
}

function decodeModuleStyle(asset: NativeReactResolvedModuleAsset): string {
  return new TextDecoder('utf-8', { fatal: true }).decode(asset.bytes);
}

interface FrontstageNativeTrustedBlockErrorBoundaryProps {
  children: ReactNode;
  context: FrontstageNativeTrustedBlockRuntimeErrorContext;
  onRuntimeError?: FrontstageNativeTrustedBlockRuntimeErrorHandler;
}

interface FrontstageNativeTrustedBlockErrorBoundaryState {
  didCatch: boolean;
}

class FrontstageNativeTrustedBlockErrorBoundary extends Component<
  FrontstageNativeTrustedBlockErrorBoundaryProps,
  FrontstageNativeTrustedBlockErrorBoundaryState
> {
  state: FrontstageNativeTrustedBlockErrorBoundaryState = { didCatch: false };

  static getDerivedStateFromError(): FrontstageNativeTrustedBlockErrorBoundaryState {
    return { didCatch: true };
  }

  componentDidCatch(error: Error, errorInfo: ErrorInfo): void {
    this.props.onRuntimeError?.(
      createRuntimeRenderError(error),
      createRuntimeErrorContext(this.props.context, errorInfo)
    );
  }

  render(): ReactNode {
    return this.state.didCatch ? null : this.props.children;
  }
}

function createPortalContainment(
  root: ShadowRoot
): NativeTrustedBlockPortalContainment {
  const result = createNativeTrustedBlockPortalContainment({ root });
  if (!result.ok) {
    throw new Error(
      result.errors.map((error) => error.message).join(' ') ||
        'Native trusted block portal containment creation failed.'
    );
  }
  return result.containment;
}

function createRuntimeRenderError(error: unknown): BlockProtocolError {
  if (isNativeTrustedBlockRuntimeError(error) && error.errors.length > 0) {
    return error.errors[0];
  }
  return {
    code: 'runtime_error',
    path: 'runtime.render',
    message: getErrorMessage(error)
  };
}

function createRuntimeErrorContext(
  context: FrontstageNativeTrustedBlockRuntimeErrorContext,
  errorInfo: ErrorInfo
): FrontstageNativeTrustedBlockRuntimeErrorContext {
  const componentStack = errorInfo.componentStack?.trim();
  return componentStack ? { ...context, componentStack } : context;
}

function getErrorMessage(error: unknown): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error.trim() !== '') return error;
  return 'unknown error';
}

function wrapWithHostProviders(
  children: ReactNode,
  context: FrontstageNativeTrustedBlockProviderContext,
  styleCache: ReturnType<typeof createCache>,
  antdStylePrefix: string,
  surfaceRuntime: NativeBlockSurfaceRuntime,
  needsStyleProvider: boolean,
  providerScope?: FrontstageNativeTrustedBlockProviderScope,
  providerWrapper?: FrontstageNativeTrustedBlockProviderWrapper
): ReactNode {
  const getPopupContainer = () =>
    surfaceRuntime.overlayHost.getPopupContainer();
  const getTargetContainer = () => context.scrollOwner;
  const isolatedPrefix = createShadowStylePrefix(context.plan.blockId);
  const hostChildren = (
    <StyleProvider cache={styleCache} container={context.shadowRoot}>
      <ConfigProvider
        getPopupContainer={getPopupContainer}
        getTargetContainer={getTargetContainer}
        locale={providerScope?.locale}
        prefixCls={isolatedPrefix}
        theme={providerScope?.theme}
      >
        <NativeBlockSurfaceProvider scope={surfaceRuntime}>
          <AntdApp
            style={{ height: 'var(--frontstage-block-app-height, auto)' }}
          >
            <NativeBlockAntdEffectScope>{children}</NativeBlockAntdEffectScope>
          </AntdApp>
        </NativeBlockSurfaceProvider>
      </ConfigProvider>
    </StyleProvider>
  );
  // Known plain host primitives can commit without an extra dynamic import.
  // Unknown/fetched/indirect modules still own an isolated antd-style provider.
  const scopedChildren = needsStyleProvider ? (
    <AntdStyleSurfaceProvider
      container={context.shadowRoot}
      prefix={antdStylePrefix}
    >
      {hostChildren}
    </AntdStyleSurfaceProvider>
  ) : (
    hostChildren
  );

  return providerWrapper
    ? providerWrapper(scopedChildren, context)
    : scopedChildren;
}

let antdStyleSurfaceSequence = 0;

function createAntdStyleSurfacePrefix(blockId: string): string {
  antdStyleSurfaceSequence += 1;
  return `native-css-${encodeAlphabetic(hashBlockId(blockId) + 1)}-${encodeAlphabetic(antdStyleSurfaceSequence)}`;
}

function encodeAlphabetic(value: number): string {
  let remaining = value;
  let encoded = '';
  while (remaining > 0) {
    remaining -= 1;
    encoded = String.fromCharCode(97 + (remaining % 26)) + encoded;
    remaining = Math.floor(remaining / 26);
  }
  return encoded;
}

function AntdStyleSurfaceProvider({
  children,
  container,
  prefix
}: {
  children: ReactNode;
  container: ShadowRoot;
  prefix: string;
}): ReactNode {
  const [Provider, setProvider] = useState<AntdStyleShadowProvider | null>(
    null
  );
  const [loadError, setLoadError] = useState<unknown>(null);

  useEffect(() => {
    let active = true;
    void loadAntdStyleModule().then(
      (module) => {
        if (active) setProvider(() => module.StyleProvider);
      },
      (error: unknown) => {
        if (active) setLoadError(error);
      }
    );
    return () => {
      active = false;
    };
  }, []);

  if (loadError) throw loadError;
  if (!Provider) return null;
  return (
    <Provider container={container} prefix={prefix}>
      {children}
    </Provider>
  );
}

function createShadowStylePrefix(blockId: string): string {
  return `ant-native-${hashBlockId(blockId).toString(36)}`;
}

function hashBlockId(blockId: string): number {
  let hash = 2166136261;
  for (const character of blockId) {
    hash ^= character.codePointAt(0) ?? 0;
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}
