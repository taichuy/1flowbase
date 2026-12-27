import type { SetStateAction } from 'react';
import type { StudioShell } from '../../../components/BlockHoverToolbar';
import type { StudioSource } from '../../../lib/jsx-studio/open-source';
import type { loadFrontstageStudio } from '../../../lib/jsx-studio/studio-demand';

type StudioModule = Awaited<ReturnType<typeof loadFrontstageStudio>>;

type StudioSelection = {
  selectedBlockId: string | null;
  shell: StudioShell | null;
  source: StudioSource | 'failed' | null;
  studioModule: StudioModule | null;
};

type StudioAction =
  | { type: 'select'; update: SetStateAction<string | null> }
  | { type: 'edit'; blockId: string; shell: StudioShell; source: StudioSource }
  | { type: 'loaded'; source: StudioSource; module: StudioModule }
  | { type: 'failed'; source: StudioSource }
  | { type: 'close' };

export const initialStudioSelection: StudioSelection = {
  selectedBlockId: null,
  shell: null,
  source: null,
  studioModule: null
};

export function reduceStudioSelection(
  state: StudioSelection,
  action: StudioAction
): StudioSelection {
  switch (action.type) {
    case 'select': {
      const selectedBlockId =
        typeof action.update === 'function'
          ? action.update(state.selectedBlockId)
          : action.update;
      return selectedBlockId === state.selectedBlockId
        ? state
        : { ...state, selectedBlockId, source: null };
    }
    case 'edit':
      return {
        ...state,
        selectedBlockId: action.blockId,
        shell: action.shell,
        source: action.source
      };
    // The import is shared, but only the opening that requested it may mount a drawer.
    case 'loaded':
      return state.source === action.source
        ? { ...state, studioModule: action.module }
        : state;
    case 'failed':
      return state.source === action.source
        ? { ...state, source: 'failed' }
        : state;
    case 'close':
      return state.source ? { ...state, source: null } : state;
  }
}
