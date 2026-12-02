import { createContext, useContext } from 'react';
import type { ConsoleShellSurfaceSummary } from '@1flowbase/api-client';

export const SurfaceMenuContext = createContext<{
  surfaces: readonly ConsoleShellSurfaceSummary[];
  trigger: (surfaceId: string) => void;
}>({ surfaces: [], trigger: () => {} });
export const useSurfaceMenu = () => useContext(SurfaceMenuContext);
