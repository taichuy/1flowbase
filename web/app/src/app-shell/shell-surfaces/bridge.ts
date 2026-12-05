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

interface ShellSurfaceCommands {
  navigate(to: string): Promise<void>;
  setSpotlightTarget(targetId: string | null): void;
  setSpotlight(spec: ShellSpotlightSpec | null): void;
  clickSpotlightTarget(query: ShellSpotlightTargetQuery): boolean;
  hoverSpotlightTarget(query: ShellSpotlightTargetQuery): boolean;
  hasSpotlightTarget(query: ShellSpotlightTargetQuery): boolean;
}

export interface ShellSurfaceBridge extends ShellSurfaceCommands {
  location: { pathname: string; search: string };
  subscribeTrigger(surfaceId: string, handler: () => void): () => void;
  spotlightState: ShellSpotlightState;
}

export const ShellSurfaceBridgeContext =
  createContext<ShellSurfaceBridge | null>(null);

// Standalone ABI commands cannot call hooks. The mounted shell owns this binding.
let binding: { commands: ShellSurfaceCommands } | null = null;
export function bindShellSurfaceCommands(commands: ShellSurfaceCommands) {
  const owner = { commands };
  binding = owner;
  return () => {
    if (binding === owner) binding = null;
  };
}

export function getShellSurfaceCommands() {
  // Extension cleanup and late callbacks can run after the shell unbinds.
  return binding?.commands;
}
