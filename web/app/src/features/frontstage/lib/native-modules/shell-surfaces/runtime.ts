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

export async function navigate(to: string): Promise<void> {
  if (!isInternalShellPath(to))
    throw new TypeError('Expected a root-relative shell path');
  await getShellSurfaceCommands().navigate(to);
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
    getShellSurfaceCommands().setSpotlightTarget(targetId);
  },
  focus(spec: ShellSpotlightSpec): void {
    if (!spec || typeof spec !== 'object')
      throw new TypeError('Expected a spotlight spec object');
    getShellSurfaceCommands().setSpotlight(spec);
  },
  click(query: ShellSpotlightTargetQuery): boolean {
    return getShellSurfaceCommands().clickSpotlightTarget(query);
  },
  hover(query: ShellSpotlightTargetQuery): boolean {
    return getShellSurfaceCommands().hoverSpotlightTarget(query);
  },
  exists(query: ShellSpotlightTargetQuery): boolean {
    return getShellSurfaceCommands().hasSpotlightTarget(query);
  },
  clear(): void {
    getShellSurfaceCommands().setSpotlightTarget(null);
  }
});
