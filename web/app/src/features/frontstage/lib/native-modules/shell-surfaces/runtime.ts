import { fetchShellTemplateTarget, type ShellTemplateTargetQuery } from '@1flowbase/api-client';
import { useContext, useEffect } from 'react';

import {
  ShellSurfaceBridgeContext,
  getShellSurfaceCommands,
  type ShellSpotlightSpec,
  type ShellSpotlightTargetQuery
} from '../../../../../app-shell/shell-surfaces/bridge';
import { useAuthStore } from '../../../../../state/auth-store';
import {
  hasCachedConsoleOperationAccess,
  useConsoleOperationAccess,
  useConsoleOperationAccessStatus
} from '../../../../../state/console-operation-access';
import { useFrontstageDesignModeStore } from '../../../../../state/frontstage-design-mode-store';
import { isInternalShellPath } from './internal-path';

export { useShellPreferences } from './preferences';

function useBridge() {
  const bridge = useContext(ShellSurfaceBridgeContext);
  if (!bridge) throw new Error('Shell surface provider is not mounted');
  return bridge;
}

export function useShellLocation() {
  return useBridge().location;
}

export async function resolveTemplateTarget(query: ShellTemplateTargetQuery, signal?: AbortSignal) {
  const actor = useAuthStore.getState().actor;
  if (!actor?.current_workspace_id) throw new Error('Shell workspace unavailable');
  const target = await fetchShellTemplateTarget(query, signal);
  const current = useAuthStore.getState().actor;
  if (signal?.aborted || current?.id !== actor.id || current.current_workspace_id !== actor.current_workspace_id || !isInternalShellPath(target.path)) {
    throw new Error('Shell template target unavailable');
  }
  return target;
}

export async function navigate(to: string): Promise<void> {
  if (!isInternalShellPath(to))
    throw new TypeError('Expected a root-relative shell path');
  const commands = getShellSurfaceCommands();
  if (!commands) throw new Error('Shell surface provider is not mounted');
  await commands.navigate(to);
}

export function useShellTrigger(surfaceId: string, handler: () => void): void {
  const { subscribeTrigger } = useBridge();
  useEffect(
    () => subscribeTrigger(surfaceId, handler),
    [subscribeTrigger, surfaceId, handler]
  );
}

const designPermission = 'frontstage.page.design';
function setDesignMode(enabled: boolean) {
  if (hasCachedConsoleOperationAccess(designPermission)) {
    useFrontstageDesignModeStore.getState().setDesignMode(enabled);
  }
}
export function useShellUiMode() {
  const canUseDesignMode =
    useConsoleOperationAccessStatus(designPermission) === 'allowed';
  const enabled = useFrontstageDesignModeStore((s) => s.isDesignMode);
  return {
    isDesignMode: canUseDesignMode && enabled,
    canUseDesignMode,
    setDesignMode
  };
}

export function useShellAccess() {
  const actor = useAuthStore((state) => state.actor);
  const can = useConsoleOperationAccess();
  return {
    userId: actor?.id ?? null,
    workspaceId: actor?.current_workspace_id ?? null,
    activeRole: actor?.effective_display_role ?? null,
    isRoot: actor?.is_root === true,
    can
  };
}

export function useShellSpotlight() {
  return useBridge().spotlightState;
}

export const spotlight = Object.freeze({
  highlight(targetId: string): void {
    if (typeof targetId !== 'string' || !targetId.trim())
      throw new TypeError('Expected a spotlight target ID');
    getShellSurfaceCommands()?.setSpotlightTarget(targetId);
  },
  focus(spec: ShellSpotlightSpec): void {
    if (!spec || typeof spec !== 'object')
      throw new TypeError('Expected a spotlight spec object');
    getShellSurfaceCommands()?.setSpotlight(spec);
  },
  click(query: ShellSpotlightTargetQuery): boolean {
    return getShellSurfaceCommands()?.clickSpotlightTarget(query) ?? false;
  },
  hover(query: ShellSpotlightTargetQuery): boolean {
    return getShellSurfaceCommands()?.hoverSpotlightTarget(query) ?? false;
  },
  exists(query: ShellSpotlightTargetQuery): boolean {
    return getShellSurfaceCommands()?.hasSpotlightTarget(query) ?? false;
  },
  clear(): void {
    getShellSurfaceCommands()?.setSpotlightTarget(null);
  }
});
