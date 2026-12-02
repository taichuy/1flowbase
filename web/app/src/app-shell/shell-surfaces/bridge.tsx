import { createContext } from 'react';

export interface ShellSurfaceBridge {
  location: { pathname: string; search: string };
  navigate(to: string): Promise<void>;
  subscribeTrigger(surfaceId: string, handler: () => void): () => void;
  setSpotlightTarget(targetId: string | null): void;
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
