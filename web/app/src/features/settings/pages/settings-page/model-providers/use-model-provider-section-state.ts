import { useCallback, useReducer, type SetStateAction } from 'react';
import type { UploadFile } from 'antd/es/upload/interface';

import type {
  ModelProviderDrawerState,
  ModelProviderInstanceModalState,
  RecentVersionSwitchNotice,
  UploadResultSummary
} from './shared';

interface ModelProviderSectionState {
  drawerState: ModelProviderDrawerState;
  instanceModalState: ModelProviderInstanceModalState;
  uploadModalOpen: boolean;
  uploadFileList: UploadFile[];
  uploadValidationMessage: string | null;
  uploadResultSummary: UploadResultSummary;
  recentVersionSwitchNotice: RecentVersionSwitchNotice;
  officialSearchQuery: string;
}

type ModelProviderSectionAction =
  | {
      type: 'setDrawerState';
      value: SetStateAction<ModelProviderDrawerState>;
    }
  | {
      type: 'setInstanceModalState';
      value: SetStateAction<ModelProviderInstanceModalState>;
    }
  | { type: 'setUploadModalOpen'; value: SetStateAction<boolean> }
  | { type: 'setUploadFileList'; value: SetStateAction<UploadFile[]> }
  | {
      type: 'setUploadValidationMessage';
      value: SetStateAction<string | null>;
    }
  | {
      type: 'setUploadResultSummary';
      value: SetStateAction<UploadResultSummary>;
    }
  | {
      type: 'setRecentVersionSwitchNotice';
      value: SetStateAction<RecentVersionSwitchNotice>;
    }
  | { type: 'setOfficialSearchQuery'; value: SetStateAction<string> };

const initialModelProviderSectionState: ModelProviderSectionState = {
  drawerState: null,
  instanceModalState: null,
  uploadModalOpen: false,
  uploadFileList: [],
  uploadValidationMessage: null,
  uploadResultSummary: null,
  recentVersionSwitchNotice: null,
  officialSearchQuery: ''
};

function resolveSetState<T>(value: SetStateAction<T>, current: T): T {
  return typeof value === 'function'
    ? (value as (previous: T) => T)(current)
    : value;
}

function modelProviderSectionReducer(
  state: ModelProviderSectionState,
  action: ModelProviderSectionAction
): ModelProviderSectionState {
  switch (action.type) {
    case 'setDrawerState':
      return {
        ...state,
        drawerState: resolveSetState(action.value, state.drawerState)
      };
    case 'setInstanceModalState':
      return {
        ...state,
        instanceModalState: resolveSetState(
          action.value,
          state.instanceModalState
        )
      };
    case 'setUploadModalOpen':
      return {
        ...state,
        uploadModalOpen: resolveSetState(action.value, state.uploadModalOpen)
      };
    case 'setUploadFileList':
      return {
        ...state,
        uploadFileList: resolveSetState(action.value, state.uploadFileList)
      };
    case 'setUploadValidationMessage':
      return {
        ...state,
        uploadValidationMessage: resolveSetState(
          action.value,
          state.uploadValidationMessage
        )
      };
    case 'setUploadResultSummary':
      return {
        ...state,
        uploadResultSummary: resolveSetState(
          action.value,
          state.uploadResultSummary
        )
      };
    case 'setRecentVersionSwitchNotice':
      return {
        ...state,
        recentVersionSwitchNotice: resolveSetState(
          action.value,
          state.recentVersionSwitchNotice
        )
      };
    case 'setOfficialSearchQuery':
      return {
        ...state,
        officialSearchQuery: resolveSetState(
          action.value,
          state.officialSearchQuery
        )
      };
  }

  return state;
}

export function useModelProviderSectionState() {
  const [sectionState, dispatchSectionState] = useReducer(
    modelProviderSectionReducer,
    initialModelProviderSectionState
  );
  const setDrawerState = useCallback(
    (value: SetStateAction<ModelProviderDrawerState>) =>
      dispatchSectionState({ type: 'setDrawerState', value }),
    []
  );
  const setInstanceModalState = useCallback(
    (value: SetStateAction<ModelProviderInstanceModalState>) =>
      dispatchSectionState({ type: 'setInstanceModalState', value }),
    []
  );
  const setUploadModalOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchSectionState({ type: 'setUploadModalOpen', value }),
    []
  );
  const setUploadFileList = useCallback(
    (value: SetStateAction<UploadFile[]>) =>
      dispatchSectionState({ type: 'setUploadFileList', value }),
    []
  );
  const setUploadValidationMessage = useCallback(
    (value: SetStateAction<string | null>) =>
      dispatchSectionState({ type: 'setUploadValidationMessage', value }),
    []
  );
  const setUploadResultSummary = useCallback(
    (value: SetStateAction<UploadResultSummary>) =>
      dispatchSectionState({ type: 'setUploadResultSummary', value }),
    []
  );
  const setRecentVersionSwitchNotice = useCallback(
    (value: SetStateAction<RecentVersionSwitchNotice>) =>
      dispatchSectionState({ type: 'setRecentVersionSwitchNotice', value }),
    []
  );
  const setOfficialSearchQuery = useCallback(
    (value: SetStateAction<string>) =>
      dispatchSectionState({ type: 'setOfficialSearchQuery', value }),
    []
  );
  return {
    ...sectionState,
    setDrawerState,
    setInstanceModalState,
    setUploadModalOpen,
    setUploadFileList,
    setUploadValidationMessage,
    setUploadResultSummary,
    setRecentVersionSwitchNotice,
    setOfficialSearchQuery
  };
}
