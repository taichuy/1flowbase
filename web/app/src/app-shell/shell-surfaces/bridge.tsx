import { createContext } from 'react';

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

export const EMPTY_SPOTLIGHT_STATE: ShellSpotlightState = Object.freeze({
  active: false,
  found: false,
  backdrop: false,
  rect: null,
  viewport: { width: 1280, height: 800 },
  targetClickSeq: 0,
  backdropClickSeq: 0
});

export interface ShellSurfaceBridge {
  location: { pathname: string; search: string };
  navigate(to: string): Promise<void>;
  subscribeTrigger(surfaceId: string, handler: () => void): () => void;
  setSpotlightTarget(targetId: string | null): void;
  setSpotlight(spec: ShellSpotlightSpec | null): void;
  clickSpotlightTarget(query: ShellSpotlightTargetQuery): boolean;
  hoverSpotlightTarget(query: ShellSpotlightTargetQuery): boolean;
  hasSpotlightTarget(query: ShellSpotlightTargetQuery): boolean;
  spotlightState: ShellSpotlightState;
}

export const ShellSurfaceBridgeContext =
  createContext<ShellSurfaceBridge | null>(null);

// Standalone ABI commands cannot call hooks. The mounted shell owns this binding.
let binding: { bridge: ShellSurfaceBridge } | null = null;
export function bindShellSurfaceCommands(bridge: ShellSurfaceBridge) {
  const owner = { bridge };
  binding = owner;
  return () => {
    if (binding === owner) binding = null;
  };
}

export function getShellSurfaceCommands() {
  if (!binding) throw new Error('Shell surface provider is not mounted');
  return binding.bridge;
}
