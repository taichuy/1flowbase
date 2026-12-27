import { create } from 'zustand';

import type {
  ConsoleAvailableRole,
  ConsoleMe,
  ConsoleSessionActor
} from '@1flowbase/api-client/auth';

export interface AuthSnapshot {
  csrfToken: string;
  actor: ConsoleSessionActor;
  me: ConsoleMe | null;
  availableRoles?: ConsoleAvailableRole[];
}

interface AuthState {
  sessionStatus: 'unknown' | 'authenticated' | 'anonymous';
  csrfToken: string | null;
  actor: ConsoleSessionActor | null;
  me: ConsoleMe | null;
  availableRoles: ConsoleAvailableRole[];
  setAuthenticated: (payload: AuthSnapshot) => void;
  setAnonymous: () => void;
  expired: {
    actorId: string;
    workspaceId?: string | null;
    path: string;
  } | null;
  expireSession: () => void;
  setMe: (me: ConsoleMe) => void;
}

const initialState = {
  expired: null,
  sessionStatus: 'unknown' as const,
  csrfToken: null,
  actor: null,
  me: null,
  availableRoles: []
};

export const useAuthStore = create<AuthState>((set) => ({
  ...initialState,
  setAuthenticated: ({ csrfToken, actor, me, availableRoles }) =>
    set({
      expired: null,
      sessionStatus: 'authenticated',
      csrfToken,
      actor,
      me,
      availableRoles: availableRoles ?? []
    }),
  expireSession: () =>
    set(({ actor }) => ({
      ...initialState,
      sessionStatus: 'anonymous',
      expired: actor
        ? {
            actorId: actor.id,
            workspaceId: actor.current_workspace_id,
            path: window.location.pathname + window.location.search
          }
        : null
    })),
  setAnonymous: () =>
    set({
      expired: null,
      sessionStatus: 'anonymous',
      csrfToken: null,
      actor: null,
      me: null,
      availableRoles: []
    }),
  setMe: (me) =>
    set((state) => ({
      me,
      sessionStatus: state.actor ? 'authenticated' : state.sessionStatus
    }))
}));

export function resetAuthStore() {
  useAuthStore.setState(initialState);
}
