import { createContext, useContext, type ReactNode } from 'react';

export interface StudioFrame {
  width: number;
  visible: boolean;
  setOpening?: (opening: boolean) => void;
  header: (status: string, toolbar: ReactNode) => ReactNode;
  setDirty: (id: string, dirty: boolean) => void;
}
export const FrameContext = createContext<StudioFrame | null>(null);
export function useStudioFrame() {
  return useContext(FrameContext);
}
