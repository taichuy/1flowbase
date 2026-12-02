import { useEffect, useLayoutEffect, useMemo, useState, type ComponentType } from 'react';
import { hideManualPopover, MANUAL_POPOVER_LAYER_STYLE, promoteManualPopover } from './top-layer';
import {
  fetchConsoleShellSurfaceDocument,
  fetchConsoleShellSurfaceModuleAsset,
  type ConsoleShellSurfaceSummary
} from '@1flowbase/api-client';
import type { NativeTrustedBlockPreparePlan } from '@1flowbase/page-runtime/browser';
import { createFetchedNativeReactModuleRegistry } from '../../shared/code-block/fetched-modules/registry';
import {
  prepareNativeReactSource,
  type NativeReactSourcePreparationResult
} from '../../shared/code-block/native-react-source-preparation';
import { FrontstageNativeTrustedBlockPortalHost } from '../../features/frontstage/lib/native-adapter/native-trusted-block-react-adapter';
import { createFrontstageUnavailableBlockContext } from '../../features/frontstage/lib/native-trusted-block/unavailable-context';
import { createShellSurfaceModuleRegistry } from '../../features/frontstage/lib/native-modules/shell-surfaces/registry';

export default function PublishedShellSurface({
  surface
}: {
  surface: ConsoleShellSurfaceSummary;
}) {
  const { surface_id, plugin_version, source_sha256 } = surface;
  const epoch = JSON.stringify([surface_id, plugin_version, source_sha256]);
  const [root, setRoot] = useState<HTMLDivElement | null>(null);
  const [failed, setFailed] = useState(false);
  const [prepared, setPrepared] = useState<{
    plan: NativeTrustedBlockPreparePlan;
    result: Extract<NativeReactSourcePreparationResult, { ok: true }>;
  } | null>(null);
  useEffect(() => {
    const flight = new AbortController();
    let loader:
      | ReturnType<typeof createFetchedNativeReactModuleRegistry>
      | undefined;
    const releaseLoader = () => {
      loader?.dispose();
      loader = undefined;
    };
    async function load() {
      const doc = await fetchConsoleShellSurfaceDocument(
        surface_id,
        flight.signal
      );
      if (
        flight.signal.aborted ||
        doc.surface_id !== surface_id ||
        doc.plugin_version !== plugin_version ||
        doc.source_sha256 !== source_sha256 ||
        doc.slot !== 'global_overlay'
      )
        return;
      loader = createFetchedNativeReactModuleRegistry({
        modules: doc.code_modules,
        hostRegistryFactory: createShellSurfaceModuleRegistry,
        fetchAsset: (asset, signal) =>
          fetchConsoleShellSurfaceModuleAsset(
            surface_id,
            plugin_version,
            asset.sha256,
            signal
          )
      });
      const result = await prepareNativeReactSource({
        frozenSource: doc.source,
        requestId: epoch,
        registryFactory: () => loader!.registry
      });
      if (flight.signal.aborted || !result.ok) return;
      setPrepared({
        result,
        plan: {
          runtime: 'native_trusted_block',
          blockId: surface_id,
          entry: 'default',
          source: doc.source,
          normalizedSource: doc.source.trim(),
          props: {},
          requiredPermissions: ['ui_block.javascript.native']
        }
      });
    }
    void load()
      .catch(() => {
        if (!flight.signal.aborted) setFailed(true);
      })
      // Preparation returns the evaluated component and resolved asset bytes;
      // the portal never accesses the registry or its temporary import URLs.
      .finally(releaseLoader);
    return () => {
      flight.abort();
      releaseLoader();
    };
  }, [surface_id, plugin_version, source_sha256, epoch]);
  const ctx = useMemo(
    () => prepared && createFrontstageUnavailableBlockContext(prepared.plan),
    [prepared]
  );
  // The portal needs its host context, but shell source must not receive the
  // page block ctx.root, asset loader, portalContainment or other host props.
  const Surface = useMemo(() => {
    if (!prepared) return null;
    const Published = prepared.result.component as ComponentType;
    return function ShellEntry() {
      return <Published />;
    };
  }, [prepared]);
  useLayoutEffect(() => {
    if (!root) return;
    promoteManualPopover(root);
    return () => hideManualPopover(root);
  }, [root]);
  if (failed || !prepared || !ctx || !Surface) return null;
  const { result, plan } = prepared;
  return (
    <>
      <div
        ref={setRoot}
        data-shell-surface-root="true"
        popover="manual"
        style={{ ...MANUAL_POPOVER_LAYER_STYLE, zIndex: 2147483644 }}
      />
      {root && (
        <FrontstageNativeTrustedBlockPortalHost
          root={root}
          renderEpoch={epoch}
          plan={plan}
          ctx={ctx}
          component={Surface}
          moduleAssets={result.moduleAssets}
          moduleSources={result.artifact.program.injectedModules.map(
            ({ source }) => source
          )}
          onRuntimeError={() => setFailed(true)}
        />
      )}
    </>
  );
}
